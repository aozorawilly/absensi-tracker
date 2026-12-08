use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::Manager;
use crate::models::{ActivityRecord, AppUsageLog, UrlUsageLog, ScreenshotRecord, Organization, Project};

fn default_version() -> u32 {
    1
}
fn default_true() -> bool {
    true
}
fn default_false() -> bool {
    false
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LocalState {
    #[serde(default = "default_version")]
    pub version: u32,
    pub last_update_date: String, // YYYY-MM-DD
    pub last_user_id: Option<String>,
    #[serde(skip)]
    pub auth_token: Option<String>,
    pub user_email: Option<String>,
    pub user_nickname: Option<String>,
    #[serde(default)]
    pub org_seconds: std::collections::HashMap<i64, i32>,

    // Version 2 fields
    #[serde(default)]
    pub last_org_id: Option<i64>,
    #[serde(default)]
    pub last_org_name: Option<String>,
    #[serde(default)]
    pub last_project_id: Option<i64>,
    #[serde(default)]
    pub last_project_name: Option<String>,
    #[serde(default = "default_true")]
    pub launch_on_startup: bool,
    #[serde(default = "default_false")]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,

    // Token management & session persistence
    #[serde(skip)]
    pub refresh_token: Option<String>,
    #[serde(skip)]
    pub token_expires_at: Option<i64>, // Unix timestamp in seconds

    // Tracking state
    #[serde(default = "default_false")]
    pub is_tracking_running: bool,
    #[serde(default)]
    pub timer_last_updated: Option<i64>, // Unix timestamp in seconds
    #[serde(default)]
    pub active_org_id: Option<i64>,
    #[serde(default)]
    pub active_project_id: Option<i64>,

    // Extension pairing
    /// List token pairing aktif per browser. Support multi-browser (Chrome + Edge, dll).
    /// JSON key tetap "extension_pairing_token" (singular) untuk backward compat dengan
    /// record lama — custom deserializer handle migrasi otomatis dari String ke Vec.
    #[serde(
        rename = "extension_pairing_token",
        deserialize_with = "deserialize_token_list",
        default
    )]
    pub extension_pairing_tokens: Vec<String>,
}

impl Default for LocalState {
    fn default() -> Self {
        Self {
            version: 2,
            last_update_date: String::new(),
            last_user_id: None,
            auth_token: None,
            user_email: None,
            user_nickname: None,
            org_seconds: std::collections::HashMap::new(),
            last_org_id: None,
            last_org_name: None,
            last_project_id: None,
            last_project_name: None,
            launch_on_startup: true,
            start_minimized: false,
            minimize_to_tray: true,
            refresh_token: None,
            token_expires_at: None,
            is_tracking_running: false,
            timer_last_updated: None,
            active_org_id: None,
            active_project_id: None,
            extension_pairing_tokens: vec![],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OfflineScreenshot {
    pub base_name: String,
    pub data: Vec<u8>,
    pub metadata: ScreenshotRecord,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OfflineUsage {
    pub app_usage: Vec<AppUsageLog>,
    pub url_usage: Vec<UrlUsageLog>,
    pub recorded_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OfflineQueue {
    pub screenshots: Vec<OfflineScreenshot>,
    pub activities: Vec<ActivityRecord>,
    pub usage_batches: Vec<OfflineUsage>,
}

pub struct PersistenceManager {
    base_path: PathBuf,
    pub db: std::sync::Arc<crate::db::DatabaseManager>,
}

impl PersistenceManager {
    pub fn new(app_handle: &tauri::AppHandle) -> Self {
        let path = app_handle.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("data"));
        if !path.exists() {
            let _ = fs::create_dir_all(&path);
        }
        let db = std::sync::Arc::new(crate::db::DatabaseManager::new(app_handle));
        Self { base_path: path, db }
    }

    fn get_state_path(&self) -> PathBuf {
        self.base_path.join("local_cache.json")
    }

    #[allow(dead_code)]
    fn get_queue_path(&self) -> PathBuf {
        self.base_path.join("offline_queue.json")
    }

    pub fn save_state(&self, state: &LocalState) {
        if let Ok(json) = serde_json::to_string(state) {
            if let Ok(conn) = self.db.pool.get() {
                let _ = conn.execute(
                    "INSERT INTO local_state (id, state_json) VALUES (1, ?1)
                     ON CONFLICT(id) DO UPDATE SET state_json = excluded.state_json",
                    [&json],
                );
            }
        }
    }

    pub fn load_state(&self) -> Option<LocalState> {
        // Try reading from SQLite first
        if let Ok(conn) = self.db.pool.get() {
            if let Ok(json) = conn.query_row(
                "SELECT state_json FROM local_state WHERE id = 1",
                [],
                |row| row.get::<_, String>(0)
            ) {
                if let Ok(state) = serde_json::from_str::<LocalState>(&json) {
                    return Some(state);
                }
            }
        }

        // Fallback: migrate from local_cache.json if SQLite is empty
        let path = self.get_state_path();
        if path.exists() {
            if let Ok(json) = fs::read_to_string(&path) {
                if let Ok(mut state) = serde_json::from_str::<LocalState>(&json) {
                    if state.version < 2 {
                        state.version = 2;
                    }
                    self.save_state(&state); // Migrate to SQLite
                    let _ = fs::remove_file(&path); // Remove old JSON cache
                    return Some(state);
                }
            }
        }
        None
    }

    #[allow(dead_code)]
    pub fn save_queue(&self, _queue: &OfflineQueue) {
        // Deprecated: Queue is now managed in SQLite via add_activity, add_screenshot, etc.
    }

    #[allow(dead_code)]
    pub fn load_queue(&self) -> OfflineQueue {
        // Deprecated: Sync scheduler should pull directly from `self.db.pool.get()` using repositories
        OfflineQueue {
            screenshots: Vec::new(),
            activities: Vec::new(),
            usage_batches: Vec::new(),
        }
    }

    pub fn add_screenshot(&self, shot: OfflineScreenshot) {
        if let Ok(conn) = self.db.pool.get() {
            let _ = crate::db::repositories::screenshot::insert_screenshot(&conn, shot, None);
        }
    }

    pub fn add_activity(&self, act: ActivityRecord) {
        if let Ok(conn) = self.db.pool.get() {
            let _ = crate::db::repositories::activity::insert_activity(&conn, &act, 0, 0); // Keys/clicks could be updated if passed
        }
    }

    pub fn add_usage(&self, usage: OfflineUsage) {
        if let Ok(conn) = self.db.pool.get() {
            for app in &usage.app_usage {
                let _ = crate::db::repositories::usage::insert_app_usage(&conn, app, &usage.recorded_at);
            }
            for url in &usage.url_usage {
                let _ = crate::db::repositories::usage::insert_url_usage(&conn, url, &usage.recorded_at);
            }
        }
    }

    pub fn clear_queue(&self) {
        // Deprecated in SQLite
    }

    pub fn clear_state(&self) {
        let _ = fs::remove_file(self.get_state_path());
    }

    pub fn clear_user_session_cache(&self) {
        if let Ok(mut conn) = self.db.pool.get() {
            if let Ok(tx) = conn.transaction() {
                let _ = tx.execute("DELETE FROM cached_organizations", []);
                let _ = tx.execute("DELETE FROM cached_projects", []);
                let _ = tx.commit();
            }
        }
    }

    pub fn save_organizations(&self, orgs: &[Organization]) {
        if let Ok(mut conn) = self.db.pool.get() {
            if let Ok(tx) = conn.transaction() {
                let _ = tx.execute("DELETE FROM cached_organizations", []);
                for org in orgs {
                    let _ = tx.execute(
                        "INSERT INTO cached_organizations (id, name, member_id) VALUES (?1, ?2, ?3)",
                        rusqlite::params![org.id, org.name, org.member_id],
                    );
                }
                let _ = tx.commit();
            }
        }
    }

    pub fn load_organizations(&self) -> Vec<Organization> {
        let mut orgs = Vec::new();
        if let Ok(conn) = self.db.pool.get() {
            if let Ok(mut stmt) = conn.prepare("SELECT id, name, member_id FROM cached_organizations") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok(Organization {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        member_id: row.get(2)?,
                    })
                }) {
                    for org in rows.flatten() {
                        orgs.push(org);
                    }
                }
            }
        }
        
        if orgs.is_empty() {
            let path = self.base_path.join("organizations_cache.json");
            if path.exists() {
                if let Ok(json) = fs::read_to_string(&path) {
                    if let Ok(parsed) = serde_json::from_str::<Vec<Organization>>(&json) {
                        self.save_organizations(&parsed);
                        let _ = fs::remove_file(&path);
                        return parsed;
                    }
                }
            }
        }
        orgs
    }

    pub fn save_projects(&self, org_id: i64, projects: &[Project]) {
        if let Ok(mut conn) = self.db.pool.get() {
            if let Ok(tx) = conn.transaction() {
                let _ = tx.execute("DELETE FROM cached_projects WHERE organization_id = ?1", [org_id]);
                for p in projects {
                    let _ = tx.execute(
                        "INSERT INTO cached_projects (id, organization_id, name) VALUES (?1, ?2, ?3)",
                        rusqlite::params![p.id, p.organization_id, p.name],
                    );
                }
                let _ = tx.commit();
            }
        }
    }

    pub fn load_projects(&self, org_id: i64) -> Vec<Project> {
        let mut projects = Vec::new();
        if let Ok(conn) = self.db.pool.get() {
            if let Ok(mut stmt) = conn.prepare("SELECT id, organization_id, name FROM cached_projects WHERE organization_id = ?1") {
                if let Ok(rows) = stmt.query_map([org_id], |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        organization_id: row.get(1)?,
                        name: row.get(2)?,
                    })
                }) {
                    for p in rows.flatten() {
                        projects.push(p);
                    }
                }
            }
        }

        if projects.is_empty() {
            let path = self.base_path.join(format!("projects_{}_cache.json", org_id));
            if path.exists() {
                if let Ok(json) = fs::read_to_string(&path) {
                    if let Ok(parsed) = serde_json::from_str::<Vec<Project>>(&json) {
                        self.save_projects(org_id, &parsed);
                        let _ = fs::remove_file(&path);
                        return parsed;
                    }
                }
            }
        }
        projects
    }
}


pub struct VaultManager;

impl VaultManager {
    pub fn save_token(key: &str, token: &str) -> Result<(), String> {
        let entry = keyring::Entry::new("absensi-tracker", key).map_err(|e| e.to_string())?;
        entry.set_password(token).map_err(|e| e.to_string())
    }

    pub fn get_token(key: &str) -> Result<String, String> {
        let entry = keyring::Entry::new("absensi-tracker", key).map_err(|e| e.to_string())?;
        entry.get_password().map_err(|e| e.to_string())
    }

    pub fn delete_token(key: &str) -> Result<(), String> {
        let entry = keyring::Entry::new("absensi-tracker", key).map_err(|e| e.to_string())?;
        let _ = entry.delete_credential(); // Ignore error if it doesn't exist
        Ok(())
    }
}

/// Deserializer yang handle dua format `extension_pairing_token` dari JSON:
/// - Format lama (v2): `"extension_pairing_token": "uuid-string"`
/// - Format baru (v3): `"extension_pairing_token": ["uuid-a", "uuid-b"]`
/// - Null / field tidak ada: → Vec kosong
pub fn deserialize_token_list<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, SeqAccess, Visitor};
    use std::fmt;

    struct TokenListVisitor;

    impl<'de> Visitor<'de> for TokenListVisitor {
        type Value = Vec<String>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a string, array of strings, or null")
        }

        // Format lama: single string
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            if v.is_empty() { Ok(vec![]) } else { Ok(vec![v.to_string()]) }
        }

        // Format baru: array of strings
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut tokens = Vec::new();
            while let Some(t) = seq.next_element::<String>()? {
                tokens.push(t);
            }
            Ok(tokens)
        }

        // null via deserialize_any (serde_json)
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> { Ok(vec![]) }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> { Ok(vec![]) }
    }

    deserializer.deserialize_any(TokenListVisitor)
}

#[cfg(test)]
mod token_migration_tests {
    use super::deserialize_token_list;

    #[derive(serde::Deserialize, serde::Serialize, Debug, PartialEq)]
    struct TokenOnly {
        #[serde(
            rename = "extension_pairing_token",
            deserialize_with = "deserialize_token_list",
            default
        )]
        extension_pairing_tokens: Vec<String>,
    }

    #[test]
    fn test_old_format_single_string_preserved() {
        let json = r#"{"extension_pairing_token": "e522ff33-1fae-4b09-b318-3f2714d215d0"}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, vec!["e522ff33-1fae-4b09-b318-3f2714d215d0"]);
    }

    #[test]
    fn test_new_format_multiple_tokens() {
        let json = r#"{"extension_pairing_token": ["token-chrome", "token-edge"]}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, vec!["token-chrome", "token-edge"]);
    }

    #[test]
    fn test_null_value_gives_empty_vec() {
        let json = r#"{"extension_pairing_token": null}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, Vec::<String>::new());
    }

    #[test]
    fn test_missing_field_gives_empty_vec() {
        let json = r#"{}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, Vec::<String>::new());
    }

    #[test]
    fn test_empty_string_gives_empty_vec() {
        let json = r#"{"extension_pairing_token": ""}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, Vec::<String>::new());
    }

    #[test]
    fn test_roundtrip_serialize_as_array_not_string() {
        let tokens = TokenOnly { extension_pairing_tokens: vec!["token-a".into(), "token-b".into()] };
        let json = serde_json::to_string(&tokens).unwrap();
        assert!(json.contains(r#"["token-a","token-b"]"#), "Got: {}", json);
    }

    #[test]
    fn test_single_token_array_roundtrip() {
        let json = r#"{"extension_pairing_token": ["only-one-token"]}"#;
        let result: TokenOnly = serde_json::from_str(json).unwrap();
        assert_eq!(result.extension_pairing_tokens, vec!["only-one-token"]);
        let re_serialized = serde_json::to_string(&result).unwrap();
        assert!(re_serialized.contains(r#"["only-one-token"]"#));
    }
}

