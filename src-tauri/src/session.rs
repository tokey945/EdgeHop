use crate::{
    input::{self, Capture, Keymap, Mode, Receiver, LIVE},
    wire::{self, Msg, Result},
};
use serde::Serialize;
use std::{
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::Ordering,
        mpsc::{self, TryRecvError},
        Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

const PORT: u16 = 47682;
const POLL: Duration = Duration::from_millis(2);
#[derive(Clone, Serialize)]
pub struct Status {
    phase: String,
    detail: String,
    code: String,
    nearby: Vec<crate::discovery::Device>,
    peer_id: String,
    peer_side: i32,
    peer: String,
    local_name: String,
    peer_name: String,
    local_platform: &'static str,
    peer_platform: String,
    metrics: [String; 2],
}
struct State {
    ui: Status,
    receiver_side: i32,
    socket: Option<TcpStream>,
    confirmed: bool,
    cancelled: bool,
}
pub(crate) fn clean_name(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect()
}
fn computer_name() -> String {
    #[cfg(target_os = "windows")]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    clean_name(&name)
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State {
            ui: Status {
                phase: "idle".into(),
                detail: "尚未连接".into(),
                code: String::new(),
                nearby: Vec::new(),
                peer_id: String::new(),
                peer_side: 0,
                peer: String::new(),
                local_name: computer_name(),
                peer_name: String::new(),
                local_platform: std::env::consts::OS,
                peer_platform: String::new(),
                metrics: Default::default(),
            },
            socket: None,
            receiver_side: 0,
            confirmed: false,
            cancelled: false,
        })
    })
}
fn phase(p: &str, detail: &str) {
    let mut s = state().lock().unwrap();
    crate::logs::event("phase", detail);
    s.ui.phase = p.into();
    s.ui.detail = detail.into();
    s.ui.code.clear();
}
#[tauri::command]
pub fn status() -> Status {
    let mut ui = state().lock().unwrap().ui.clone();
    ui.nearby = crate::discovery::nearby();
    ui
}
#[tauri::command]
pub fn confirm(code: String) -> Result<()> {
    let mut s = state().lock().unwrap();
    if s.ui.phase != "pairing" || s.ui.code != code || !live() {
        return Err("配对请求已失效".into());
    }
    s.confirmed = true;
    s.ui.phase = "waiting".into();
    s.ui.detail = "已确认，等待对端".into();
    s.ui.code.clear();
    Ok(())
}
#[tauri::command]
pub fn stop() {
    let mut s = state().lock().unwrap();
    s.cancelled = true;
    LIVE.store(false, Ordering::Release);
    if matches!(s.ui.phase.as_str(), "local" | "remote" | "receiving") {
        return;
    }
    if let Some(socket) = &s.socket {
        let _ = socket.shutdown(Shutdown::Both);
    }
}
fn live() -> bool {
    LIVE.load(Ordering::Acquire)
}
pub(crate) fn lan(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}
fn parse_side(side: &str, controller: bool) -> Result<i32> {
    match side {
        "left" => Ok(-1),
        "right" => Ok(1),
        "auto" if !controller => Ok(0),
        _ => Err("屏幕位置无效".into()),
    }
}

#[tauri::command]
pub fn set_receiver_side(side: String) -> Result<()> {
    let mut s = state().lock().unwrap();
    if s.ui.phase != "listening" || s.socket.is_some() {
        return Err("已收到连接请求，停止共享后可重新设置位置".into());
    }
    s.receiver_side = parse_side(&side, false)?;
    Ok(())
}

#[tauri::command]
pub fn start(
    app: tauri::AppHandle,
    role: String,
    address: String,
    side: String,
    keymap: Option<Keymap>,
    sensitivity: Option<u32>,
    device_id: Option<String>,
) -> Result<()> {
    let controller = match role.as_str() {
        "controller" => true,
        "receiver" => false,
        _ => return Err("无效的设备角色".into()),
    };
    let ip = if controller {
        address
            .parse::<Ipv4Addr>()
            .ok()
            .filter(|ip| lan(*ip))
            .ok_or("请输入局域网 IPv4 地址")?
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let side = parse_side(&side, controller)?;
    {
        let mut s = state().lock().unwrap();
        if s.ui.phase != "idle" {
            return Err("已有连接任务".into());
        }
        input::set_sensitivity(sensitivity.unwrap_or(100))?;
        s.ui.phase = "starting".into();
        s.ui.detail = "正在检查系统权限…".into();
        s.ui.peer_id.clear();
        s.ui.peer_side = 0;
        s.receiver_side = if controller { 0 } else { side };
        s.ui.peer.clear();
        s.ui.peer_platform.clear();
        s.ui.peer_name.clear();
        s.ui.metrics = Default::default();
        s.confirmed = false;
        s.cancelled = false;
        LIVE.store(true, Ordering::Release);
    }
    use tauri::Manager;
    let downloads = app.path().download_dir().ok();
    thread::spawn(move || {
        let started = Instant::now();
        crate::logs::event("start", &format!("role={role} target={ip} side={side}"));
        let mut peer = Peer {
            expected: device_id.filter(|_| controller),
            verified: false,
        };
        let mut target = ip;
        let mut delay = 1;
        let result = loop {
            if controller {
                if let Some(addr) = peer.address() {
                    target = addr;
                }
            }
            let attempt = run(
                controller,
                target,
                side,
                downloads.clone(),
                keymap.unwrap_or_default(),
                &mut peer,
            );
            let mut current = state().lock().unwrap();
            current.socket.take();
            if current.cancelled || !peer.verified || attempt.is_ok() {
                break attempt;
            }
            if matches!(current.ui.phase.as_str(), "local" | "receiving" | "remote") {
                delay = 1;
            }
            crate::logs::event("retry", &format!("delay={delay}s reason={attempt:?}"));
            current.ui.phase = "retrying".into();
            current.ui.detail = format!("连接中断，{delay} 秒后尝试重连");
            current.ui.peer.clear();
            current.confirmed = false;
            LIVE.store(true, Ordering::Release);
            drop(current);
            for _ in 0..delay * 10 {
                if !live() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if !live() {
                break Ok(());
            }
            delay = (delay * 2).min(8);
        };
        LIVE.store(false, Ordering::Release);
        let mut s = state().lock().unwrap();
        s.socket.take();
        let last_phase = std::mem::replace(&mut s.ui.phase, "idle".into());
        s.ui.peer_id.clear();
        s.ui.peer.clear();
        s.ui.peer_platform.clear();
        s.ui.peer_name.clear();
        s.ui.code.clear();
        crate::logs::event(
            "end",
            &format!(
                "duration_ms={} phase={} cancelled={} result={:?}",
                started.elapsed().as_millis(),
                last_phase,
                s.cancelled,
                result
            ),
        );
        s.ui.detail = match result {
            Err(e) if !s.cancelled => format!("连接已结束 · {e}"),
            _ => "共享已停止，本机控制已恢复".into(),
        };
    });
    Ok(())
}
fn connect(controller: bool, ip: Ipv4Addr) -> Result<TcpStream> {
    if controller {
        phase("connecting", "正在连接接收端…");
        TcpStream::connect_timeout(
            &SocketAddr::new(IpAddr::V4(ip), PORT),
            Duration::from_secs(3),
        )
        .map_err(|e| e.to_string())
    } else {
        let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).map_err(|e| e.to_string())?;
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let local = (|| {
            let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
            sock.connect("192.0.2.1:9").ok()?;
            Some(sock.local_addr().ok()?.ip())
        })();
        phase(
            "listening",
            &format!(
                "等待主控连接 · {}",
                local
                    .map(|i| i.to_string())
                    .unwrap_or_else(|| "查看系统网络设置获取 IPv4".into())
            ),
        );
        let name = state().lock().unwrap().ui.local_name.clone();
        let mut next = Instant::now();
        while live() {
            if Instant::now() >= next {
                if let Err(e) = crate::discovery::advertise(&name) {
                    crate::logs::event("discovery", &e.to_string());
                }
                next = Instant::now() + Duration::from_secs(2);
            }
            match l.accept() {
                Ok((s, SocketAddr::V4(a))) if lan(*a.ip()) => return Ok(s),
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(50))
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("已停止".into())
    }
}
#[derive(Debug, PartialEq, Eq)]
enum LinkState {
    Healthy,
    Release,
    Expired,
}

fn link_state(silence: Duration) -> LinkState {
    if silence >= Duration::from_secs(10) {
        LinkState::Expired
    } else if silence >= Duration::from_millis(1500) {
        LinkState::Release
    } else {
        LinkState::Healthy
    }
}

struct Peer {
    expected: Option<String>,
    verified: bool,
}
impl Peer {
    fn address(&self) -> Option<Ipv4Addr> {
        let id = self.expected.as_ref()?;
        crate::discovery::nearby()
            .into_iter()
            .find(|d| &d.id == id)?
            .ip
            .parse()
            .ok()
    }
    fn check(&self, actual: &str) -> Result<()> {
        if self.expected.as_deref().is_some_and(|id| id != actual) {
            return Err("设备身份不匹配，请核对接收端并重新选择设备".into());
        }
        Ok(())
    }
}
#[cfg(target_os = "macos")]
mod activity {
    use std::ffi::c_void;

    extern "C" {
        fn km_begin_session_activity() -> *mut c_void;
        fn km_end_session_activity(token: *mut c_void);
    }

    pub struct Guard(*mut c_void);
    impl Guard {
        pub fn begin() -> Self {
            Self(unsafe { km_begin_session_activity() })
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { km_end_session_activity(self.0) }
        }
    }
}

fn run(
    controller: bool,
    ip: Ipv4Addr,
    side: i32,
    downloads: Option<std::path::PathBuf>,
    keymap: Keymap,
    peer: &mut Peer,
) -> Result<()> {
    let desktop = crate::desktop::Desktop::read()?;
    if unsafe { input::km_permission(controller as i32) } == 0 {
        return Err(
            "请按工作台的 Mac 系统权限指引允许控制本机，主控还需输入监控。授权后请重新打开应用。"
                .into(),
        );
    }
    let mut socket = connect(controller, ip)?;
    socket.set_nodelay(true).map_err(|e| e.to_string())?;
    let clone = || socket.try_clone().map_err(|e| e.to_string());
    let receiver_side = {
        let mut s = state().lock().unwrap();
        if !live() {
            return Ok(());
        }
        s.socket = Some(clone()?);
        s.ui.peer = socket.peer_addr().map_err(|e| e.to_string())?.to_string();
        s.receiver_side
    };
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;
    let wire::Handshake {
        code,
        cipher,
        platform,
        names_supported,
        images_supported,
        duplex,
        requested_side,
        peer_id,
    } = wire::handshake(
        &mut socket,
        controller,
        crate::discovery::identity(),
        receiver_side,
    )?;
    peer.check(&peer_id)?;
    {
        let mut s = state().lock().unwrap();
        crate::logs::event(
            "handshake",
            &format!("peer={} platform={platform}", s.ui.peer),
        );
        s.ui.peer_platform = platform.clone();
        s.ui.phase = if controller || peer.verified {
            "waiting"
        } else {
            "pairing"
        }
        .into();
        s.ui.detail = "等待接收端允许连接".into();
        s.ui.code = code;
    }
    let deadline = Instant::now() + Duration::from_secs(90);
    socket.set_nonblocking(true).map_err(|e| e.to_string())?;
    while !controller && !peer.verified && live() && !state().lock().unwrap().confirmed {
        match socket.peek(&mut [0; 1]) {
            Ok(0) => return Err("对端取消配对".into()),
            Err(e) if e.kind() != std::io::ErrorKind::WouldBlock => return Err(e.to_string()),
            _ => {}
        }
        if Instant::now() > deadline {
            return Err("配对超时".into());
        }
        thread::sleep(Duration::from_millis(30));
    }
    if !live() {
        return Ok(());
    }
    socket.set_nonblocking(false).map_err(|e| e.to_string())?;
    wire::send(&mut socket, &cipher, &Msg::Accept)?;
    socket
        .set_read_timeout(Some(
            deadline.saturating_duration_since(Instant::now()).max(POLL),
        ))
        .map_err(|e| e.to_string())?;
    if wire::recv(&mut socket, &cipher)? != Msg::Accept {
        return Err("对端未确认配对".into());
    }
    if names_supported {
        let name = state().lock().unwrap().ui.local_name.clone();
        wire::send(&mut socket, &cipher, &Msg::DeviceName(name))?;
        let Msg::DeviceName(name) = wire::recv(&mut socket, &cipher)? else {
            return Err("设备名称交换失败".into());
        };
        state().lock().unwrap().ui.peer_name = clean_name(&name);
    }
    let side = if duplex && controller {
        let side = requested_side.map_or(side, |peer_side| -peer_side);
        wire::send(&mut socket, &cipher, &Msg::Layout(side))?;
        side
    } else if duplex {
        match wire::recv(&mut socket, &cipher)? {
            Msg::Layout(n @ (-1 | 1)) => -n,
            _ => return Err("对端布局无效".into()),
        }
    } else if controller {
        side
    } else {
        1
    };
    peer.expected = Some(peer_id.clone());
    peer.verified = true;
    {
        let mut session = state().lock().unwrap();
        session.ui.peer_id = peer_id;
        session.ui.peer_side = side;
    }
    #[cfg(target_os = "macos")]
    let _activity = activity::Guard::begin();
    let can_drive = controller || (duplex && unsafe { input::km_permission(1) } != 0);
    socket.set_read_timeout(None).map_err(|e| e.to_string())?;
    let mut read = socket.try_clone().map_err(|e| e.to_string())?;
    let (net_tx, net_rx) = mpsc::sync_channel(1024);
    let reader_cipher = cipher.clone();
    let worker = thread::current();
    let reader = thread::spawn(move || {
        pump_messages(|| wire::recv(&mut read, &reader_cipher), net_tx, worker);
    });
    let (out, events) = mpsc::sync_channel(2048);
    let hook = if can_drive {
        *input::capture().lock().unwrap() = Some(Capture::new(
            side,
            desktop.clone(),
            out,
            if !platform.is_empty() && platform != std::env::consts::OS {
                keymap
            } else {
                Keymap::Physical
            },
        ));
        Some(thread::spawn(|| unsafe { input::km_run() }))
    } else {
        None
    };
    let mut sharing = crate::sharing::Session::new(downloads, images_supported);
    phase(
        "local",
        if controller {
            "已连接 · 正在控制本机"
        } else {
            "已连接 · 等待主控跨屏"
        },
    );
    let mut receiver: Option<Receiver> = None;
    let mut entry_height = 5000;
    let mut saved = None;
    let mut enter_sent = None;
    let mut probe_sent = None;
    let mut next_probe = Instant::now();
    let mut input_samples = std::collections::VecDeque::new();
    let mut switch_samples = std::collections::VecDeque::new();
    let result = (|| {
        let mut pulse = Instant::now();
        let mut seen = Instant::now();
        let mut perm = Instant::now();
        let mut health = Instant::now();
        let mut max_gap_ms = 0;
        let mut last_stall = None::<Instant>;
        let mut park_ms = 0;
        while live() {
            let cycle = Instant::now();
            let mut queue_ms = 0;
            if perm.elapsed() >= Duration::from_secs(1) {
                if unsafe { km_granted(can_drive as i32) } == 0 {
                    return Err("系统输入权限已撤销".into());
                }
                if crate::desktop::Desktop::read()? != desktop {
                    return Err("屏幕布局已改变，请重新连接".into());
                }
                perm = Instant::now();
            }
            if pulse.elapsed() >= Duration::from_millis(300) {
                wire::send(&mut socket, &cipher, &Msg::Pulse)?;
                pulse = Instant::now();
            }
            if receiver.is_some() {
                let reclaim = {
                    let mut guard = input::capture().lock().unwrap();
                    guard.as_mut().is_some_and(|c| {
                        if !c.reclaim {
                            return false;
                        }
                        c.change_mode(Mode::Local);
                        true
                    })
                };
                if reclaim {
                    receiver.take();
                    wire::send(&mut socket, &cipher, &Msg::Back(entry_height))?;
                    phase("local", "本机实体输入已收回控制");
                }
            }
            let mut drained_net = 0;
            for _ in 0..128 {
                match net_rx.try_recv() {
                    Ok((received, m)) => {
                        queue_ms = queue_ms.max(received.elapsed().as_millis());
                        drained_net += 1;
                        max_gap_ms = max_gap_ms.max(seen.elapsed().as_millis());
                        seen = Instant::now();
                        match m {
                            Msg::Pulse => {}
                            Msg::Goodbye => return Ok(()),
                            msg @ (Msg::ImageStart(..)
                            | Msg::ImageChunk(_)
                            | Msg::Clipboard(_)
                            | Msg::FileStart(..)
                            | Msg::FileChunk(..)
                            | Msg::FileEnd(_)
                            | Msg::FileAbort(_)
                            | Msg::FileResult(..)) => {
                                if let Some(reply) = sharing.receive(msg)? {
                                    wire::send(&mut socket, &cipher, &reply)?;
                                }
                            }
                            Msg::Probe if !controller || duplex => {
                                if let Some(r) = receiver.as_mut() {
                                    r.flush_motion()?;
                                }
                                wire::send(&mut socket, &cipher, &Msg::ProbeAck)?
                            }
                            Msg::ProbeAck if can_drive => {
                                if let Some(start) = probe_sent.take() {
                                    sample(&mut input_samples, start, 1);
                                }
                            }
                            Msg::Enter(s, y) if (!controller || duplex) && receiver.is_none() => {
                                if let Some(c) = input::capture().lock().unwrap().as_mut() {
                                    if c.mode == Mode::Remote
                                        || (controller && c.mode == Mode::Pending)
                                    {
                                        continue;
                                    }
                                    c.change_mode(Mode::Receiving);
                                }
                                enter_sent = None;
                                entry_height = y;
                                receiver = Some(Receiver::enter(desktop.clone(), s, y)?);
                                wire::send(&mut socket, &cipher, &Msg::Ready)?;
                                phase("receiving", "正在接收对端键鼠");
                            }
                            Msg::Ready if can_drive => {
                                if let Some(start) = enter_sent.take() {
                                    sample(&mut switch_samples, start, 0);
                                }
                                let position = input::position()?;
                                saved = Some(position);
                                // Windows derives movement from cursor positions. Quartz supplies
                                // relative deltas, and a center warp can feed a reverse delta back.
                                #[cfg(windows)]
                                input::restore(desktop.center(position));
                                let mut cap = input::capture().lock().unwrap();
                                let c = cap.as_mut().unwrap();
                                if c.mode != Mode::Pending {
                                    return Err("切换顺序无效".into());
                                }
                                #[cfg(target_os = "macos")]
                                input::associate_cursor(false)?;
                                c.activate_remote()?;
                                drop(cap);
                                sharing.handoff();
                                phase("remote", "正在控制接收端");
                            }
                            Msg::Input(k, a, b) if !controller || duplex => {
                                if let Some(r) = &mut receiver {
                                    if let Some(y) = r.apply(k, a, b)? {
                                        // The other desktop can resume before we finish painting its last edge position.
                                        wire::send(&mut socket, &cipher, &Msg::Back(y))?;
                                        r.flush_motion()?;
                                        receiver = None;
                                        if let Some(c) = input::capture().lock().unwrap().as_mut() {
                                            c.change_mode(Mode::Local);
                                        }
                                        sharing.handoff();
                                        phase("local", "已连接 · 等待主控跨屏");
                                    }
                                }
                            }
                            Msg::Back(y) if can_drive => {
                                let mut cap = input::capture().lock().unwrap();
                                let c = cap.as_mut().unwrap();
                                if c.mode != Mode::Remote {
                                    return Err("返回顺序无效".into());
                                }
                                c.change_mode(Mode::Local);
                                drop(cap);
                                input::resume_local(desktop.entry(side, y))?;
                                saved = None;
                                phase("local", "已连接 · 正在控制本机");
                            }
                            _ => return Err("会话消息无效".into()),
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Err("对端断开或连接超时".into()),
                }
            }
            // Release injected keys promptly, but allow a transient network gap
            // to recover on the existing connection.
            if receiver.is_some() && link_state(seen.elapsed()) == LinkState::Release {
                receiver.take();
                if let Some(c) = input::capture().lock().unwrap().as_mut() {
                    c.change_mode(Mode::Local);
                }
                wire::send(&mut socket, &cipher, &Msg::Back(entry_height))?;
                phase("local", "网络响应延迟，已释放远端按键并收回控制");
            }
            if health.elapsed() >= Duration::from_secs(60) {
                crate::logs::event(
                    "health",
                    &format!(
                        "max_receive_gap_ms={max_gap_ms} last_receive_ms={} peer_control_active={}",
                        seen.elapsed().as_millis(),
                        receiver.is_some()
                    ),
                );
                health = Instant::now();
                max_gap_ms = 0;
            }
            if link_state(seen.elapsed()) == LinkState::Expired {
                return Err(format!(
                    "心跳超时，距上次收到数据 {} ms",
                    seen.elapsed().as_millis()
                ));
            }
            if let Some(r) = receiver.as_mut() {
                r.flush_motion()?;
            }
            let mut input_start = None;
            let mut drained_local = 0;
            for _ in 0..128 {
                if !live() {
                    break;
                }
                match events.try_recv() {
                    Ok(m) => {
                        drained_local += 1;
                        if matches!(m, Msg::Enter(..)) {
                            if !input::capture()
                                .lock()
                                .unwrap()
                                .as_ref()
                                .is_some_and(|c| c.mode == Mode::Pending)
                            {
                                continue;
                            }
                            enter_sent = Some(Instant::now());
                        }
                        if matches!(m, Msg::Input(..)) && input_start.is_none() {
                            input_start = Some(Instant::now());
                        }
                        wire::send(&mut socket, &cipher, &m)?;
                    }
                    Err(_) => break,
                }
            }
            if enter_sent.is_some() {
                let motion = input::capture()
                    .lock()
                    .unwrap()
                    .as_mut()
                    .and_then(Capture::take_initial_motion);
                if let Some(motion) = motion {
                    input_start.get_or_insert_with(Instant::now);
                    wire::send(&mut socket, &cipher, &motion)?;
                }
            }
            if probe_sent.is_none() && input_start.is_some() && Instant::now() >= next_probe {
                wire::send(&mut socket, &cipher, &Msg::Probe)?;
                probe_sent = input_start;
                next_probe = Instant::now() + Duration::from_millis(100);
            }
            let tick_start = Instant::now();
            sharing.tick(|msg| wire::send(&mut socket, &cipher, msg))?;
            if tick_start.elapsed() >= Duration::from_millis(16) {
                crate::logs::event(
                    "slow_share_tick",
                    &format!("elapsed_ms={}", tick_start.elapsed().as_millis()),
                );
            }
            let work_ms = cycle.elapsed().as_millis();
            if (park_ms > 60 || work_ms >= 32 || queue_ms >= 32)
                && last_stall.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            {
                crate::logs::event("session_stall", &format!(
                    "park_ms={park_ms} work_ms={work_ms} queue_ms={queue_ms} inbound={drained_net} outbound={drained_local}"
                ));
                last_stall = Some(Instant::now());
            }
            park_ms = 0;
            if drained_net < 128 && drained_local < 128 {
                // Both producers wake us after enqueueing. A wake before park is retained.
                let parked = Instant::now();
                thread::park_timeout(Duration::from_millis(30));
                park_ms = parked.elapsed().as_millis();
            }
        }
        Ok(())
    })();
    if !live() {
        let _ = wire::send(&mut socket, &cipher, &Msg::Goodbye);
    }
    let _ = socket.shutdown(Shutdown::Both);
    drop(net_rx); // Release a reader blocked on a full queue before joining it.
    drop(receiver);
    let failed = input::capture()
        .lock()
        .unwrap()
        .take()
        .is_some_and(|c| c.hook_failed);
    if let Some(p) = saved {
        if let Err(error) = input::resume_local(p) {
            crate::logs::event("cursor_restore", &error);
        }
    }
    LIVE.store(false, Ordering::Release);
    if let Some(hook) = hook {
        let _ = hook.join();
    }
    let _ = reader.join();
    if failed {
        return Err("系统输入监听启动失败或已被禁用。Mac 用户请在 EdgeHop 设置中检查系统权限，然后退出并重新打开。".into());
    }
    result
}
fn pump_messages(
    mut next: impl FnMut() -> Result<Msg>,
    tx: mpsc::SyncSender<(Instant, Msg)>,
    worker: thread::Thread,
) {
    loop {
        let msg = match next() {
            Ok(msg) => msg,
            Err(e) => {
                crate::logs::event("reader_exit", &e);
                break;
            }
        };
        if tx.send((Instant::now(), msg)).is_err() {
            break;
        }
        worker.unpark();
    }
    drop(tx);
    worker.unpark();
}
pub fn busy() -> bool {
    state().lock().unwrap().ui.phase != "idle"
}
fn sample(samples: &mut std::collections::VecDeque<u64>, start: Instant, index: usize) {
    if samples.len() == 256 {
        samples.pop_front();
    }
    let elapsed = start.elapsed().as_micros() as u64;
    if elapsed >= 32_000 {
        crate::logs::event(
            ["slow_switch", "slow_input"][index],
            &format!("rtt_us={elapsed}"),
        );
    }
    samples.push_back(elapsed);
    let mut sorted: Vec<_> = samples.iter().copied().collect();
    sorted.sort_unstable();
    let ms = |pct: usize| sorted[(sorted.len() * pct).div_ceil(100) - 1] as f64 / 1000.0;
    state().lock().unwrap().ui.metrics[index] = format!(
        "{} · 最近 {} 次 · P50 {:.1} ms / P95 {:.1} ms",
        ["跨屏请求往返", "输入批次往返"][index],
        sorted.len(),
        ms(50),
        ms(95)
    );
}
extern "C" {
    fn km_granted(controller: i32) -> i32;
}

#[cfg(test)]
mod queue_tests {
    #[test]
    fn reconnect_rejects_another_device_at_same_address() {
        let peer = Peer {
            expected: Some("known".into()),
            verified: true,
        };
        assert!(peer.check("known").is_ok());
        assert!(peer.check("unknown").is_err());
    }
    #[test]
    fn transient_silence_releases_control_without_expiring_session() {
        assert_eq!(link_state(Duration::from_millis(1499)), LinkState::Healthy);
        assert_eq!(link_state(Duration::from_millis(1500)), LinkState::Release);
        assert_eq!(link_state(Duration::from_millis(5909)), LinkState::Release);
        assert_eq!(link_state(Duration::ZERO), LinkState::Healthy);
        assert_eq!(link_state(Duration::from_secs(10)), LinkState::Expired);
    }

    use super::*;
    #[test]
    fn slow_consumer_preserves_order_and_shutdown_releases_reader() {
        let (tx, rx) = mpsc::sync_channel(1);
        let (entered, signal) = mpsc::channel();
        let worker = thread::current();
        let reader = thread::spawn(move || {
            let mut n = 0;
            pump_messages(
                || {
                    n += 1;
                    entered.send(n).unwrap();
                    Ok(Msg::Back(n))
                },
                tx,
                worker,
            );
        });
        assert_eq!(signal.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
        assert_eq!(signal.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
        assert_eq!(rx.recv().unwrap().1, Msg::Back(1));
        assert_eq!(rx.recv().unwrap().1, Msg::Back(2));
        drop(rx);
        reader.join().unwrap();
    }
}
