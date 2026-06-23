use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;

fn get_log_path() -> std::path::PathBuf {
    // Write to project root for now, as agreed.
    // In production, this should be in the AppData/Local folder.
    std::path::PathBuf::from("../sync_logs.txt")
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
