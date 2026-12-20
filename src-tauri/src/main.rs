#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod desktop;
mod discovery;
mod input;
mod logs;
mod session;
mod sharing;
mod wire;

#[cfg(target_os = "macos")]
extern "C" {
    fn km_permission_state() -> i32;
    fn km_open_permission(input: bool) -> bool;
}

#[tauri::command]
fn permission_state() -> [bool; 4] {
    #[cfg(target_os = "macos")]
    {
        let flags = unsafe { km_permission_state() };
        [1, 2, 4, 8].map(|mask| flags & mask != 0)
    }
    #[cfg(not(target_os = "macos"))]
    [true, true, false, false]
}

#[tauri::command]
fn open_permission(input: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if unsafe { km_open_permission(input) } {
        return Ok(());
    }
    let _ = input;
    Err("请从已安装的 EdgeHop.app 启动，打开系统设置 → 隐私与安全性，手动添加应用。".into())
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            use tauri::Manager;
            logs::init(app.path().app_log_dir()?)?;
            discovery::init(&app.path().app_local_data_dir()?)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            permission_state,
            open_permission,
            sharing::share_status,
            sharing::reveal_file,
            sharing::clipboard_sync,
            sharing::file_start,
            sharing::file_chunk,
            sharing::file_end,
            sharing::file_abort,
            input::enter_peer,
            input::set_sensitivity,
            logs::open_logs,
            logs::recent_logs,
            session::start,
            session::set_receiver_side,
            session::stop,
            session::status,
            session::confirm
        ])
        .on_window_event(|window, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if session::busy() {
                    api.prevent_close();
                    session::stop();
                    let window = window.clone();
                    std::thread::spawn(move || {
                        while session::busy() {
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        let _ = window.destroy();
                    });
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Unable to run KMShare");
}
