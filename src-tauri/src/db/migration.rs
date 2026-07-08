use std::fs;
use std::path::PathBuf;
use crate::persistence::OfflineQueue;
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;

pub fn check_and_migrate_json_queue(app_data_dir: &PathBuf, pool: &Pool<SqliteConnectionManager>) {
    let json_path = app_data_dir.join("offline_queue.json");
    if !json_path.exists() {
        return;
    }
    
    // Read and parse
    let content = match fs::read_to_string(&json_path) {
        Ok(c) => c,
        Err(_) => return,
    };
    
    let queue: OfflineQueue = match serde_json::from_str(&content) {
        Ok(q) => q,
        Err(_) => return,
    };
    
    // If totally empty, just delete or rename and move on
    if queue.screenshots.is_empty() && queue.activities.is_empty() && queue.usage_batches.is_empty() {
        let _ = fs::rename(&json_path, app_data_dir.join("offline_queue.json.bak"));
        return;
    }
    
    crate::logging::log_event("Found legacy offline_queue.json. Migrating to SQLite...");
    
    let conn = match pool.get() {
        Ok(c) => c,
        Err(e) => {
            crate::logging::log_event(&format!("Failed to get DB connection for migration: {}", e));
            return;
        }
    };
    
    // Migrate Activities
    for act in queue.activities {
        let _ = crate::db::repositories::activity::insert_activity(
            &conn, 
            &act, 
            0, 
            0
        );
    }
    
    // Migrate Usages
    for batch in queue.usage_batches {
        for app in batch.app_usage {
            let _ = crate::db::repositories::usage::insert_app_usage(&conn, &app, &batch.recorded_at);
        }
        for url in batch.url_usage {
            let _ = crate::db::repositories::usage::insert_url_usage(&conn, &url, &batch.recorded_at);
        }
    }
    
    // Migrate Screenshots
    for shot in queue.screenshots {
        let _ = crate::db::repositories::screenshot::insert_screenshot(&conn, shot, None);
    }
    
    crate::logging::log_event("Legacy migration complete. Renaming file to .bak to prevent re-migration.");
    
    // Rename to prevent re-importing
    let bak_path = app_data_dir.join("offline_queue.json.bak");
    if let Err(e) = fs::rename(&json_path, &bak_path) {
        crate::logging::log_event(&format!("Failed renaming legacy JSON: {}", e));
    }
}
