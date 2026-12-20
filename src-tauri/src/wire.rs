use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snow::{Builder, TransportState};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{Arc, Mutex},
};

pub type Result<T> = std::result::Result<T, String>;
pub type Cipher = Arc<Mutex<TransportState>>;
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub enum Msg {
    Accept,
    Goodbye,
    DeviceName(String),
    Clipboard(String),
    ImageStart(u32, u32),
    ImageChunk(String),
    FileStart(u64, String, u64),
    FileChunk(u64, String),
    FileEnd(u64),
    FileAbort(u64),
    FileResult(u64, String),
    Enter(i32, i32),
    Ready,
    Layout(i32),
    Input(i32, i32, i32),
    Back(i32),
    Pulse,
    Probe,
    ProbeAck,
}

fn frame_read(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut len = [0; 2];
    s.read_exact(&mut len).map_err(|e| e.to_string())?;
    let n = u16::from_be_bytes(len) as usize;
    if n == 0 || n > 60000 {
        return Err("无效的数据帧".into());
    }
    let mut data = vec![0; n];
    s.read_exact(&mut data).map_err(|e| e.to_string())?;
    Ok(data)
}
fn frame_write(s: &mut TcpStream, data: &[u8]) -> Result<()> {
    let mut bytes = Vec::with_capacity(data.len() + 2);
    bytes.extend_from_slice(&(data.len() as u16).to_be_bytes());
    bytes.extend_from_slice(data);
    s.write_all(&bytes).map_err(|e| e.to_string())
}
const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
pub fn generate_keys() -> Result<snow::Keypair> {
    Builder::new(PATTERN.parse().map_err(|e: snow::Error| e.to_string())?)
        .generate_keypair()
        .map_err(|e| e.to_string())
}
pub fn fingerprint(public: &[u8]) -> String {
    format!("{:x}", Sha256::digest(public))
}
pub struct Handshake {
    pub code: String,
    pub cipher: Cipher,
    pub platform: String,
    pub names_supported: bool,
    pub images_supported: bool,
    pub duplex: bool,
    pub requested_side: Option<i32>,
    pub peer_id: String,
}
pub fn handshake(
    s: &mut TcpStream,
    controller: bool,
    keys: &snow::Keypair,
    receiver_side: i32,
) -> Result<Handshake> {
    // macOS can pass the listener's O_NONBLOCK flag to an accepted socket.
    s.set_nonblocking(false).map_err(|e| e.to_string())?;
    let err = |e: snow::Error| e.to_string();
    let builder = Builder::new(PATTERN.parse().map_err(err)?);

    let b = builder
        .local_private_key(&keys.private)
        .prologue(b"edgehop session v2");
    let mut h = if controller {
        b.build_initiator()
    } else {
        b.build_responder()
    }
    .map_err(err)?;
    let mut buf = [0; 1024];
    let mut platform = String::new();
    let mut names_supported = false;
    let mut images_supported = false;
    let mut duplex = false;
    // Keep the existing suffix so older controllers still negotiate duplex.
    // Layout remains authoritative and is sent from the controller's perspective.
    let hint = match (controller, receiver_side) {
        (false, -1) => "peer-left+",
        (false, 1) => "peer-right+",
        _ => "",
    };
    let mut requested_side = None;
    let duplex_caps = format!("{hint}{}+duplex+image+name", std::env::consts::OS);
    let image_caps = format!("{}+image+name", std::env::consts::OS);
    let extended = format!("{}+name", std::env::consts::OS);
    for turn in 0..3 {
        if (turn % 2 == 0) == controller {
            let info = if turn == 0 {
                b"name-v1+image+duplex".as_slice()
            } else if duplex {
                duplex_caps.as_bytes()
            } else if images_supported {
                image_caps.as_bytes()
            } else if names_supported {
                extended.as_bytes()
            } else {
                std::env::consts::OS.as_bytes()
            };
            let n = h.write_message(info, &mut buf).map_err(err)?;
            frame_write(s, &buf[..n])?;
        } else {
            let n = h.read_message(&frame_read(s)?, &mut buf).map_err(err)?;
            if turn == 0 {
                duplex = &buf[..n] == b"name-v1+image+duplex";
                images_supported = duplex || &buf[..n] == b"name-v1+image";
                names_supported = images_supported || &buf[..n] == b"name-v1";
            } else {
                let raw = &buf[..n];
                names_supported = raw.ends_with(b"+name");
                let os = raw.strip_suffix(b"+name").unwrap_or(raw);
                images_supported = os.ends_with(b"+image");
                let os = os.strip_suffix(b"+image").unwrap_or(os);
                duplex = os.ends_with(b"+duplex");
                let os = os.strip_suffix(b"+duplex").unwrap_or(os);
                let os = if controller && duplex {
                    if let Some(platform) = os.strip_prefix(b"peer-left+") {
                        requested_side = Some(-1);
                        platform
                    } else if let Some(platform) = os.strip_prefix(b"peer-right+") {
                        requested_side = Some(1);
                        platform
                    } else {
                        os
                    }
                } else {
                    os
                };
                platform = match os {
                    b"windows" => "windows",
                    b"macos" => "macos",
                    _ => "",
                }
                .into();
            }
        }
    }
    let digest = Sha256::digest(h.get_handshake_hash());
    let code = digest[..8]
        .chunks_exact(2)
        .map(|x| format!("{:02X}{:02X}", x[0], x[1]))
        .collect::<Vec<_>>()
        .join("-");
    Ok(Handshake {
        peer_id: fingerprint(h.get_remote_static().ok_or("缺少对端身份")?),
        code,
        cipher: Arc::new(Mutex::new(h.into_transport_mode().map_err(err)?)),
        platform,
        names_supported,
        images_supported,
        duplex,
        requested_side,
    })
}
pub fn send(s: &mut TcpStream, c: &Cipher, msg: &Msg) -> Result<()> {
    let data = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
    let mut out = vec![0; data.len() + 16];
    let n = c
        .lock()
        .unwrap()
        .write_message(&data, &mut out)
        .map_err(|e| e.to_string())?;
    frame_write(s, &out[..n])
}
pub fn recv(s: &mut TcpStream, c: &Cipher) -> Result<Msg> {
    let data = frame_read(s)?;
    let mut out = vec![0; data.len()];
    let n = c
        .lock()
        .unwrap()
        .read_message(&data, &mut out)
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&out[..n]).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_loopback() {
        for side in [-1, 0, 1] {
            check_layout(side);
        }
    }
    fn check_layout(side: i32) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (accepted, ready) = std::sync::mpsc::channel();
        let peer = std::thread::spawn(move || {
            let mut s = l.accept().unwrap().0;
            s.set_nonblocking(true).unwrap();
            accepted.send(()).unwrap();
            let Handshake {
                code,
                cipher: c,
                platform,
                names_supported: names,
                images_supported: images,
                duplex,
                ..
            } = handshake(&mut s, false, &generate_keys().unwrap(), side).unwrap();
            assert!(names && images && duplex);
            assert_eq!(platform, std::env::consts::OS);
            assert_eq!(recv(&mut s, &c).unwrap(), Msg::Enter(1, 5000));
            send(&mut s, &c, &Msg::Ready).unwrap();
            let msg = recv(&mut s, &c).unwrap();
            assert!(matches!(&msg,Msg::Clipboard(t) if t.len()==55000));
            send(&mut s, &c, &msg).unwrap();
            code
        });
        let mut s = TcpStream::connect(addr).unwrap();
        ready.recv().unwrap();
        let Handshake {
            code,
            cipher: c,
            platform,
            names_supported: names,
            images_supported: images,
            duplex,
            requested_side,
            ..
        } = handshake(&mut s, true, &generate_keys().unwrap(), 0).unwrap();
        assert_eq!(requested_side, (side != 0).then_some(side));
        assert!(names && images && duplex);
        assert_eq!(platform, std::env::consts::OS);
        send(&mut s, &c, &Msg::Enter(1, 5000)).unwrap();
        assert_eq!(recv(&mut s, &c).unwrap(), Msg::Ready);
        let text = Msg::Clipboard("a".repeat(55000));
        send(&mut s, &c, &text).unwrap();
        assert_eq!(recv(&mut s, &c).unwrap(), text);
        assert_eq!(code, peer.join().unwrap());
    }
}
