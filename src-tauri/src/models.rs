#![allow(dead_code)]
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Organization {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub member_id: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OrganizationMember {
    pub id: i64,
    pub organization_id: i64,
    pub user_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub organization_id: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskModel {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub project_id: i64,
    pub status_id: i64,
    #[serde(default)]
    pub user_id: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ActivityRecord {
    pub id: Option<i64>,
    pub organization_member_id: i64,
    pub project_id: Option<i64>,
    pub activity_date: String, // YYYY-MM-DD
    pub time_slot: String,     // ISO 8601
    pub starts_at: String,     // Same as time_slot
    pub keyboard_seconds: i32,
    pub mouse_seconds: i32,
    pub active_seconds: i32,
    pub tracked_seconds: i32,
    pub duration_seconds: i32,
    pub client_type: String, // "desktop"
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppUsageLog {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub organization_member_id: i64,
    #[serde(rename = "process_name")]
    pub app_name: String,
    pub time_spent_seconds: i32,
    #[serde(rename = "sessions_count")]
    pub sessions_added: i32,
    pub usage_date: String,
    pub project_id: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UrlUsageLog {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub organization_member_id: i64,
    #[serde(rename = "full_url")]
    pub url: String,
    #[serde(rename = "window_title")]
    pub title: String,
    #[serde(rename = "base_domain")]
    pub domain: String,
    pub time_spent_seconds: i32,
    pub usage_date: String,
    pub project_id: Option<i64>,
}

/// Matches the `screenshot_settings` table in Supabase.
/// Note: the blur column is `blur_screenshots` (same as C# tracker).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ScreenshotSetting {
    pub id: i64,
    pub organization_id: i64,
    pub organization_member_id: Option<i64>,
    /// Number of seconds between screenshots (e.g. 600 = 10 min = 1x per block)
    pub frequency_seconds: i32,
    pub is_enabled: bool,
    /// DB column: `blur_screenshots`
    pub blur_screenshots: bool,
}

impl Default for ScreenshotSetting {
    fn default() -> Self {
        ScreenshotSetting {
            id: 0,
            organization_id: 0,
            organization_member_id: None,
            frequency_seconds: 600,
            is_enabled: true,
            blur_screenshots: false,
        }
    }
}

/// Matches the `screenshots` table in Supabase — identical to C# `ScreenshotRecord`.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ScreenshotRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub organization_member_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<i64>,
    /// YYYY-MM-DD
    pub screenshot_date: String,
    /// ISO 8601 of the 10-minute slot start
    pub time_slot: String,
    /// ISO 8601 of the exact capture time
    pub recorded_at: String,
    /// Public URL to the full-size image in storage
    pub full_url: String,
    /// Public URL to the thumbnail (same as full_url for now)
    pub thumb_url: String,
    /// Monitor number (1-based)
    pub screen_number: i32,
}
