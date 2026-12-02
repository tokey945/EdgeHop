use crate::wire::{Msg, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

const CHUNK: usize = 32 * 1024;
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);
extern "C" {
    fn km_clip_version() -> u64;
}
fn version() -> u64 {
    unsafe { km_clip_version() }
}

#[derive(Clone, Serialize)]
pub struct Item {
    id: u64,
    incoming: bool,
    name: String,
    total: u64,
    done: u64,
    state: String,
    #[serde(skip)]
    saved_path: Option<PathBuf>,
    can_reveal: bool,
}
#[derive(Clone, Serialize)]
pub struct View {
    enabled: bool,
    clipboard: String,
    items: Vec<Item>,
}
struct Request(Msg, mpsc::Sender<Result<()>>);
struct Shared {
    view: View,
    link: Option<(mpsc::SyncSender<Request>, thread::Thread)>,
}
fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Shared {
            view: View {
                enabled: true,
                clipboard: String::new(),
                items: vec![],
            },
            link: None,
        })
    })
}
#[tauri::command]
pub fn share_status() -> View {
    shared().lock().unwrap().view.clone()
}
#[tauri::command]
pub fn clipboard_sync(enabled: bool) {
    let mut s = shared().lock().unwrap();
    s.view.enabled = enabled;
    s.view.clipboard.clear();
}
async fn enqueue(msg: Msg) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    {
        let s = shared().lock().unwrap();
        let (link, worker) = s.link.as_ref().ok_or("请先连接设备")?;
        link.try_send(Request(msg, tx))
            .map_err(|_| "传输队列繁忙")?;
        worker.unpark();
    }
    tauri::async_runtime::spawn_blocking(move || rx.recv().map_err(|_| "连接已断开")?)
        .await
        .map_err(|e| e.to_string())?
}
fn saved_file(id: u64) -> Result<PathBuf> {
    let path = shared()
        .lock()
        .unwrap()
        .view
        .items
        .iter()
        .find(|item| item.incoming && item.id == id)
        .and_then(|item| item.saved_path.clone())
        .ok_or("没有可打开的本地接收文件")?;
    match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(path),
        Ok(_) => Err("文件已移动或删除，原位置已找不到该文件".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("文件已移动或删除，原位置已找不到该文件".into())
        }
        Err(e) => Err(format!("无法访问保存位置：{e}")),
    }
}
#[tauri::command]
pub fn reveal_file(id: u64) -> Result<()> {
    let path = saved_file(id)?;
    #[cfg(windows)]
    let result = std::process::Command::new("explorer.exe")
        .arg(path.parent().ok_or("保存目录不可用")?)
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .spawn();
    result
        .map(|_| ())
        .map_err(|e| format!("无法打开保存位置：{e}"))
}
const MAX_IMAGE: usize = 64 * 1024 * 1024;
fn image_size(w: usize, h: usize) -> Option<usize> {
    w.checked_mul(h)?
        .checked_mul(4)
        .filter(|n| *n > 0 && *n <= MAX_IMAGE)
}
struct ImageBuffer {
    width: usize,
    height: usize,
    size: usize,
    data: Vec<u8>,
}
impl ImageBuffer {
    fn append(&mut self, encoded: &str) -> Result<bool> {
        let bytes = STANDARD.decode(encoded).map_err(|_| "无效图片数据")?;
        if bytes.is_empty() || bytes.len() > CHUNK || bytes.len() > self.size - self.data.len() {
            return Err("图片数据长度有误".into());
        }
        self.data.extend(bytes);
        Ok(self.data.len() == self.size)
    }
}
fn validate(name: &str, total: u64) -> Result<()> {
    if name.trim().is_empty()
        || name.starts_with('.')
        || name.ends_with([' ', '.'])
        || name.len() > 240
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || total > MAX_FILE
    {
        return Err("文件名无效或文件超过 4 GiB".into());
    }
    let stem = name.split('.').next().unwrap().trim_end().to_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    if ["CON", "NUL", "PRN", "AUX", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || port.is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        return Err("系统保留文件名".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn file_start(name: String, total: u64) -> Result<u64> {
    validate(&name, total)?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    enqueue(Msg::FileStart(id, name, total)).await?;
    Ok(id)
}
#[tauri::command]
pub async fn file_chunk(id: u64, data: String) -> Result<()> {
    enqueue(Msg::FileChunk(id, data)).await
}
#[tauri::command]
pub async fn file_end(id: u64) -> Result<()> {
    enqueue(Msg::FileEnd(id)).await
}
#[tauri::command]
pub async fn file_abort(id: u64) -> Result<()> {
    enqueue(Msg::FileAbort(id)).await
}

fn add(id: u64, incoming: bool, name: &str, total: u64) {
    let mut s = shared().lock().unwrap();
    if s.view.items.len() >= 32 {
        if let Some(i) = s
            .view
            .items
            .iter()
            .rposition(|r| r.state != "传输中" && r.state != "等待接收确认")
        {
            s.view.items.remove(i);
        }
    }
    s.view.items.insert(
        0,
        Item {
            id,
            incoming,
            name: name.into(),
            total,
            done: 0,
            state: "传输中".into(),
            saved_path: None,
            can_reveal: false,
        },
    );
}
fn update(id: u64, incoming: bool, done: Option<u64>, state: &str) {
    if let Some(i) = shared()
        .lock()
        .unwrap()
        .view
        .items
        .iter_mut()
        .find(|i| i.id == id && i.incoming == incoming)
    {
        if let Some(n) = done {
            i.done = n
        }
        i.state = state.into();
    }
}
// Publish a completed file in the same directory without replacing an existing entry.
fn publish_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn MoveFileW(from: *const u16, to: *const u16) -> i32;
        }
        let wide = |p: &std::path::Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let (from, to) = (wide(from), wide(to));
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } != 0 {
            return Ok(());
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        extern "C" {
            fn km_publish_file(from: *const std::ffi::c_char, to: *const std::ffi::c_char) -> i32;
        }
        let from = CString::new(from.as_os_str().as_bytes())?;
        let to = CString::new(to.as_os_str().as_bytes())?;
        if unsafe { km_publish_file(from.as_ptr(), to.as_ptr()) } == 0 {
            return Ok(());
        }
    }
    Err(std::io::Error::last_os_error())
}

enum ClipboardData {
    Image(arboard::ImageData<'static>),
    Text(String),
}
fn read_clipboard() -> std::result::Result<ClipboardData, arboard::Error> {
    let mut clip = arboard::Clipboard::new()?;
    match clip.get_image() {
        Ok(img) => Ok(ClipboardData::Image(img)),
        Err(arboard::Error::ClipboardOccupied) => Err(arboard::Error::ClipboardOccupied),
        Err(_) => clip.get_text().map(ClipboardData::Text),
    }
}
#[derive(Default)]
struct ClipboardRetries {
    version: u64,
    attempts: u8,
}
impl ClipboardRetries {
    fn retry(&mut self, version: u64) -> bool {
        if self.version != version {
            self.version = version;
            self.attempts = 0;
        }
        self.attempts += 1;
        self.attempts < 5
    }
}
struct Incoming {
    id: u64,
    file: Option<File>,
    temp: PathBuf,
    target: PathBuf,
    total: u64,
    done: u64,
}
impl Drop for Incoming {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.temp);
    }
}
pub struct Session {
    rx: mpsc::Receiver<Request>,
    folder: Option<PathBuf>,
    incoming: Option<Incoming>,
    outgoing: Option<(u64, u64, u64)>,
    images_supported: bool,
    sending_image: Option<(Vec<u8>, usize)>,
    receiving_image: Option<ImageBuffer>,
    handoff: Option<u64>,
    clip_version: u64,
    retries: ClipboardRetries,
    last: Instant,
}
impl Session {
    pub fn new(folder: Option<PathBuf>, images_supported: bool) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let mut s = shared().lock().unwrap();
        s.link = Some((tx, thread::current()));
        s.view.items.clear();
        s.view.clipboard.clear();
        Self {
            rx,
            folder,
            incoming: None,
            outgoing: None,
            images_supported,
            sending_image: None,
            receiving_image: None,
            handoff: None,
            clip_version: version(),
            retries: Default::default(),
            last: Instant::now(),
        }
    }
    fn create(&self, id: u64, name: &str, total: u64) -> Result<Incoming> {
        validate(name, total)?;
        let folder = self
            .folder
            .as_ref()
            .ok_or("下载目录不可用")?
            .join("EdgeHop");
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let target = folder.join(name);
        if target.exists() {
            return Err("下载目录已有同名文件".into());
        }
        let temp = folder.join(format!(
            ".edgehop-{}-{}.part",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::create_new(&temp).map_err(|e| e.to_string())?;
        Ok(Incoming {
            id,
            file: Some(file),
            temp,
            target,
            total,
            done: 0,
        })
    }
    pub fn receive(&mut self, msg: Msg) -> Result<Option<Msg>> {
        match msg {
            Msg::ImageStart(w, h) => {
                let size = image_size(w as usize, h as usize).ok_or("图片尺寸超过限制")?;
                self.receiving_image = None;
                if self.images_supported && shared().lock().unwrap().view.enabled {
                    self.receiving_image = Some(ImageBuffer {
                        width: w as usize,
                        height: h as usize,
                        size,
                        data: Vec::new(),
                    });
                }
            }
            Msg::ImageChunk(encoded) => {
                if !shared().lock().unwrap().view.enabled || version() != self.clip_version {
                    self.receiving_image = None;
                }
                if let Some(img) = &mut self.receiving_image {
                    if img.append(&encoded)? {
                        let img = self.receiving_image.take().unwrap();
                        let result = arboard::Clipboard::new().and_then(|mut c| {
                            c.set_image(arboard::ImageData {
                                width: img.width,
                                height: img.height,
                                bytes: img.data.into(),
                            })
                        });
                        self.clip_version = version();
                        self.sending_image = None;
                        shared().lock().unwrap().view.clipboard = if result.is_ok() {
                            "图片已同步，可直接粘贴"
                        } else {
                            "系统剪贴板暂不可写"
                        }
                        .into();
                    }
                }
            }
            Msg::Clipboard(encoded) => {
                self.receiving_image = None;
                self.sending_image = None;
                if shared().lock().unwrap().view.enabled {
                    let bytes = STANDARD.decode(encoded).map_err(|_| "无效文本")?;
                    let text = String::from_utf8(bytes).map_err(|_| "无效文本")?;
                    let result = arboard::Clipboard::new().and_then(|mut c| c.set_text(text));
                    self.clip_version = version();
                    shared().lock().unwrap().view.clipboard = if result.is_ok() {
                        "已同步至本机，可直接粘贴"
                    } else {
                        "系统剪贴板暂不可写"
                    }
                    .into();
                }
            }
            Msg::FileStart(id, name, total) => {
                if self.incoming.is_some() {
                    return Ok(Some(Msg::FileResult(id, "正在接收其他文件".into())));
                }
                add(id, true, &name, total);
                match self.create(id, &name, total) {
                    Ok(f) => self.incoming = Some(f),
                    Err(e) => {
                        update(id, true, None, &e);
                        return Ok(Some(Msg::FileResult(id, e)));
                    }
                }
            }
            Msg::FileChunk(id, data) => {
                let Some(f) = self.incoming.as_mut().filter(|f| f.id == id) else {
                    return Ok(None);
                };
                let bytes = STANDARD.decode(data).map_err(|_| "无效文件数据")?;
                if bytes.len() > CHUNK || f.done + bytes.len() as u64 > f.total {
                    return Err("文件大小不匹配".into());
                }
                if let Err(e) = f.file.as_mut().unwrap().write_all(&bytes) {
                    self.incoming.take();
                    update(id, true, None, &e.to_string());
                    return Ok(Some(Msg::FileResult(id, e.to_string())));
                }
                f.done += bytes.len() as u64;
                update(id, true, Some(f.done), "传输中");
            }
            Msg::FileEnd(id) => {
                if self.incoming.as_ref().map(|f| f.id) != Some(id) {
                    return Ok(None);
                }
                let mut f = self.incoming.take().unwrap();
                let result = if f.done != f.total {
                    Err("文件不完整".into())
                } else {
                    let file = f.file.take().unwrap();
                    file.sync_all()
                        .and_then(|_| {
                            drop(file);
                            publish_file(&f.temp, &f.target)
                        })
                        .map_err(|e| e.to_string())
                };
                if result.is_ok() {
                    if let Some(row) = shared()
                        .lock()
                        .unwrap()
                        .view
                        .items
                        .iter_mut()
                        .find(|r| r.id == id && r.incoming)
                    {
                        row.saved_path = Some(f.target.clone());
                        row.can_reveal = true;
                    }
                }
                let error = result.err().unwrap_or_default();
                update(
                    id,
                    true,
                    None,
                    if error.is_empty() {
                        "已保存至 下载/EdgeHop"
                    } else {
                        &error
                    },
                );
                return Ok(Some(Msg::FileResult(id, error)));
            }
            Msg::FileResult(id, error) => {
                if self.outgoing.map(|f| f.0) == Some(id) {
                    self.outgoing = None;
                }
                update(
                    id,
                    false,
                    None,
                    if error.is_empty() {
                        "对端已保存"
                    } else {
                        &error
                    },
                );
            }
            Msg::FileAbort(id) => {
                if self.incoming.as_ref().map(|f| f.id) == Some(id) {
                    self.incoming.take();
                    update(id, true, None, "已取消");
                }
            }
            _ => unreachable!(),
        }
        Ok(None)
    }
    pub fn handoff(&mut self) {
        if shared().lock().unwrap().view.enabled {
            self.handoff = Some(version());
            self.retries = Default::default();
        }
    }
    pub fn tick(&mut self, mut send: impl FnMut(&Msg) -> Result<()>) -> Result<()> {
        if self.handoff.is_some() || self.last.elapsed() >= Duration::from_millis(100) {
            self.last = Instant::now();
            let enabled = shared().lock().unwrap().view.enabled;
            let seq = version();
            if !enabled || seq != self.clip_version {
                self.sending_image = None;
                self.receiving_image = None;
            }
            let mut retry = false;
            if enabled && self.handoff == Some(seq) {
                match read_clipboard() {
                    Ok(ClipboardData::Image(img)) => {
                        if !self.images_supported {
                            shared().lock().unwrap().view.clipboard =
                                "对端版本不支持图片同步".into();
                        } else if image_size(img.width, img.height) == Some(img.bytes.len()) {
                            send(&Msg::ImageStart(img.width as u32, img.height as u32))?;
                            self.sending_image = Some((img.bytes.into_owned(), 0));
                            shared().lock().unwrap().view.clipboard = "正在同步图片…".into();
                        } else {
                            shared().lock().unwrap().view.clipboard =
                                "图片像素数据超过 64 MiB，未同步".into();
                        }
                    }
                    Ok(ClipboardData::Text(text)) => {
                        if text.len() <= 40 * 1024 {
                            send(&Msg::Clipboard(STANDARD.encode(text)))?;
                            shared().lock().unwrap().view.clipboard = "已发送最新复制的文字".into();
                        } else {
                            shared().lock().unwrap().view.clipboard =
                                "文字超过 40 KiB，未同步".into();
                        }
                    }
                    Err(arboard::Error::ClipboardOccupied) => {
                        retry = self.retries.retry(seq);
                        if !retry {
                            shared().lock().unwrap().view.clipboard =
                                "剪贴板持续被占用，请重新复制".into();
                        }
                    }
                    Err(arboard::Error::ContentNotAvailable) => {}
                    Err(e) => {
                        shared().lock().unwrap().view.clipboard = format!("无法读取剪贴板：{e}");
                    }
                }
            }
            if !retry {
                self.handoff = None;
                self.clip_version = seq;
                self.retries = Default::default();
            }
        }
        if self.sending_image.is_some() && !shared().lock().unwrap().view.enabled {
            self.sending_image = None;
        }
        if let Some((pixels, offset)) = &mut self.sending_image {
            let end = (*offset + CHUNK).min(pixels.len());
            send(&Msg::ImageChunk(STANDARD.encode(&pixels[*offset..end])))?;
            *offset = end;
            if end == pixels.len() {
                self.sending_image = None;
                shared().lock().unwrap().view.clipboard = "图片已发送".into();
            } else {
                thread::current().unpark();
            }
        }
        if let Ok(Request(msg, reply)) = self.rx.try_recv() {
            let result = match &msg {
                Msg::FileStart(id, name, total) if self.outgoing.is_none() => {
                    self.outgoing = Some((*id, 0, *total));
                    add(*id, false, name, *total);
                    Ok(())
                }
                Msg::FileChunk(id, data) if self.outgoing.map(|f| f.0) == Some(*id) => {
                    let f = self.outgoing.as_mut().unwrap();
                    match STANDARD.decode(data) {
                        Ok(bytes) if bytes.len() <= CHUNK && f.1 + bytes.len() as u64 <= f.2 => {
                            f.1 += bytes.len() as u64;
                            update(*id, false, Some(f.1), "传输中");
                            Ok(())
                        }
                        _ => Err("文件数据无效".into()),
                    }
                }
                Msg::FileEnd(id) if self.outgoing.is_some_and(|f| f.0 == *id && f.1 == f.2) => {
                    update(*id, false, None, "等待接收确认");
                    Ok(())
                }
                Msg::FileAbort(id) if self.outgoing.map(|f| f.0) == Some(*id) => {
                    self.outgoing = None;
                    update(*id, false, None, "已取消");
                    Ok(())
                }
                _ => Err("文件任务已结束或正在传输其他文件".into()),
            };
            if result.is_ok() {
                send(&msg)?;
            }
            let _ = reply.send(result);
        }
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let mut s = shared().lock().unwrap();
        s.link = None;
        for row in &mut s.view.items {
            if row.state == "传输中" || row.state == "等待接收确认" {
                row.state = "连接中断".into();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_files_commit_cancel_and_preserve_existing_data() {
        let dir = std::env::temp_dir().join(format!(
            "edgehop-unit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let folder = dir.join("EdgeHop");
        let mut session = Session::new(Some(dir.clone()), true);
        let data = [0, 255, 128, 42];
        assert!(session
            .receive(Msg::FileStart(7, "测试.bin".into(), 4))
            .unwrap()
            .is_none());
        for part in data.chunks(2) {
            session
                .receive(Msg::FileChunk(7, STANDARD.encode(part)))
                .unwrap();
        }
        assert_eq!(
            session.receive(Msg::FileEnd(7)).unwrap(),
            Some(Msg::FileResult(7, String::new()))
        );
        assert_eq!(fs::read(folder.join("测试.bin")).unwrap(), data);
        assert!(
            matches!(session.receive(Msg::FileStart(8,"测试.bin".into(),0)).unwrap(),Some(Msg::FileResult(8,e)) if !e.is_empty())
        );
        session
            .receive(Msg::FileStart(9, "取消.bin".into(), 100))
            .unwrap();
        session.receive(Msg::FileAbort(9)).unwrap();
        session
            .receive(Msg::FileStart(10, "空文件".into(), 0))
            .unwrap();
        assert_eq!(
            session.receive(Msg::FileEnd(10)).unwrap(),
            Some(Msg::FileResult(10, String::new()))
        );
        session
            .receive(Msg::FileStart(11, "中断.bin".into(), 100))
            .unwrap();
        assert_eq!(saved_file(7).unwrap(), folder.join("测试.bin"));
        fs::remove_file(folder.join("测试.bin")).unwrap();
        assert!(saved_file(7).unwrap_err().contains("已移动或删除"));
        drop(session);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn clipboard_image_preserves_rgba_across_frames() {
        let size = image_size(256, 65).unwrap();
        let pixels: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let mut image = ImageBuffer {
            width: 256,
            height: 65,
            size,
            data: Vec::new(),
        };
        for (i, part) in pixels.chunks(CHUNK).enumerate() {
            assert_eq!(
                image.append(&STANDARD.encode(part)).unwrap(),
                (i + 1) * CHUNK >= size
            );
        }
        assert_eq!(image.data, pixels);
        assert!(image.append("AAAA").is_err());
        assert!(image_size(usize::MAX, 2).is_none());
        assert!(image_size(0, 1).is_none());
    }

    #[test]
    fn occupied_clipboard_retries_are_bounded_per_change() {
        let mut retries = ClipboardRetries::default();
        for _ in 0..4 {
            assert!(retries.retry(10));
        }
        assert!(!retries.retry(10));
        assert!(retries.retry(11));
    }
    #[test]
    fn publish_preserves_destination_created_after_transfer_started() {
        let root = std::env::temp_dir().join(format!(
            "edgehop-publish-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let temp = root.join("partial");
        let target = root.join("final");
        fs::write(&temp, b"incoming").unwrap();
        fs::write(&target, b"existing").unwrap();
        assert!(publish_file(&temp, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"existing");
        fs::remove_file(&target).unwrap();
        publish_file(&temp, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"incoming");
        assert!(!temp.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reject_unsafe_file_names() {
        for name in ["../outside", "a:b", "x/y", "CON.txt", "nul", "a\\b", "x."] {
            assert!(validate(name, 0).is_err(), "{name}");
        }
        assert!(validate("项目说明.txt", 0).is_ok());
    }
}
