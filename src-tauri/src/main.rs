#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod desktop;
mod input;
mod session;
mod wire;
fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            session::start,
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
