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
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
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
}

impl PersistenceManager {
    pub fn new(app_handle: &tauri::AppHandle) -> Self {
        let path = app_handle.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("data"));
        if !path.exists() {
            let _ = fs::create_dir_all(&path);
        }
        Self { base_path: path }
    }

    fn get_state_path(&self) -> PathBuf {
        self.base_path.join("local_cache.json")
    }

    fn get_queue_path(&self) -> PathBuf {
        self.base_path.join("offline_queue.json")
    }

    pub fn save_state(&self, state: &LocalState) {
        if let Ok(json) = serde_json::to_string(state) {
            let _ = fs::write(self.get_state_path(), json);
        }
    }

    pub fn load_state(&self) -> Option<LocalState> {
        let path = self.get_state_path();
        if path.exists() {
            if let Ok(json) = fs::read_to_string(&path) {
                if let Ok(mut state) = serde_json::from_str::<LocalState>(&json) {
                    if state.version < 2 {
                        state.version = 2;
                        self.save_state(&state);
                    }
                    return Some(state);
                }
            }
        }
        None
    }

    pub fn save_queue(&self, queue: &OfflineQueue) {
        if let Ok(json) = serde_json::to_string(queue) {
            let _ = fs::write(self.get_queue_path(), json);
        }
    }

    pub fn load_queue(&self) -> OfflineQueue {
        let path = self.get_queue_path();
        if path.exists() {
            if let Ok(json) = fs::read_to_string(path) {
                if let Ok(queue) = serde_json::from_str(&json) {
                    return queue;
                }
            }
        }
        OfflineQueue {
            screenshots: Vec::new(),
            activities: Vec::new(),
            usage_batches: Vec::new(),
        }
    }

    #[allow(dead_code)]
    pub fn add_screenshot(&self, shot: OfflineScreenshot) {
        let mut queue = self.load_queue();
        queue.screenshots.push(shot);
        self.save_queue(&queue);
    }

    pub fn add_activity(&self, act: ActivityRecord) {
        let mut queue = self.load_queue();
        queue.activities.push(act);
        self.save_queue(&queue);
    }

    pub fn add_usage(&self, usage: OfflineUsage) {
        let mut queue = self.load_queue();
        queue.usage_batches.push(usage);
        self.save_queue(&queue);
    }

    pub fn clear_queue(&self) {
        let _ = fs::remove_file(self.get_queue_path());
    }

    pub fn clear_state(&self) {
        let _ = fs::remove_file(self.get_state_path());
    }

    pub fn save_organizations(&self, orgs: &[Organization]) {
        let path = self.base_path.join("organizations_cache.json");
        if let Ok(json) = serde_json::to_string(orgs) {
            let _ = fs::write(path, json);
        }
    }

    pub fn load_organizations(&self) -> Vec<Organization> {
        let path = self.base_path.join("organizations_cache.json");
        if path.exists() {
            if let Ok(json) = fs::read_to_string(path) {
                if let Ok(orgs) = serde_json::from_str(&json) {
                    return orgs;
                }
            }
        }
        Vec::new()
    }

    pub fn save_projects(&self, org_id: i64, projects: &[Project]) {
        let path = self.base_path.join(format!("projects_{}_cache.json", org_id));
        if let Ok(json) = serde_json::to_string(projects) {
            let _ = fs::write(path, json);
        }
    }

    pub fn load_projects(&self, org_id: i64) -> Vec<Project> {
        let path = self.base_path.join(format!("projects_{}_cache.json", org_id));
        if path.exists() {
            if let Ok(json) = fs::read_to_string(path) {
                if let Ok(projects) = serde_json::from_str(&json) {
                    return projects;
                }
            }
        }
        Vec::new()
    }
}
