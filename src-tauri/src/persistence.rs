use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::Manager;
use crate::models::{ActivityRecord, AppUsageLog, UrlUsageLog, ScreenshotRecord};

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct LocalState {
    pub last_update_date: String, // YYYY-MM-DD
    pub last_user_id: Option<String>,
    pub auth_token: Option<String>,
    pub user_email: Option<String>,
    pub user_nickname: Option<String>,
    #[serde(default)]
    pub org_seconds: std::collections::HashMap<i64, i32>,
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
            if let Ok(json) = fs::read_to_string(path) {
                return serde_json::from_str(&json).ok();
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
}
