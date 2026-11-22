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
    Enter(i32, i32),
    Ready,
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
    if n == 0 || n > 1024 {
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
pub fn handshake(s: &mut TcpStream, controller: bool) -> Result<(String, Cipher)> {
    // macOS can pass the listener's O_NONBLOCK flag to an accepted socket.
    s.set_nonblocking(false).map_err(|e| e.to_string())?;
    let err = |e: snow::Error| e.to_string();
    let builder = Builder::new("Noise_XX_25519_ChaChaPoly_SHA256".parse().map_err(err)?);
    let keys = builder.generate_keypair().map_err(err)?;
    let b = builder
        .local_private_key(&keys.private)
        .prologue(b"kmshare prototype v1");
    let mut h = if controller {
        b.build_initiator()
    } else {
        b.build_responder()
    }
    .map_err(err)?;
    let mut buf = [0; 1024];
    for turn in 0..3 {
        if (turn % 2 == 0) == controller {
            let n = h.write_message(&[], &mut buf).map_err(err)?;
            frame_write(s, &buf[..n])?;
        } else {
            h.read_message(&frame_read(s)?, &mut buf).map_err(err)?;
        }
    }
    let digest = Sha256::digest(h.get_handshake_hash());
    let code = digest[..8]
        .chunks_exact(2)
        .map(|x| format!("{:02X}{:02X}", x[0], x[1]))
        .collect::<Vec<_>>()
        .join("-");
    Ok((
        code,
        Arc::new(Mutex::new(h.into_transport_mode().map_err(err)?)),
    ))
}
pub fn send(s: &mut TcpStream, c: &Cipher, msg: &Msg) -> Result<()> {
    let data = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
    let mut out = [0; 1024];
    let n = c
        .lock()
        .unwrap()
        .write_message(&data, &mut out)
        .map_err(|e| e.to_string())?;
    frame_write(s, &out[..n])
}
pub fn recv(s: &mut TcpStream, c: &Cipher) -> Result<Msg> {
    let data = frame_read(s)?;
    let mut out = [0; 1024];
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
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (accepted, ready) = std::sync::mpsc::channel();
        let peer = std::thread::spawn(move || {
            let mut s = l.accept().unwrap().0;
            s.set_nonblocking(true).unwrap();
            accepted.send(()).unwrap();
            let (code, c) = handshake(&mut s, false).unwrap();
            assert_eq!(recv(&mut s, &c).unwrap(), Msg::Enter(1, 5000));
            send(&mut s, &c, &Msg::Ready).unwrap();
            code
        });
        let mut s = TcpStream::connect(addr).unwrap();
        ready.recv().unwrap();
        let (code, c) = handshake(&mut s, true).unwrap();
        send(&mut s, &c, &Msg::Enter(1, 5000)).unwrap();
        assert_eq!(recv(&mut s, &c).unwrap(), Msg::Ready);
        assert_eq!(code, peer.join().unwrap());
    }
}
