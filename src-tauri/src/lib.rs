mod engine;
mod error;
mod http;
mod logic;
mod paths;
mod tools;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            app.manage(engine::DownloadState::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tools::tools_status,
            tools::install_tools,
            engine::probe_url,
            engine::enqueue_download,
            engine::list_downloads,
            engine::cancel_download,
            engine::update_ytdlp,
            engine::get_settings,
            engine::set_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Get");
}
