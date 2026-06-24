use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;
use tauri::Manager;

use std::sync::OnceLock;
use std::path::PathBuf;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn init_logger(app_handle: &tauri::AppHandle) {
    if let Ok(path) = app_handle.path().app_data_dir() {
        let _ = std::fs::create_dir_all(&path);
        let log_file = path.join("sync_logs.txt");
        let _ = LOG_PATH.set(log_file);
    }
}

fn get_log_path() -> PathBuf {
    LOG_PATH.get().cloned().unwrap_or_else(|| PathBuf::from("sync_logs.txt"))
}

pub fn log_event(message: &str) {
    let now = Local::now();
    let log_line = format!("[{}] {}\n", now.format("%H:%M:%S"), message);

    // Always print to console
    print!("{}", log_line);

    // Append to file silently
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(get_log_path())
    {
        let _ = file.write_all(log_line.as_bytes());
    }
}

pub fn get_recent_logs() -> String {
    std::fs::read_to_string(get_log_path()).unwrap_or_default()
}
