use crate::wire;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const PORT: u16 = 47683;
const TTL: Duration = Duration::from_secs(6);
static IDENTITY: OnceLock<snow::Keypair> = OnceLock::new();
static DEVICES: Mutex<Vec<(Device, Instant)>> = Mutex::new(Vec::new());

#[derive(Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    // Only trust the UDP source address, but include it in the UI response.
    #[serde(skip_deserializing)]
    pub ip: String,
}

fn load_key(dir: &Path) -> wire::Result<snow::Keypair> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("device.key");
    if !path.try_exists().map_err(|e| e.to_string())? {
        let keys = wire::generate_keys()?;
        let tmp = dir.join(format!("{}.tmp", wire::fingerprint(&keys.public)));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp).map_err(|e| e.to_string())?;
        let written = file
            .write_all(&keys.private)
            .and_then(|_| file.write_all(&keys.public))
            .and_then(|_| file.sync_all());
        drop(file);
        // Publish only complete identities. Concurrent launches use the same winner.
        let result = written.and_then(|_| fs::hard_link(&tmp, &path));
        let _ = fs::remove_file(tmp);
        if let Err(e) = result {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.to_string());
            }
        }
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    if data.len() != 64 {
        return Err("设备身份文件损坏".into());
    }
    Ok(snow::Keypair {
        private: data[..32].to_vec(),
        public: data[32..].to_vec(),
    })
}

pub fn identity() -> &'static snow::Keypair {
    IDENTITY
        .get()
        .expect("device identity initialized at startup")
}

pub fn init(dir: &Path) -> wire::Result<()> {
    let keys = load_key(dir)?;
    let own = wire::fingerprint(&keys.public);
    let _ = IDENTITY.set(keys);
    std::thread::spawn(move || {
        if let Err(e) = listen(&own) {
            crate::logs::event("discovery", &e.to_string());
        }
    });
    Ok(())
}

fn listen(own: &str) -> std::io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
    let mut buf = [0; 1024];
    loop {
        let (len, addr) = socket.recv_from(&mut buf)?;
        let SocketAddr::V4(addr) = addr else { continue };
        record(own, *addr.ip(), &buf[..len]);
    }
}
fn record(own: &str, ip: Ipv4Addr, packet: &[u8]) {
    if !crate::session::lan(ip) {
        return;
    }
    let Some(payload) = packet.strip_prefix(b"EdgeHop/1 ") else {
        return;
    };
    let Ok(mut device) = serde_json::from_slice::<Device>(payload) else {
        return;
    };
    if device.id == own
        || device.id.len() != 64
        || !device.id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return;
    }
    device.name = crate::session::clean_name(&device.name);
    device.ip = ip.to_string();
    let mut list = DEVICES.lock().unwrap();
    list.retain(|(d, at)| at.elapsed() < TTL && d.id != device.id);
    if list.len() < 64 {
        list.push((device, Instant::now()));
    }
}

pub fn nearby() -> Vec<Device> {
    let mut devices: Vec<_> = DEVICES
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, at)| at.elapsed() < TTL)
        .map(|(d, _)| d.clone())
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    devices
}

pub fn advertise(name: &str) -> std::io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let data = serde_json::json!({"id":wire::fingerprint(&identity().public),"name":name});
    socket.send_to(
        format!("EdgeHop/1 {data}").as_bytes(),
        (Ipv4Addr::BROADCAST, PORT),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistent_identity_survives_restart() {
        let dir = std::env::temp_dir().join(format!("edgehop-identity-{}", std::process::id()));
        let first = load_key(&dir).unwrap();
        let second = load_key(&dir).unwrap();
        assert!(first.private == second.private && first.public == second.public);
        fs::remove_file(dir.join("device.key")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn discovery_tracks_changed_source_and_expires_stale_devices() {
        let id = "a".repeat(64);
        let packet = format!(
            "EdgeHop/1 {}",
            serde_json::json!({"id":id,"name":"Mac","ip":"10.0.0.99"})
        );
        let first = Ipv4Addr::new(192, 168, 31, 218);
        record(&id, first, packet.as_bytes());
        record("", Ipv4Addr::new(8, 8, 8, 8), packet.as_bytes());
        assert!(nearby().is_empty());
        record("", first, packet.as_bytes());
        record("", Ipv4Addr::new(192, 168, 31, 251), packet.as_bytes());
        assert_eq!(nearby().len(), 1);
        assert_eq!(nearby()[0].ip, "192.168.31.251");
        let response = serde_json::to_value(nearby()).unwrap();
        assert_eq!(response[0]["ip"], "192.168.31.251");
        DEVICES.lock().unwrap()[0].1 -= TTL;
        assert!(nearby().is_empty());
    }
}
