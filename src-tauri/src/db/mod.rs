pub mod repositories;
pub mod migration;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;
use std::path::PathBuf;
use std::fs;
use tauri::Manager;
use crate::logging::log_event;

pub type DbPool = Pool<SqliteConnectionManager>;

pub struct DatabaseManager {
    pub pool: DbPool,
}

impl DatabaseManager {
    pub fn new(app_handle: &tauri::AppHandle) -> Self {
        let app_dir = app_handle.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("data"));
        if !app_dir.exists() {
            let _ = fs::create_dir_all(&app_dir);
        }
        let db_path = app_dir.join("offline_data.db");
        
        let path_clone = db_path.clone();
        
        // 1. Initial Integrity Check (quick_check)
        if db_path.exists() {
            if let Ok(conn) = Connection::open(&db_path) {
                let mut is_corrupt = false;
                if let Ok(mut stmt) = conn.prepare("PRAGMA quick_check") {
                    if let Ok(mut rows) = stmt.query([]) {
                        if let Ok(Some(row)) = rows.next() {
                            let result: String = row.get(0).unwrap_or_else(|_| "error".to_string());
                            if result.to_lowercase() != "ok" {
                                is_corrupt = true;
                                log_event(&format!("Database integrity check failed: {}", result));
                            }
                        }
                    }
                }
                
                if is_corrupt {
                    let _ = conn.close(); // forcefully drop
                    let corrupt_name = format!("offline_corrupted_{}.db", chrono::Local::now().format("%Y%m%d%H%M%S"));
                    let corrupt_path = app_dir.join(corrupt_name);
                    let _ = fs::rename(&db_path, &corrupt_path);
                    log_event(&format!("Corrupted database renamed to {:?}", corrupt_path));
                }
            }
        }
        
        // 2. Setup r2d2 SQLite Connection Manager
        // Setup initial PRAGMA logic inside the init function of the manager
        let manager = SqliteConnectionManager::file(path_clone).with_init(|c| {
            c.execute_batch(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA auto_vacuum = INCREMENTAL;
                PRAGMA foreign_keys = ON;
                "
            )
        });

        // 3. Create Connection Pool (max 6 connections to avoid overhead)
        let pool = r2d2::Pool::builder()
            .max_size(6)
            .build(manager)
            .expect("Failed to create SQLite connection pool");

        // 4. Schema Migration
        let mut conn = pool.get().expect("Failed to get DB connection for migrations");
        Self::run_migrations(&mut conn);

        // 5. Migrate Legacy JSON if present
        crate::db::migration::check_and_migrate_json_queue(&db_path.parent().unwrap().to_path_buf(), &pool);

        Self { pool }
    }
    
    fn run_migrations(conn: &mut Connection) {
        let user_version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0);
        
        let tx = conn.transaction().expect("Failed to start migration transaction");
        
        if user_version < 1 {
            // Initial Schema (Version 1)
            let _ = tx.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS offline_activities (
                    uuid TEXT PRIMARY KEY,
                    organization_member_id INTEGER NOT NULL,
                    project_id INTEGER,
                    activity_date TEXT NOT NULL,
                    time_slot TEXT NOT NULL,
                    starts_at TEXT NOT NULL,
                    keyboard_seconds INTEGER NOT NULL,
                    mouse_seconds INTEGER NOT NULL,
                    active_seconds INTEGER NOT NULL,
                    tracked_seconds INTEGER NOT NULL,
                    duration_seconds INTEGER NOT NULL,
                    keys_count INTEGER DEFAULT 0,
                    clicks_count INTEGER DEFAULT 0,
                    client_type TEXT NOT NULL,
                    
                    status TEXT NOT NULL DEFAULT 'pending',
                    retry_count INTEGER NOT NULL DEFAULT 0,
                    last_error TEXT,
                    next_retry INTEGER, 
                    created_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_activity_status ON offline_activities(status);
                CREATE INDEX IF NOT EXISTS idx_activity_retry ON offline_activities(next_retry);
                CREATE INDEX IF NOT EXISTS idx_activity_created ON offline_activities(created_at);

                CREATE TABLE IF NOT EXISTS offline_usage (
                    uuid TEXT PRIMARY KEY,
                    usage_type TEXT NOT NULL, /* 'app' or 'url' */
                    organization_member_id INTEGER NOT NULL,
                    project_id INTEGER,
                    name_or_domain TEXT NOT NULL,
                    title_or_url TEXT,
                    time_spent_seconds INTEGER NOT NULL,
                    sessions_added INTEGER NOT NULL DEFAULT 0,
                    usage_date TEXT NOT NULL,
                    recorded_at TEXT NOT NULL,
                    
                    status TEXT NOT NULL DEFAULT 'pending',
                    retry_count INTEGER NOT NULL DEFAULT 0,
                    last_error TEXT,
                    next_retry INTEGER, 
                    created_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_usage_status ON offline_usage(status);
                CREATE INDEX IF NOT EXISTS idx_usage_retry ON offline_usage(next_retry);

                CREATE TABLE IF NOT EXISTS offline_screenshots (
                    uuid TEXT PRIMARY KEY,
                    organization_member_id INTEGER NOT NULL,
                    project_id INTEGER,
                    task_id INTEGER,
                    activity_id TEXT, -- activity UUID ref if necessary
                    screenshot_date TEXT NOT NULL,
                    time_slot TEXT NOT NULL,
                    recorded_at TEXT NOT NULL,
                    screen_number INTEGER NOT NULL,
                    base_name TEXT NOT NULL,
                    
                    status TEXT NOT NULL DEFAULT 'pending',
                    retry_count INTEGER NOT NULL DEFAULT 0,
                    last_error TEXT,
                    next_retry INTEGER, 
                    created_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_screenshot_status ON offline_screenshots(status);
                CREATE INDEX IF NOT EXISTS idx_screenshot_retry ON offline_screenshots(next_retry);

                CREATE TABLE IF NOT EXISTS offline_screenshot_blobs (
                    screenshot_uuid TEXT PRIMARY KEY,
                    blob_data BLOB NOT NULL,
                    FOREIGN KEY (screenshot_uuid) REFERENCES offline_screenshots(uuid) ON DELETE CASCADE
                );
                "
            );
            
            let _ = tx.execute("PRAGMA user_version = 1", []);
            log_event("Database schema migrated to Version 1.");
        }
        if user_version < 2 {
            // Version 2: App Cache and State Consolidation
            let _ = tx.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS local_state (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    state_json TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS cached_organizations (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    member_id INTEGER
                );
                CREATE TABLE IF NOT EXISTS cached_projects (
                    id INTEGER PRIMARY KEY,
                    organization_id INTEGER NOT NULL,
                    name TEXT NOT NULL
                );
                "
            );
            
            let _ = tx.execute("PRAGMA user_version = 2", []);
            log_event("Database schema migrated to Version 2 (Cache Consolidation).");
        }
        
        let _ = tx.commit();
    }
}
