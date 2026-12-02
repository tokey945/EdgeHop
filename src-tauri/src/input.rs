use crate::{
    desktop::Desktop,
    wire::{Msg, Result},
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

pub const MOVE: i32 = 1;
pub const KEY: i32 = 2;
pub const BUTTON: i32 = 3;
pub const WHEEL: i32 = 4;
extern "C" {
    pub fn km_run();
    pub fn km_permission(controller: i32) -> i32;
    fn km_position(x: *mut i32, y: *mut i32) -> i32;
    fn km_warp(x: i32, y: i32);
    #[cfg(not(test))]
    fn km_inject(kind: i32, a: i32, b: i32) -> i32;
}
#[cfg(test)]
thread_local! { static INJECTED: std::cell::RefCell<Vec<(i32,i32,i32)>> = const {std::cell::RefCell::new(Vec::new())}; }
#[cfg(test)]
unsafe fn km_inject(kind: i32, a: i32, b: i32) -> i32 {
    INJECTED.with_borrow_mut(|events| events.push((kind, a, b)));
    1
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Mode {
    Local,
    Pending,
    Receiving,
    Remote,
}
#[derive(Clone, Copy, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Keymap {
    #[default]
    K3,
    Shortcut,
    Physical,
}
impl Keymap {
    fn map(self, code: i32) -> i32 {
        match (self, code) {
            (Self::K3, 0x15b) => 56,
            (Self::K3, 56) => 0x15b,
            (Self::K3, 0x15c) => 0x138,
            (Self::K3, 0x138) => 0x15c,
            (Self::Shortcut, 0x15b) => 29,
            (Self::Shortcut, 29) => 0x15b,
            (Self::Shortcut, 0x15c) => 0x11d,
            (Self::Shortcut, 0x11d) => 0x15c,
            _ => code,
        }
    }
}
pub struct Capture {
    desktop: Desktop,
    pub mode: Mode,
    side: i32,
    edge_after: Instant,
    local_motion: [i32; 2],
    pub reclaim: bool,
    keymap: Keymap,
    pub hook_failed: bool,
    pressed: HashSet<(i32, i32)>,
    tx: SyncSender<Msg>,
    worker: std::thread::Thread,
}
impl Capture {
    pub fn new(side: i32, desktop: Desktop, tx: SyncSender<Msg>, keymap: Keymap) -> Self {
        Self {
            desktop,
            mode: Mode::Local,
            edge_after: Instant::now(),
            local_motion: [0; 2],
            reclaim: false,
            keymap,
            hook_failed: false,
            side,
            pressed: HashSet::new(),
            tx,
            worker: std::thread::current(),
        }
    }
    pub fn change_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.local_motion = [0; 2];
        self.reclaim = false;
        self.edge_after = Instant::now() + Duration::from_millis(180);
    }
    fn observe(&mut self, k: i32, a: i32, b: i32) -> (bool, Option<Msg>) {
        let remote = self.mode == Mode::Remote;
        if k == KEY || k == BUTTON {
            if b != 0 {
                self.pressed.insert((k, a));
            } else {
                self.pressed.remove(&(k, a));
            }
        }
        if self.mode == Mode::Receiving {
            if k == MOVE && Instant::now() >= self.edge_after {
                self.local_motion[0] = self.local_motion[0].saturating_add(a);
                self.local_motion[1] = self.local_motion[1].saturating_add(b);
                self.reclaim |= self.local_motion.iter().any(|v| v.unsigned_abs() >= 6);
            }
            self.reclaim |= ((k == KEY || k == BUTTON) && b != 0) || k == WHEEL;
            if self.reclaim {
                self.worker.unpark();
            }
        }
        if k == 5
            && Instant::now() >= self.edge_after
            && self.mode == Mode::Local
            && a == self.side
            && self.pressed.is_empty()
        {
            self.mode = Mode::Pending;
            (false, Some(Msg::Enter(a, b.clamp(0, 10000))))
        } else if remote && (1..=4).contains(&k) {
            let code = if k == KEY { self.keymap.map(a) } else { a };
            (true, Some(Msg::Input(k, code, b)))
        } else {
            (false, None)
        }
    }
}
#[tauri::command]
pub fn enter_peer() -> Result<()> {
    let mut guard = capture().lock().unwrap();
    let cap = guard
        .as_mut()
        .filter(|_| LIVE.load(Ordering::Acquire))
        .ok_or("请先以主控端连接设备")?;
    let (_, msg) = cap.observe(5, cap.side, 5000);
    let msg = msg.ok_or("请松开按键并确认当前正在控制本机")?;
    if cap.tx.try_send(msg).is_err() {
        cap.mode = Mode::Local;
        return Err("输入队列繁忙，请重试".into());
    }
    cap.worker.unpark();
    Ok(())
}
pub static LIVE: AtomicBool = AtomicBool::new(false);
pub fn capture() -> &'static Mutex<Option<Capture>> {
    static C: OnceLock<Mutex<Option<Capture>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}
#[no_mangle]
pub extern "C" fn km_alive() -> i32 {
    LIVE.load(Ordering::Acquire) as i32
}
#[no_mangle]
pub extern "C" fn km_event(k: i32, a: i32, b: i32) -> i32 {
    if !LIVE.load(Ordering::Acquire) {
        return 0;
    }
    let mut guard = capture().lock().unwrap();
    let Some(c) = guard.as_mut() else { return 0 };
    if k == 7
        || (k == 6 && c.mode != Mode::Local)
        || (c.mode == Mode::Pending && (k == KEY || k == BUTTON))
    {
        c.hook_failed = k == 7;
        c.worker.unpark();
        LIVE.store(false, Ordering::Release);
        return (k == 6) as i32;
    }
    let (suppress, msg) = c.observe(k, a, b);
    if let Some(msg) = msg {
        if c.tx.try_send(msg).is_err() {
            LIVE.store(false, Ordering::Release);
            c.worker.unpark();
            return 0;
        }
        c.worker.unpark();
    }
    suppress as i32
}
#[no_mangle]
pub extern "C" fn km_boundary(side: i32, x: i32, y: i32) {
    let entry = {
        let guard = capture().lock().unwrap();
        guard
            .as_ref()
            .filter(|c| c.side == side && c.mode == Mode::Local)
            .and_then(|c| c.desktop.crossing(side, (x, y)))
    };
    if let Some(y) = entry {
        km_event(5, side, y);
    }
}

pub struct Receiver {
    held: HashSet<(i32, i32)>,
    side: i32,
    x: i32,
    y: i32,
    desktop: Desktop,
    motion_pending: bool,
    remainder: [i64; 2],
}
impl Receiver {
    pub fn enter(desktop: Desktop, side: i32, y: i32) -> Result<Self> {
        if ![-1, 1].contains(&side) || !(0..=10000).contains(&y) {
            return Err("无效的切换坐标".into());
        }
        let (x, y) = desktop.entry(-side, y);
        restore((x, y));
        Ok(Self {
            held: HashSet::new(),
            side,
            x,
            y,
            desktop,
            motion_pending: false,
            remainder: [0; 2],
        })
    }
    pub fn flush_motion(&mut self) -> Result<()> {
        if self.motion_pending {
            if unsafe { km_inject(MOVE, self.x, self.y) } == 0 {
                return Err("系统拒绝移动光标".into());
            }
            self.motion_pending = false;
        }
        Ok(())
    }
    pub fn apply(&mut self, k: i32, a: i32, b: i32) -> Result<Option<i32>> {
        if k == MOVE {
            let [dx, dy] =
                self.desktop
                    .scaled_motion((self.x, self.y), [a, b], &mut self.remainder);
            (self.x, self.y) = self.desktop.advance((self.x, self.y), dx, dy);
            self.motion_pending = true;
            if self.held.is_empty() && a.signum() == -self.side {
                if let Some(y) = self.desktop.crossing(-self.side, (self.x, self.y)) {
                    return Ok(Some(y));
                }
            }
            return Ok(None);
        }
        self.flush_motion()?;
        let (p, q) = match k {
            KEY | BUTTON
                if (0..=1).contains(&b)
                    && (if k == KEY {
                        (1..=511).contains(&a)
                    } else {
                        (1..=5).contains(&a)
                    }) =>
            {
                if b != 0 {
                    self.held.insert((k, a));
                }
                (a, b)
            }
            WHEEL => (a.clamp(-12000, 12000), b.clamp(-12000, 12000)),
            _ => return Err("不支持的输入事件".into()),
        };
        if unsafe { km_inject(k, p, q) } == 0 {
            return Err("系统拒绝输入，请检查权限和目标窗口".into());
        }
        if (k == KEY || k == BUTTON) && b == 0 {
            self.held.remove(&(k, a));
        }
        Ok(None)
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        for (k, a) in self.held.drain() {
            unsafe {
                km_inject(k, a, 0);
            }
        }
    }
}
#[cfg(target_os = "macos")]
pub fn associate_cursor(connected: bool) -> Result<()> {
    extern "C" {
        fn km_associate_cursor(connected: i32) -> i32;
    }
    let err = unsafe { km_associate_cursor(i32::from(connected)) };
    if err != 0 {
        return Err(format!("Mac 无法切换本机光标关联状态 (Quartz {err})"));
    }
    Ok(())
}
pub fn position() -> Result<(i32, i32)> {
    let (mut x, mut y) = (0, 0);
    if unsafe { km_position(&mut x, &mut y) } == 0 {
        Err("无法获取光标位置".into())
    } else {
        Ok((x, y))
    }
}
pub fn resume_local(p: (i32, i32)) -> Result<()> {
    // Quartz can pause hardware motion after a warp. Re-associate immediately
    // afterwards so the next physical delta moves the local pointer.
    restore(p);
    #[cfg(target_os = "macos")]
    associate_cursor(true)?;
    Ok(())
}
pub fn restore(p: (i32, i32)) {
    unsafe { km_warp(p.0, p.1) }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn receiver() -> Receiver {
        Receiver {
            held: HashSet::new(),
            side: 1,
            x: 1,
            y: 100,
            desktop: Desktop::single(640, 480),
            motion_pending: false,
            remainder: [0; 2],
        }
    }
    #[test]
    fn queued_motion_keeps_path_and_flushes_before_click() {
        INJECTED.with_borrow_mut(Vec::clear);
        let mut r = receiver();
        r.apply(MOVE, 1000, 0).unwrap();
        r.apply(MOVE, -10, 4).unwrap();
        r.apply(BUTTON, 1, 1).unwrap();
        r.apply(MOVE, 3, 2).unwrap();
        r.flush_motion().unwrap();
        r.flush_motion().unwrap();
        INJECTED.with_borrow(|e| {
            assert_eq!(
                e.as_slice(),
                &[(MOVE, 629, 104), (BUTTON, 1, 1), (MOVE, 632, 106)]
            )
        });
    }
    #[test]
    fn disconnect_releases_only_session_owned_inputs() {
        INJECTED.with_borrow_mut(Vec::clear);
        let mut r = receiver();
        r.apply(KEY, 29, 1).unwrap();
        r.apply(BUTTON, 1, 1).unwrap();
        r.apply(KEY, 30, 1).unwrap();
        r.apply(KEY, 30, 0).unwrap();
        assert_eq!(r.apply(MOVE, -12, 0).unwrap(), None);
        INJECTED.with_borrow_mut(Vec::clear);
        drop(r);
        INJECTED.with_borrow_mut(|events| {
            events.sort();
            assert_eq!(events.as_slice(), &[(KEY, 29, 0), (BUTTON, 1, 0)]);
        });
    }
    #[test]
    fn receiver_returns_only_at_its_shared_edge() {
        let mut r = receiver();
        assert_eq!(r.apply(MOVE, 2000, 2000).unwrap(), None);
        assert_eq!((r.x, r.y), (639, 479));
        assert_eq!(r.apply(MOVE, -2000, 0).unwrap(), Some(10000));
        assert!(r.apply(BUTTON, 42, 1).is_err());
    }
    #[test]
    fn scaled_entry_roundtrip() {
        use crate::desktop::{from_ratio, ratio};
        for h in [720, 1080, 1440, 2160] {
            for y in [0, 2310, 5000, 9980, 10000] {
                assert!((ratio(from_ratio(y, h), h) - y).abs() < 15)
            }
        }
    }
    #[test]
    fn shortcut_mapping_preserves_sides_and_key_releases() {
        for swap in [true, false] {
            let (tx, _) = std::sync::mpsc::sync_channel(2);
            let mut c = Capture::new(
                1,
                Desktop::single(640, 480),
                tx,
                if swap {
                    Keymap::Shortcut
                } else {
                    Keymap::Physical
                },
            );
            c.mode = Mode::Remote;
            for (physical, shortcut) in [
                (0x15b, 29),
                (29, 0x15b),
                (0x15c, 0x11d),
                (0x11d, 0x15c),
                (56, 56),
                (0x138, 0x138),
                (42, 42),
                (54, 54),
                (46, 46),
            ] {
                for down in [1, 0] {
                    let expected = if swap { shortcut } else { physical };
                    assert_eq!(
                        c.observe(KEY, physical, down),
                        (true, Some(Msg::Input(KEY, expected, down)))
                    );
                }
            }
        }
    }
    #[test]
    fn side_buttons_block_boundary_return_and_release_on_disconnect() {
        INJECTED.with_borrow_mut(Vec::clear);
        let mut r = receiver();
        for button in [4, 5] {
            r.apply(BUTTON, button, 1).unwrap();
            assert_eq!(r.apply(MOVE, -10, 0).unwrap(), None);
            r.apply(BUTTON, button, 0).unwrap();
        }
        r.apply(BUTTON, 5, 1).unwrap();
        drop(r);
        INJECTED.with_borrow(|v| assert_eq!(v.last(), Some(&(BUTTON, 5, 0))));
    }
    #[test]
    fn physical_motion_reclaims_once_and_does_not_bounce_at_edge() {
        let (tx, _) = std::sync::mpsc::sync_channel(4);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::Physical);
        c.change_mode(Mode::Receiving);
        c.observe(MOVE, 100, 0);
        assert!(!c.reclaim);
        c.edge_after = Instant::now();
        for dx in [2, -2, 2, 2] {
            c.observe(MOVE, dx, 0);
            assert!(!c.reclaim);
        }
        c.observe(MOVE, 2, 0);
        assert!(c.reclaim);
        c.change_mode(Mode::Local);
        assert!(!c.reclaim);
        assert_eq!(c.observe(5, 1, 5000).1, None);
        c.edge_after = Instant::now();
        assert_eq!(c.observe(5, 1, 5000).1, Some(Msg::Enter(1, 5000)));
    }
    #[test]
    fn k3_layout_is_reversible() {
        for (mac, win) in [
            (29, 29),
            (56, 0x15b),
            (0x15b, 56),
            (0x15c, 0x138),
            (0x11d, 0x11d),
            (42, 42),
        ] {
            assert_eq!(Keymap::K3.map(mac), win);
            assert_eq!(Keymap::K3.map(win), mac);
        }
    }
    #[test]
    fn crossing_only_with_free_keys() {
        let (tx, _) = std::sync::mpsc::sync_channel(2);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::Physical);
        c.observe(KEY, 29, 1);
        assert!(c.observe(5, 1, 100).1.is_none());
        c.observe(KEY, 29, 0);
        assert!(c.observe(5, -1, 100).1.is_none());
        assert_eq!(c.observe(5, 1, 100).1, Some(Msg::Enter(1, 100)));
        assert!(c.observe(5, 1, 101).1.is_none());
        c.mode = Mode::Remote;
        assert_eq!(c.observe(MOVE, 3, 4), (true, Some(Msg::Input(MOVE, 3, 4))));
    }
}
