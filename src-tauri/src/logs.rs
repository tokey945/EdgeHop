use std::{
    fs::{self, OpenOptions},
    io::{self, BufRead, BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static WRITER: Mutex<()> = Mutex::new(());
const LIMIT: u64 = 1024 * 1024;

pub fn init(dir: PathBuf) -> io::Result<()> {
    fs::create_dir_all(&dir)?;
    let _ = DIRECTORY.set(dir);
    event(
        "launch",
        concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION")),
    );
    Ok(())
}

fn append(dir: &Path, line: &str) -> io::Result<()> {
    let path = dir.join("edgehop.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= LIMIT) {
        let previous = dir.join("edgehop.previous.log");
        if previous.exists() {
            fs::remove_file(&previous)?;
        }
        fs::rename(&path, previous)?;
    }
    writeln!(
        OpenOptions::new().create(true).append(true).open(path)?,
        "{line}"
    )
}

pub fn event(kind: &str, detail: &str) {
    if let Some(dir) = DIRECTORY.get() {
        let _guard = WRITER.lock().unwrap();
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let line = serde_json::json!({"utc_ms":timestamp as u64,"pid":std::process::id(),"os":std::env::consts::OS,"event":kind,"detail":detail});
        if let Err(error) = append(dir, &line.to_string()) {
            eprintln!("session log: {error}");
        }
    }
}

#[tauri::command]
pub fn open_logs() -> Result<(), String> {
    let path = DIRECTORY.get().ok_or("日志目录不可用")?;
    #[cfg(windows)]
    let opener = "explorer.exe";
    #[cfg(target_os = "macos")]
    let opener = "/usr/bin/open";
    std::process::Command::new(opener)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn recent_logs() -> Result<Vec<serde_json::Value>, String> {
    let dir = DIRECTORY.get().ok_or("日志目录不可用")?;
    let _guard = WRITER.lock().unwrap();
    let file = fs::File::open(dir.join("edgehop.log")).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut reader = BufReader::new(file);
    if len > 65536 {
        reader
            .seek(SeekFrom::Start(len - 65536))
            .map_err(|e| e.to_string())?;
        reader
            .read_until(b'\n', &mut Vec::new())
            .map_err(|e| e.to_string())?;
    }
    let mut rows = std::collections::VecDeque::with_capacity(200);
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Ok(entry) = serde_json::from_str(&line) {
            if rows.len() == 200 {
                rows.pop_front();
            }
            rows.push_back(entry);
        }
    }
    Ok(rows.into())
}
