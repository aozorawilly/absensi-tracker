use chrono::Timelike;
use reqwest::{header, Client};

use crate::models::*;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use crate::logging::log_event;

pub struct SupabaseClient {
    pub url: String,
    _anon_key: String,
    pub client: Client,
    pub network_available: std::sync::atomic::AtomicBool,
}

impl SupabaseClient {
    pub fn new(url: String, anon_key: String) -> Self {
        let mut headers = header::HeaderMap::new();
        headers.insert("apikey", header::HeaderValue::from_str(&anon_key).unwrap());
        headers.insert(
            "Authorization",
            header::HeaderValue::from_str(&format!("Bearer {}", anon_key)).unwrap(),
        );

        let client = Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();

        Self {
            url,
            _anon_key: anon_key,
            client,
            network_available: std::sync::atomic::AtomicBool::new(true),
        }
    }

    pub fn start_heartbeat(self: Arc<Self>) {
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            loop {
                interval.tick().await;
                let available = matches!(
                    tokio::time::timeout(
                        Duration::from_millis(1500),
                        tokio::net::TcpStream::connect("8.8.8.8:53")
                    ).await,
                    Ok(Ok(_))
                );
                let old_available = self.network_available.swap(available, std::sync::atomic::Ordering::SeqCst);
                if old_available != available {
                    if available {
                        log_event("Connectivity transition: ONLINE detected.");
                    } else {
                        log_event("Connectivity transition: OFFLINE detected.");
                    }
                }
            }
        });
    }

    pub fn is_network_available(&self) -> bool {
        self.network_available.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> Result<serde_json::Value, String> {
        let url = format!("{}/auth/v1/token?grant_type=password", self.url);
        let body = serde_json::json!({
            "email": email,
            "password": password,
        });

        let response = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let json = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| e.to_string())?;
            Ok(json)
        } else {
            Err(format!("Login failed: {}", response.status()))
        }
    }

    pub async fn refresh_session(&self, refresh_token: &str) -> Result<serde_json::Value, String> {
        let url = format!("{}/auth/v1/token?grant_type=refresh_token", self.url);
        let body = serde_json::json!({
            "refresh_token": refresh_token,
        });

        let response = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let json = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| e.to_string())?;
            Ok(json)
        } else {
            Err(format!("Token refresh failed: {}", response.status()))
        }
    }

    pub async fn get_organizations(&self, token: &str, user_id: &str) -> Result<Vec<Organization>, String> {
        let url = format!(
            "{}/rest/v1/organization_members?user_id=eq.{}&select=id,organization_id,organizations(*)",
            self.url,
            user_id
        );
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let members = response
            .json::<Vec<serde_json::Value>>()
            .await
            .map_err(|e| e.to_string())?;
            
        let mut org_map = std::collections::HashMap::new();
        for m in members {
            let mut org_value = m["organizations"].clone();
            if let Some(org_obj) = org_value.as_object_mut() {
                if let Some(member_id) = m["id"].as_i64() {
                    org_obj.insert("member_id".to_string(), serde_json::json!(member_id));
                }
            }
            if let Ok(org) = serde_json::from_value::<Organization>(org_value) {
                org_map.insert(org.id, org);
            }
        }
        
        let mut orgs: Vec<Organization> = org_map.into_values().collect();
        orgs.sort_by_key(|o| o.id);
        Ok(orgs)
    }

    pub async fn get_member_id(&self, token: &str, user_id: &str, org_id: i64) -> Result<i64, String> {
        let url = format!(
            "{}/rest/v1/organization_members?user_id=eq.{}&organization_id=eq.{}&select=id",
            self.url, user_id, org_id
        );
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let json = response.json::<Vec<serde_json::Value>>().await.map_err(|e| e.to_string())?;
        if let Some(member) = json.first() {
            if let Some(id) = member["id"].as_i64() {
                return Ok(id);
            }
        }
        Err("Member ID not found for this organization".to_string())
    }

    #[allow(dead_code)]
    pub async fn get_projects(&self, token: &str, org_id: i64) -> Result<Vec<Project>, String> {
        self.get_projects_for_member(token, 0, org_id).await
    }

    pub async fn get_projects_for_member(&self, token: &str, member_id: i64, org_id: i64) -> Result<Vec<Project>, String> {
        let direct_projects = self.get_projects_by_org(token, org_id).await.unwrap_or_default();
        if !direct_projects.is_empty() {
            return Ok(direct_projects);
        }

        if member_id != 0 {
            let rpc_url = format!("{}/rest/v1/rpc/get_my_assigned_projects", self.url);
            let body = serde_json::json!({
                "user_id_param": member_id,
                "org_id_param": org_id,
            });
            if let Ok(response) = self
                .client
                .post(rpc_url)
                .header("Authorization", format!("Bearer {}", token))
                .json(&body)
                .send()
                .await
            {
                if response.status().is_success() {
                    if let Ok(projects) = response.json::<Vec<Project>>().await {
                        return Ok(projects);
                    }
                }
            }
        }

        Ok(direct_projects)
    }

    async fn get_projects_by_org(&self, token: &str, org_id: i64) -> Result<Vec<Project>, String> {
        let url = format!(
            "{}/rest/v1/projects?organization_id=eq.{}&status=eq.Active&select=*",
            self.url, org_id
        );
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let json = response
            .json::<Vec<Project>>()
            .await
            .map_err(|e| e.to_string())?;
        Ok(json)
    }

    pub async fn get_tasks(&self, token: &str, project_id: i64, user_id: &str) -> Result<Vec<TaskModel>, String> {
        let _ = user_id;
        let url = format!(
            "{}/rest/v1/tasks?project_id=eq.{}&select=*",
            self.url, project_id
        );
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let json = response
            .json::<Vec<TaskModel>>()
            .await
            .map_err(|e| e.to_string())?;
        Ok(json)
    }

    pub async fn get_assigned_tasks(&self, token: &str, member_id: i64, org_id: i64) -> Result<Vec<TaskModel>, String> {
        let rpc_url = format!("{}/rest/v1/rpc/get_my_assigned_tasks", self.url);
        let body = serde_json::json!({
            "user_id_param": member_id,
            "org_id_param": org_id,
        });
        let response = self
            .client
            .post(rpc_url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            response
                .json::<Vec<TaskModel>>()
                .await
                .map_err(|e| e.to_string())
        } else {
            Err(format!("Failed to fetch assigned tasks: {}", response.status()))
        }
    }

    pub async fn create_task(&self, token: &str, name: &str, project_id: i64, user_id: &str, member_id: i64) -> Result<TaskModel, String> {
        let url = format!("{}/rest/v1/tasks", self.url);
        let body = serde_json::json!({
            "name": name,
            "project_id": project_id,
            "user_id": user_id,
            "status_id": 1,
        });

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Prefer", "return=representation")
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let tasks = response.json::<Vec<TaskModel>>().await.map_err(|e| e.to_string())?;
            let task = tasks.into_iter().next().ok_or_else(|| "Empty response".to_string())?;
            
            // Auto-assign the creator (Desktop default behavior)
            let assignee_url = format!("{}/rest/v1/task_assignees", self.url);
            let assignee_body = serde_json::json!({
                "task_id": task.id,
                "organization_member_id": member_id,
                "is_primary": true
            });
            let _ = self.client.post(assignee_url)
                .header("Authorization", format!("Bearer {}", token))
                .json(&assignee_body)
                .send()
                .await;
                
            Ok(task)
        } else {
            let err_text = response.text().await.unwrap_or_default();
            Err(format!("Create task failed: {}", err_text))
        }
    }

    pub async fn update_task(&self, token: &str, task_id: i64, name: &str) -> Result<(), String> {
        let url = format!("{}/rest/v1/tasks?id=eq.{}", self.url, task_id);
        let body = serde_json::json!({
            "name": name,
        });

        let response = self
            .client
            .patch(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            let err_text = response.text().await.unwrap_or_default();
            Err(format!("Update task failed: {}", err_text))
        }
    }

    pub async fn delete_task(&self, token: &str, task_id: i64) -> Result<(), String> {
        let url = format!("{}/rest/v1/tasks?id=eq.{}", self.url, task_id);

        let response = self
            .client
            .delete(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("Delete task failed: {}", response.status()))
        }
    }


    /// Uploads screenshot to storage and returns the PUBLIC URL.
    pub async fn upload_screenshot(
        &self,
        token: &str,
        member_id: i64,
        data: Vec<u8>,
    ) -> Result<String, String> {
        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let file_path = format!("{}/{}.jpg", member_id, timestamp);
        let url = format!("{}/storage/v1/object/screenshots/{}", self.url, file_path);

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Content-Type", "image/jpeg")
            .body(data)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            // Construct the public URL as expected by the web application
            let public_url = format!("{}/storage/v1/object/public/screenshots/{}", self.url, file_path);
            Ok(public_url)
        } else {
            Err(format!("Upload failed: {}", response.status()))
        }
    }

    /// Registers the screenshot in the `screenshots` table exactly like the C# tracker.
    pub async fn register_screenshot(
        &self,
        token: &str,
        record: ScreenshotRecord,
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/screenshots", self.url);

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&record)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            let err_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            Err(format!("DB registration failed: {}", err_text))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_activity_rpc(
        &self,
        token: &str,
        member_id: i64,
        project_id: Option<i64>,
        time_slot: &str,
        duration: i32,
        kb_sec: i32,
        mouse_sec: i32,
        keys: i32,
        clicks: i32,
    ) -> Result<Option<i64>, String> {
        let url = format!("{}/rest/v1/rpc/upsert_activity", self.url);
        let dt_utc = chrono::DateTime::parse_from_rfc3339(time_slot)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(|_| chrono::Utc::now());
            
        let dt_local = dt_utc.with_timezone(&chrono::Local);
        let date_str = dt_local.format("%Y-%m-%d").to_string();
        let utc_slot = chrono::DateTime::parse_from_rfc3339(time_slot).map_err(|e| e.to_string())?.with_timezone(&chrono::Utc);
        let hourly_slot = get_hourly_slot_string_utc(utc_slot);

        let body = serde_json::json!({
            "p_member_id": member_id,
            "p_project_id": project_id,
            "p_time_slot": time_slot,
            "p_duration_seconds": duration,
            "p_keyboard_seconds": kb_sec,
            "p_mouse_seconds": mouse_sec,
            "p_keys_count": keys,
            "p_clicks_count": clicks,
            "p_hourly_slot": hourly_slot,
            "p_date": date_str,
            "p_client_type": "desktop"
        });

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let json = response.json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
            // RPC sometimes returns the object directly or in a list depending on definition
            if let Some(id) = json.as_i64() {
                return Ok(Some(id));
            }
            if let Some(list) = json.as_array() {
                if let Some(first) = list.first() {
                    return Ok(first["id"].as_i64());
                }
            }
            if let Some(id) = json["id"].as_i64() {
                return Ok(Some(id));
            }
            Ok(None)
        } else {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            Err(format!("RPC Activity upsert failed: {} - {}", status, text))
        }
    }

    pub async fn rollback_idle_time(
        &self,
        token: &str,
        member_id: i64,
        start_utc: chrono::DateTime<chrono::Utc>,
        end_utc: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/rpc/rollback_idle_data", self.url);
        let body = serde_json::json!({
            "p_member_id": member_id,
            "p_start_time": start_utc.to_rfc3339(),
            "p_end_time": end_utc.to_rfc3339(),
        });

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("Idle rollback failed: {}", response.status()))
        }
    }

    /// Upsert a timer session into `time_entries`.
    /// Called when the timer starts (stops_at = None) and when it stops (stops_at = Some(...)).
    /// Uses a client-generated UUID so we can upsert idempotently without duplicates.
    pub async fn upsert_time_entry(
        &self,
        token: &str,
        member_id: i64,
        project_id: Option<i64>,
        session_uuid: &str,
        starts_at: chrono::DateTime<chrono::Utc>,
        stops_at: Option<chrono::DateTime<chrono::Utc>>,
        focus_seconds: i32,
        idle_seconds: i32,
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/time_entries", self.url);

        // entry_date in local timezone so it matches the user's working day
        let local = starts_at.with_timezone(&chrono::Local);
        let entry_date = local.format("%Y-%m-%d").to_string();

        let duration_seconds = stops_at
            .map(|s| (s - starts_at).num_seconds() as i32)
            .unwrap_or(0);

        let mut body = serde_json::json!({
            "client_uuid":             session_uuid,
            "organization_member_id":  member_id,
            "entry_date":              entry_date,
            "starts_at":               starts_at.to_rfc3339(),
            "focus_seconds":           focus_seconds,
            "idle_seconds":            idle_seconds,
            "duration_seconds":        duration_seconds,
            "source":                  "desktop_app",
        });

        if let Some(pid) = project_id {
            body["project_id"] = serde_json::json!(pid);
        }
        if let Some(stop) = stops_at {
            body["stops_at"] = serde_json::json!(stop.to_rfc3339());
        }

        // Prefer-resolution=merge-duplicates for idempotent upsert on client_uuid unique key
        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            log_event(&format!(
                "[TimeEntry] Upserted session {} starts={} stops={:?} focus={}s",
                session_uuid, starts_at, stops_at, focus_seconds
            ));
            Ok(())
        } else {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            Err(format!("upsert_time_entry failed: {} - {}", status, text))
        }
    }

    /// Insert a saved idle period into `idle_time_records`.
    /// Called when the user chooses "keep idle time" in the idle dialog.
    pub async fn insert_idle_record(
        &self,
        token: &str,
        member_id: i64,
        project_id: Option<i64>,
        starts_at: chrono::DateTime<chrono::Utc>,
        ends_at: chrono::DateTime<chrono::Utc>,
        idle_type: &str,   // "user_kept" | "auto"
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/idle_time_records", self.url);
        let duration_seconds = (ends_at - starts_at).num_seconds() as i32;

        let mut body = serde_json::json!({
            "organization_member_id": member_id,
            "starts_at":              starts_at.to_rfc3339(),
            "ends_at":                ends_at.to_rfc3339(),
            "duration_seconds":       duration_seconds,
            "idle_type":              idle_type,
            "is_billable":            false,
        });

        if let Some(pid) = project_id {
            body["project_id"] = serde_json::json!(pid);
        }

        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Prefer", "return=minimal")
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            log_event(&format!(
                "[IdleRecord] Inserted idle {} → {} ({}s, type={})",
                starts_at, ends_at, duration_seconds, idle_type
            ));
            Ok(())
        } else {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            Err(format!("insert_idle_record failed: {} - {}", status, text))
        }
    }


    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_app_usage_rpc(
        &self,
        token: &str,
        member_id: i64,
        project_id: Option<i64>,
        process_name: &str,
        seconds: i32,
        sessions: i32,
        recorded_at: &str,
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/rpc/upsert_app_usage", self.url);
        let dt = chrono::DateTime::parse_from_rfc3339(recorded_at).map_err(|e| e.to_string())?;
        let body = serde_json::json!({
            "p_member_id": member_id,
            "p_project_id": project_id,
            "p_process_name": process_name,
            "p_time_added": seconds,
            "p_sessions_added": sessions,
            "p_date": dt.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string(),
            "p_recorded_at": recorded_at,
            "p_hourly_slot": get_hourly_slot_string_utc(dt.with_timezone(&chrono::Utc))
        });

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("RPC App usage sync failed: {}", response.status()))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_url_usage_rpc(
        &self,
        token: &str,
        member_id: i64,
        project_id: Option<i64>,
        domain: &str,
        title: &str,
        url_full: &str,
        seconds: i32,
        recorded_at: &str,
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/rpc/upsert_url_usage", self.url);
        let dt = chrono::DateTime::parse_from_rfc3339(recorded_at).map_err(|e| e.to_string())?;
        let body = serde_json::json!({
            "p_member_id": member_id,
            "p_project_id": project_id,
            "p_base_domain": domain,
            "p_window_title": title,
            "p_full_url": url_full,
            "p_time_added": seconds,
            "p_date": dt.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string(),
            "p_recorded_at": recorded_at,
            "p_hourly_slot": get_hourly_slot_string_utc(dt.with_timezone(&chrono::Utc))
        });

        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("RPC URL usage sync failed: {}", response.status()))
        }
    }

    pub async fn get_screenshot_settings(
        &self,
        token: &str,
        member_id: i64,
        org_id: i64,
    ) -> Result<ScreenshotSetting, String> {
        // 1. Try member-specific override
        let url_member = format!(
            "{}/rest/v1/screenshot_settings?organization_id=eq.{}&organization_member_id=eq.{}&select=*",
            self.url, org_id, member_id
        );
        let resp_member = self
            .client
            .get(url_member)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let mut settings_member = resp_member
            .json::<Vec<ScreenshotSetting>>()
            .await
            .map_err(|e| e.to_string())?;
        
        if let Some(s) = settings_member.pop() {
            return Ok(s);
        }

        // 2. Fallback to global setting (org match, member_id IS NULL)
        let url_global = format!(
            "{}/rest/v1/screenshot_settings?organization_id=eq.{}&organization_member_id=is.null&select=*",
            self.url, org_id
        );
        let resp_global = self
            .client
            .get(url_global)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let mut settings_global = resp_global
            .json::<Vec<ScreenshotSetting>>()
            .await
            .map_err(|e| e.to_string())?;

        if let Some(s) = settings_global.pop() {
            Ok(s)
        } else {
            Ok(ScreenshotSetting::default())
        }
    }

    /// Fetch idle timeout threshold (in seconds) for a member/org.
    ///
    /// Priority: member override (organization_member_settings JSONB) >
    ///           global org setting (organization_settings key-value) >
    ///           default 300 seconds.
    ///
    /// Expects the value stored as "N mins" (e.g. "10 mins"). Parsing
    /// failures or missing rows all fall back to 300 — never panics.
    pub async fn get_idle_timeout_setting(
        &self,
        token: &str,
        member_id: i64,
        org_id: i64,
    ) -> Result<i32, String> {
        const DEFAULT_SECS: i32 = 300;

        /// Parse "N mins" -> N * 60.  Returns None on any failure.
        fn parse_mins_to_secs(raw: &str) -> Option<i32> {
            let trimmed = raw.trim();
            let num_str = trimmed.split_whitespace().next()?;
            let mins: i32 = num_str.parse().ok()?;
            if mins <= 0 { return None; }
            Some(mins * 60)
        }

        // 1. Member-level JSONB override
        let url_member = format!(
            "{}/rest/v1/organization_member_settings?organization_member_id=eq.{}&select=settings",
            self.url, member_id
        );
        if let Ok(resp) = self
            .client
            .get(&url_member)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
        {
            if let Ok(rows) = resp.json::<Vec<serde_json::Value>>().await {
                if let Some(row) = rows.first() {
                    if let Some(idle_raw) = row["settings"]["idle_timeout"].as_str() {
                        if let Some(secs) = parse_mins_to_secs(idle_raw) {
                            return Ok(secs);
                        }
                    }
                }
            }
        }

        // 2. Org-level key-value fallback
        let url_org = format!(
            "{}/rest/v1/organization_settings?organization_id=eq.{}&setting_key=eq.idle_timeout&select=setting_value",
            self.url, org_id
        );
        if let Ok(resp) = self
            .client
            .get(&url_org)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
        {
            if let Ok(rows) = resp.json::<Vec<serde_json::Value>>().await {
                if let Some(row) = rows.first() {
                    if let Some(val_raw) = row["setting_value"].as_str() {
                        if let Some(secs) = parse_mins_to_secs(val_raw) {
                            return Ok(secs);
                        }
                    }
                }
            }
        }

        // 3. Default
        Ok(DEFAULT_SECS)
    }

    pub async fn get_tracking_settings(
        &self,
        token: &str,
        member_id: i64,
        org_id: i64,
    ) -> Result<(bool, bool), String> {
        let mut record_activity = true;
        let mut track_apps_urls = true;
        let mut record_activity_found = false;
        let mut track_apps_urls_found = false;

        // 1. Member-level JSONB override
        let url_member = format!(
            "{}/rest/v1/organization_member_settings?organization_member_id=eq.{}&select=settings",
            self.url, member_id
        );
        if let Ok(resp) = self
            .client
            .get(&url_member)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
        {
            if let Ok(rows) = resp.json::<Vec<serde_json::Value>>().await {
                if let Some(row) = rows.first() {
                    if let Some(settings) = row.get("settings") {
                        if let Some(val) = settings.get("record_activity") {
                            if let Some(b) = val.as_bool() {
                                record_activity = b;
                                record_activity_found = true;
                            }
                        }
                        if let Some(val) = settings.get("track_apps_urls") {
                            if let Some(b) = val.as_bool() {
                                track_apps_urls = b;
                                track_apps_urls_found = true;
                            }
                        }
                    }
                }
            }
        }

        // 2. Org-level key-value fallback
        if !record_activity_found || !track_apps_urls_found {
            let url_org = format!(
                "{}/rest/v1/organization_settings?organization_id=eq.{}&setting_key=in.(record_activity,track_apps_urls)&select=setting_key,setting_value",
                self.url, org_id
            );
            if let Ok(resp) = self
                .client
                .get(&url_org)
                .header("Authorization", format!("Bearer {}", token))
                .send()
                .await
            {
                if let Ok(rows) = resp.json::<Vec<serde_json::Value>>().await {
                    for row in rows {
                        if let (Some(key), Some(val)) = (row.get("setting_key"), row.get("setting_value")) {
                            if key.as_str() == Some("record_activity") && !record_activity_found {
                                if let Some(b) = val.as_bool() {
                                    record_activity = b;
                                }
                            }
                            if key.as_str() == Some("track_apps_urls") && !track_apps_urls_found {
                                if let Some(b) = val.as_bool() {
                                    track_apps_urls = b;
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok((record_activity, track_apps_urls))
    }

    #[allow(dead_code)]
    pub async fn sync_app_usage(&self, token: &str, logs: Vec<AppUsageLog>) -> Result<(), String> {

        let url = format!("{}/rest/v1/app_usage_logs", self.url);
        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Prefer", "resolution=merge-duplicates")
            .json(&logs)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("App usage sync failed: {}", response.status()))
        }
    }

    #[allow(dead_code)]
    pub async fn sync_url_usage(&self, token: &str, logs: Vec<UrlUsageLog>) -> Result<(), String> {
        let url = format!("{}/rest/v1/url_usage_logs", self.url);
        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Bearer {}", token))
            .header("Prefer", "resolution=merge-duplicates")
            .json(&logs)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("URL usage sync failed: {}", response.status()))
        }
    }

    pub async fn get_org_stats(&self, token: &str, member_id: i64, org_id: i64) -> Result<i32, String> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let time_entries_total = self
            .get_time_entries_stats(token, member_id, &today, None)
            .await
            .unwrap_or(0);
        let activities_total = self
            .get_activities_stats(token, member_id, &today, None)
            .await
            .unwrap_or(0);

        let mut activity_total = 0;
        for project in self.get_projects_for_member(token, member_id, org_id).await.unwrap_or_default() {
            activity_total += self
                .get_activity_log_stats(token, member_id, &today, Some(project.id))
                .await
                .unwrap_or(0);
        }

        Ok(time_entries_total.max(activities_total).max(activity_total))
    }

    pub async fn get_project_stats(&self, token: &str, member_id: i64, project_id: i64) -> Result<i32, String> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let time_entries_total = match self.get_time_entries_stats(token, member_id, &today, Some(project_id)).await {
            Ok(v) => v,
            Err(e) => {
                crate::logging::log_event(&format!("get_time_entries_stats error for proj {}: {}", project_id, e));
                0
            }
        };
        let activities_total = match self.get_activities_stats(token, member_id, &today, Some(project_id)).await {
            Ok(v) => v,
            Err(e) => {
                crate::logging::log_event(&format!("get_activities_stats error for proj {}: {}", project_id, e));
                0
            }
        };
        let activity_total = match self.get_activity_log_stats(token, member_id, &today, Some(project_id)).await {
            Ok(v) => v,
            Err(e) => {
                crate::logging::log_event(&format!("get_activity_log_stats error for proj {}: {}", project_id, e));
                0
            }
        };

        let max_total = time_entries_total.max(activities_total).max(activity_total);
        crate::logging::log_event(&format!(
            "[Sync] Project {} stats: time_entries={}, activities={}, activity_logs={}, max={}",
            project_id, time_entries_total, activities_total, activity_total, max_total
        ));

        Ok(max_total)
    }

    async fn get_activities_stats(
        &self,
        token: &str,
        member_id: i64,
        today: &str,
        project_id: Option<i64>,
    ) -> Result<i32, String> {
        let mut url = format!(
            "{}/rest/v1/activities?organization_member_id=eq.{}&activity_date=eq.{}&select=overall_seconds,duration_seconds,tracked_seconds,active_seconds,keyboard_seconds,mouse_seconds,time_slot",
            self.url, member_id, today
        );
        if let Some(project_id) = project_id {
            url.push_str(&format!("&project_id=eq.{}", project_id));
        }
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let rows = response
                .json::<Vec<serde_json::Value>>()
                .await
                .map_err(|e| e.to_string())?;

            use std::collections::HashMap;
            let mut slot_map: HashMap<String, i32> = HashMap::new();

            for row in rows {
                let slot_raw = row["time_slot"].as_str().unwrap_or("unknown");
                // Normalize slot to UTC RFC3339 string to avoid format mismatches (millis, Z vs +00:00)
                let slot = if slot_raw != "unknown" {
                    chrono::DateTime::parse_from_rfc3339(slot_raw)
                        .map(|dt| dt.with_timezone(&chrono::Utc).to_rfc3339())
                        .unwrap_or_else(|_| slot_raw.to_string())
                } else {
                    slot_raw.to_string()
                };

                let overall = row["overall_seconds"].as_i64().unwrap_or(0) as i32;
                let duration = if overall > 0 {
                    overall
                } else {
                    sum_seconds(std::slice::from_ref(&row), &["duration_seconds", "tracked_seconds", "active_seconds"])
                };

                let entry = slot_map.entry(slot).or_insert(0);
                if duration > *entry {
                    *entry = duration;
                }
            }

            Ok(slot_map.values().sum())
        } else {
            Err(format!("Failed to fetch activities stats: {}", response.status()))
        }
    }

    async fn get_time_entries_stats(
        &self,
        token: &str,
        member_id: i64,
        today: &str,
        project_id: Option<i64>,
    ) -> Result<i32, String> {
        let mut url = format!(
            "{}/rest/v1/time_entries?organization_member_id=eq.{}&entry_date=eq.{}&select=duration_seconds",
            self.url, member_id, today
        );
        if let Some(project_id) = project_id {
            url.push_str(&format!("&project_id=eq.{}", project_id));
        }
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let logs = response
                .json::<Vec<serde_json::Value>>()
                .await
                .map_err(|e| e.to_string())?;

            Ok(sum_seconds(&logs, &["duration_seconds", "tracked_seconds", "active_seconds"]))
        } else {
            Err(format!("Failed to fetch time_entries stats: {}", response.status()))
        }
    }

    async fn get_activity_log_stats(
        &self,
        token: &str,
        member_id: i64,
        today: &str,
        project_id: Option<i64>,
    ) -> Result<i32, String> {
        let mut url = format!(
            "{}/rest/v1/activity_logs?organization_member_id=eq.{}&activity_date=eq.{}&select=duration_seconds,tracked_seconds,active_seconds",
            self.url, member_id, today
        );
        if let Some(project_id) = project_id {
            url.push_str(&format!("&project_id=eq.{}", project_id));
        }
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if response.status().is_success() {
            let logs = response
                .json::<Vec<serde_json::Value>>()
                .await
                .map_err(|e| e.to_string())?;

            Ok(sum_seconds(&logs, &["duration_seconds", "tracked_seconds", "active_seconds"]))
        } else {
            Err(format!("Failed to fetch activity_logs stats: {}", response.status()))
        }
    }
}

fn sum_seconds(rows: &[serde_json::Value], fields: &[&str]) -> i32 {
    rows.iter()
        .map(|row| {
            fields
                .iter()
                .find_map(|field| row[*field].as_i64())
                .unwrap_or(0) as i32
        })
        .sum()
}



pub struct AppState {
    pub supabase: Arc<SupabaseClient>,
    pub auth_token: Mutex<Option<String>>,
    pub user_id: Mutex<Option<String>>,
    pub member_id: std::sync::atomic::AtomicI64,
    pub organization_id: std::sync::atomic::AtomicI64,
    pub project_id: std::sync::atomic::AtomicI64,
    pub task_id: std::sync::atomic::AtomicI64,
    pub is_tracking: std::sync::atomic::AtomicBool,
    pub timer_seconds: std::sync::atomic::AtomicI32,
    pub _current_slot: Mutex<Option<String>>,
    pub persistence: Mutex<Option<crate::persistence::PersistenceManager>>,
    pub ext_state: Mutex<Option<Arc<crate::server::ExtensionState>>>,
    pub current_tracking_settings: Mutex<(bool, bool)>,
    pub last_metric_sync: Mutex<chrono::DateTime<chrono::Utc>>,
    pub is_idle_dialog_open: std::sync::atomic::AtomicBool,
    pub saved_idle_seconds: std::sync::atomic::AtomicI32,
    pub dialog_open_extra_seconds: std::sync::atomic::AtomicI32,
    pub minimize_to_tray: std::sync::atomic::AtomicBool,
    /// Tracks total seconds already sent per time_slot key.
    /// This prevents duplicate counting when offline queue is replayed.
    pub slot_seconds_sent: std::sync::Mutex<std::collections::HashMap<String, i32>>,
    pub tracker_manager: std::sync::Mutex<Option<Arc<crate::tracker::TrackerManager>>>,
    pub is_quitting: std::sync::atomic::AtomicBool,
    /// Idle threshold in seconds, refreshed from Supabase every 10-minute block.
    /// Default 300 (5 mins). Reads from organization_member_settings (member
    /// override) or organization_settings (global), falling back to 300.
    pub idle_threshold_seconds: std::sync::atomic::AtomicI32,
    /// UUID of the currently active timer session.
    /// Generated when tracking starts; used to upsert time_entries idempotently.
    pub current_session_uuid: tokio::sync::Mutex<String>,
    /// Unix timestamp (seconds UTC) when the current session started.
    /// 0 means no active session.
    pub current_session_start_ts: std::sync::atomic::AtomicI64,
}


pub fn get_ten_minute_slot_string_utc(now: chrono::DateTime<chrono::Utc>) -> String {
    let minute = (now.minute() / 10) * 10;
    now.with_minute(minute).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap().to_rfc3339()
}

pub fn get_hourly_slot_string_utc(now_utc: chrono::DateTime<chrono::Utc>) -> String {
    let hour = now_utc.hour();
    format!("{:02}:00 - {:02}:00", hour, (hour + 1) % 24)
}
