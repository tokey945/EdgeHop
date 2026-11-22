use crate::wire::{Msg, Result};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Mutex, OnceLock,
    },
};

pub const MOVE: i32 = 1;
pub const KEY: i32 = 2;
pub const BUTTON: i32 = 3;
pub const WHEEL: i32 = 4;
extern "C" {
    pub fn km_run();
    pub fn km_permission(controller: i32) -> i32;
    fn km_bounds(w: *mut i32, h: *mut i32) -> i32;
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
pub fn bounds() -> Result<(i32, i32)> {
    let (mut w, mut h) = (0, 0);
    if unsafe { km_bounds(&mut w, &mut h) } == 0 {
        Err("原型要求每台电脑恰有一块活动屏幕".into())
    } else {
        Ok((w, h))
    }
}
pub fn place(edge: i32, y: i32) -> Result<()> {
    let (w, h) = bounds()?;
    unsafe { km_warp(if edge > 0 { w - 2 } else { 1 }, from_ratio(y, h)) };
    Ok(())
}
fn from_ratio(y: i32, height: i32) -> i32 {
    ((y.clamp(0, 10000) as i64 * (height - 1) as i64 + 5000) / 10000) as i32
}
fn ratio(y: i32, h: i32) -> i32 {
    (10000_i64 * y as i64 / (h - 1) as i64) as i32
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Mode {
    Local,
    Pending,
    Remote,
}
pub struct Capture {
    pub mode: Mode,
    side: i32,
    pressed: HashSet<(i32, i32)>,
    tx: SyncSender<Msg>,
}
impl Capture {
    pub fn new(side: i32, tx: SyncSender<Msg>) -> Self {
        Self {
            mode: Mode::Local,
            side,
            pressed: HashSet::new(),
            tx,
        }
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
        if k == 5 && self.mode == Mode::Local && a == self.side && self.pressed.is_empty() {
            self.mode = Mode::Pending;
            (false, Some(Msg::Enter(a, b.clamp(0, 10000))))
        } else if remote && (1..=4).contains(&k) {
            (true, Some(Msg::Input(k, a, b)))
        } else {
            (false, None)
        }
    }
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
        LIVE.store(false, Ordering::Release);
        return (k == 6) as i32;
    }
    let (suppress, msg) = c.observe(k, a, b);
    if msg.is_some_and(|m| c.tx.try_send(m).is_err()) {
        LIVE.store(false, Ordering::Release);
        return 0;
    }
    suppress as i32
}
pub fn center() -> Result<()> {
    let (w, h) = bounds()?;
    unsafe { km_warp(w / 2, h / 2) };
    Ok(())
}

pub struct Receiver {
    held: HashSet<(i32, i32)>,
    side: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Receiver {
    pub fn enter(side: i32, y: i32) -> Result<Self> {
        if ![-1, 1].contains(&side) || !(0..=10000).contains(&y) {
            return Err("无效的切换坐标".into());
        }
        let (w, h) = bounds()?;
        place(-side, y)?;
        Ok(Self {
            held: HashSet::new(),
            side,
            x: if side > 0 { 1 } else { w - 2 },
            y: from_ratio(y, h),
            w,
            h,
        })
    }
    pub fn apply(&mut self, k: i32, a: i32, b: i32) -> Result<Option<i32>> {
        let (p, q) = match k {
            MOVE => {
                self.x = self.x.saturating_add(a).clamp(0, self.w - 1);
                self.y = self.y.saturating_add(b).clamp(0, self.h - 1);
                if self.held.is_empty()
                    && ((self.side > 0 && self.x == 0 && a < 0)
                        || (self.side < 0 && self.x == self.w - 1 && a > 0))
                {
                    return Ok(Some(ratio(self.y, self.h)));
                }
                (self.x, self.y)
            }
            KEY | BUTTON
                if (0..=1).contains(&b)
                    && (if k == KEY {
                        (1..=511).contains(&a)
                    } else {
                        (1..=3).contains(&a)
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
pub fn position() -> Result<(i32, i32)> {
    let (mut x, mut y) = (0, 0);
    if unsafe { km_position(&mut x, &mut y) } == 0 {
        Err("无法获取光标位置".into())
    } else {
        Ok((x, y))
    }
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
            w: 640,
            h: 480,
        }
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
        for h in [720, 1080, 1440, 2160] {
            for y in [0, 2310, 5000, 9980, 10000] {
                assert!((ratio(from_ratio(y, h), h) - y).abs() < 15)
            }
        }
    }
    #[test]
    fn crossing_only_with_free_keys() {
        let (tx, _) = std::sync::mpsc::sync_channel(2);
        let mut c = Capture::new(1, tx);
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
