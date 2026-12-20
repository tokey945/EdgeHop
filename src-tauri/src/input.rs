use crate::{
    desktop::Desktop,
    wire::{Msg, Result},
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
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
static SENSITIVITY: AtomicU32 = AtomicU32::new(100);

#[tauri::command]
pub fn set_sensitivity(percent: u32) -> Result<()> {
    if !(25..=300).contains(&percent) {
        return Err("鼠标灵敏度仅支持 25% 到 300%".into());
    }
    SENSITIVITY.store(percent, Ordering::Relaxed);
    Ok(())
}

fn scale_delta(delta: i32, percent: u32, remainder: &mut i64) -> i32 {
    let scaled = i64::from(delta) * i64::from(percent) + *remainder;
    *remainder = scaled % 100;
    (scaled / 100).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

pub struct Capture {
    motion_fraction: [i64; 2],
    pending_input: Vec<Msg>,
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
            motion_fraction: [0; 2],
            pending_input: Vec::new(),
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
        self.pending_input.clear();
        self.local_motion = [0; 2];
        self.motion_fraction = [0; 2];
        self.reclaim = false;
        self.edge_after = Instant::now() + Duration::from_millis(180);
    }
    // The session worker calls this only after writing Enter to the same TCP stream.
    // A peer that loses a simultaneous crossing ignores input without a receiver.
    pub fn take_initial_motion(&mut self) -> Option<Msg> {
        if self.mode == Mode::Pending
            && matches!(self.pending_input.first(), Some(Msg::Input(MOVE, ..)))
        {
            Some(self.pending_input.remove(0))
        } else {
            None
        }
    }
    pub fn activate_remote(&mut self) -> Result<()> {
        if self.mode != Mode::Pending {
            return Err("切换顺序无效".into());
        }
        for event in self.pending_input.drain(..) {
            self.tx
                .try_send(event)
                .map_err(|_| "切换期间输入队列已满")?;
        }
        self.mode = Mode::Remote;
        Ok(())
    }
    fn enqueue_input(&self, msg: Msg) -> bool {
        // Only motion is safe to discard under backpressure. Never silently
        // lose a button release, key release or control transition.
        matches!(
            self.tx.try_send(msg),
            Ok(()) | Err(std::sync::mpsc::TrySendError::Full(Msg::Input(MOVE, ..)))
        )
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
            // Scroll momentum and synthetic wheel echoes do not establish ownership.
            self.reclaim |= (k == KEY || k == BUTTON) && b != 0;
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
        } else if (remote || self.mode == Mode::Pending) && (1..=4).contains(&k) {
            let (a, b) = if k == MOVE {
                let percent = SENSITIVITY.load(Ordering::Relaxed);
                let dx = scale_delta(a, percent, &mut self.motion_fraction[0]);
                let dy = scale_delta(b, percent, &mut self.motion_fraction[1]);
                if dx == 0 && dy == 0 {
                    return (true, None);
                }
                (dx, dy)
            } else {
                (if k == KEY { self.keymap.map(a) } else { a }, b)
            };
            if remote {
                return (true, Some(Msg::Input(k, a, b)));
            }
            // Preserve the first stroke while Ready is in flight. Never merge across clicks.
            if k == MOVE && self.pending_input.is_empty() {
                self.worker.unpark();
            }
            if k == MOVE || k == WHEEL {
                if let Some(Msg::Input(prev, x, y)) = self.pending_input.last_mut() {
                    if *prev == k {
                        *x = x.saturating_add(a);
                        *y = y.saturating_add(b);
                        return (true, None);
                    }
                }
                if self.pending_input.len() >= 256 {
                    return (true, None);
                }
            }
            self.pending_input.push(Msg::Input(k, a, b));
            (true, None)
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
        || (c.pending_input.len() >= 256 && (k == KEY || k == BUTTON))
    {
        c.hook_failed = k == 7;
        c.worker.unpark();
        LIVE.store(false, Ordering::Release);
        return (k == 6) as i32;
    }
    let (suppress, msg) = c.observe(k, a, b);
    if let Some(msg) = msg {
        if !c.enqueue_input(msg) {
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
    fn wheel_never_reclaims_control() {
        let (tx, _) = std::sync::mpsc::sync_channel(8);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::K3);
        c.change_mode(Mode::Receiving);
        c.edge_after = Instant::now();
        for (x, y) in [(0, 120), (-120, 0), (0, 0), (0, -120)] {
            assert_eq!(c.observe(WHEEL, x, y), (false, None));
            assert!(!c.reclaim);
        }
        c.observe(BUTTON, 1, 1);
        assert!(c.reclaim);
    }
    #[test]
    fn initial_motion_can_precede_ready_but_never_overtakes_a_click() {
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::K3);
        c.observe(5, 1, 5000);
        c.observe(MOVE, 4, 1);
        c.observe(MOVE, 2, 0);
        assert_eq!(c.take_initial_motion(), Some(Msg::Input(MOVE, 6, 1)));
        c.observe(BUTTON, 1, 1);
        c.observe(MOVE, 3, 2);
        assert_eq!(c.take_initial_motion(), None);
        c.activate_remote().unwrap();
        assert_eq!(rx.try_recv().unwrap(), Msg::Input(BUTTON, 1, 1));
        assert_eq!(rx.try_recv().unwrap(), Msg::Input(MOVE, 3, 2));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn handoff_buffers_motion_and_scroll_in_order() {
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::K3);
        c.observe(5, 1, 5000);
        for _ in 0..300 {
            assert_eq!(c.observe(MOVE, 1, -1), (true, None));
        }
        c.observe(WHEEL, 0, 120);
        c.observe(MOVE, 2, 0);
        assert!(rx.try_recv().is_err());
        c.activate_remote().unwrap();
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                Msg::Input(MOVE, 300, -300),
                Msg::Input(WHEEL, 0, 120),
                Msg::Input(MOVE, 2, 0)
            ]
        );
    }
    #[test]
    fn clicks_during_handoff_are_ordered_and_cancelled_on_collision() {
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let mut c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::K3);
        c.observe(5, 1, 5000);
        for down in [1, 0] {
            assert_eq!(c.observe(BUTTON, 1, down), (true, None));
        }
        assert!(rx.try_recv().is_err());
        c.activate_remote().unwrap();
        for down in [1, 0] {
            assert_eq!(rx.try_recv().unwrap(), Msg::Input(BUTTON, 1, down));
        }
        c.change_mode(Mode::Pending);
        c.observe(KEY, 56, 1);
        c.change_mode(Mode::Receiving);
        assert!(c.pending_input.is_empty());
        assert!(c.activate_remote().is_err());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn motion_burst_keeps_session_alive_and_preserves_queued_release() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let c = Capture::new(1, Desktop::single(640, 480), tx, Keymap::Physical);
        assert!(c.enqueue_input(Msg::Input(BUTTON, 1, 0)));
        for _ in 0..4096 {
            assert!(c.enqueue_input(Msg::Input(MOVE, 3, -2)));
        }
        assert_eq!(rx.recv().unwrap(), Msg::Input(BUTTON, 1, 0));
        assert!(c.enqueue_input(Msg::Input(MOVE, 1, 2)));
        assert_eq!(rx.recv().unwrap(), Msg::Input(MOVE, 1, 2));
        drop(rx);
        assert!(!c.enqueue_input(Msg::Input(MOVE, 1, 2)));
    }
    #[test]
    fn sensitivity_preserves_slow_motion_and_direction() {
        let mut fraction = 0;
        for (percent, expected) in [(25, 1), (100, 4), (175, 7), (300, 12)] {
            for direction in [-1, 1] {
                let total: i32 = (0..4)
                    .map(|_| scale_delta(direction, percent, &mut fraction))
                    .sum();
                assert_eq!(total, direction * expected);
                assert_eq!(fraction, 0);
            }
        }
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
