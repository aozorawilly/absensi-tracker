mod logging;
mod models;
mod screenshot;
mod security_checker;
mod server;
mod supabase;
mod tracking;
mod persistence;

use crate::logging::{get_recent_logs, log_event, init_logger};
use crate::models::{Organization, Project, TaskModel, AppUsageLog, UrlUsageLog, ActivityRecord};
use crate::server::{start_server, ExtensionState};
use crate::supabase::{AppState, SupabaseClient};
use crate::tracking::{start_tracking, ActivityCounter};
use crate::persistence::{PersistenceManager, LocalState};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use chrono::Timelike;
use tauri::{State, Manager};

// =========================================================================
// DEPENDENSI BARU UNTUK PROXY AMAN CLOUDFLARE SATPAM (HMAC VERIFICATION)
// =========================================================================
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};
use reqwest::header::{HeaderMap, HeaderValue};

type HmacSha256 = Hmac<Sha256>;

// Pastikan string rahasia ini sama persis dengan TRACKER_HMAC_SECRET di Cloudflare Worker-mu!
const SHARED_SECRET: &[u8] = b"vhbKJTDRYUIbjvcjuJuuURsKWMPOdwuqnBD";
// =========================================================================

#[tauri::command]
async fn login(
    email: String,
    password: String,
    state: State<'_, Arc<AppState>>,
) -> Result<serde_json::Value, String> {
    let result = state.supabase.sign_in(&email, &password).await?;

    if let Some(token) = result.get("access_token").and_then(|t| t.as_str()) {
        let user_id = result["user"]["id"].as_str().unwrap_or("");
        let metadata = result["user"]["user_metadata"].as_object();
        let nickname = metadata.and_then(|m| m.get("full_name").or(m.get("display_name")))
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| email.split('@').next().unwrap_or("User"));

        {
            let mut user_id_lock = state.user_id.lock().await;
            *user_id_lock = Some(user_id.to_string());
        }
        {
            let mut auth_token = state.auth_token.lock().await;
            *auth_token = Some(token.to_string());
        }

        // Save to persistence
        {
            let mut p_lock = state.persistence.lock().await;
            if let Some(pm) = p_lock.as_ref() {
                let mut ls = pm.load_state().unwrap_or_default();
                ls.auth_token = Some(token.to_string());
                ls.last_user_id = Some(user_id.to_string());
                ls.user_email = Some(email.clone());
                ls.user_nickname = Some(nickname.to_string());
                pm.save_state(&ls);
            }
        }

        state.member_id.store(0, std::sync::atomic::Ordering::SeqCst);
        state.organization_id.store(0, std::sync::atomic::Ordering::SeqCst);
        state.project_id.store(0, std::sync::atomic::Ordering::SeqCst);
        state.task_id.store(0, std::sync::atomic::Ordering::SeqCst);
        state.timer_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
    }

    Ok(result)
}

#[tauri::command]
async fn get_session(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    let mut p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            if let Some(token) = ls.auth_token {
                // Initialize session in memory
                {
                    let mut auth_token = state.auth_token.lock().await;
                    *auth_token = Some(token.clone());
                }
                if let Some(uid) = ls.last_user_id {
                    let mut user_id_lock = state.user_id.lock().await;
                    *user_id_lock = Some(uid);
                }
                
                return Ok(serde_json::json!({
                    "authenticated": true,
                    "user": {
                        "email": ls.user_email.unwrap_or_default(),
                        "user_metadata": {
                            "full_name": ls.user_nickname.clone().unwrap_or_default()
                        }
                    },
                    "nickname": ls.user_nickname.unwrap_or_default()
                }));
            }
        }
    }
    Ok(serde_json::json!({ "authenticated": false }))
}

#[tauri::command]
async fn toggle_tracking(
    enable: bool,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    state
        .is_tracking
        .store(enable, std::sync::atomic::Ordering::SeqCst);
    counter
        .is_tracking
        .store(enable, std::sync::atomic::Ordering::SeqCst);
    
    if !enable {
        let old_member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
        let old_project_id = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
        let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

        spawn_background_sync_with_context(
            state.inner().clone(), 
            counter.inner().clone(), 
            handle.clone(),
            old_member_id,
            p_opt
        );

        save_local_timer_state(&state).await;
    }

    log_event(&format!("Tracking toggled: {}", enable));
    Ok(())
}

#[tauri::command]
fn get_activity(counter: State<'_, Arc<ActivityCounter>>) -> serde_json::Value {
    serde_json::json!({
        "keys": counter.keys_count.load(std::sync::atomic::Ordering::SeqCst),
        "clicks": counter.clicks_count.load(std::sync::atomic::Ordering::SeqCst),
    })
}

#[tauri::command]
fn get_timer_seconds(state: State<'_, Arc<AppState>>) -> i32 {
    state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst)
}

fn today_local() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

async fn save_local_timer_state(state: &Arc<AppState>) {
    let today = today_local();
    let seconds = state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst);
    let org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone()
    };

    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_else(|| LocalState {
            last_update_date: today.clone(),
            ..Default::default()
        });

        if ls.last_update_date != today {
            ls.org_seconds.clear();
            ls.last_update_date = today;
        }
        ls.last_user_id = user_id;
        if org_id != 0 {
            ls.org_seconds.insert(org_id, seconds);
        }
        pm.save_state(&ls);
    }
}

async fn get_cached_org_seconds(state: &Arc<AppState>, user_id: &str, org_id: i64) -> i32 {
    if let Some(pm) = state.persistence.lock().await.as_ref() {
        if let Some(ls) = pm.load_state() {
            let is_same_user = ls.last_user_id.as_deref() == Some(user_id);
            if ls.last_update_date == today_local() && is_same_user {
                return *ls.org_seconds.get(&org_id).unwrap_or(&0);
            }
        }
    }
    0
}

async fn get_local_org_seconds(state: &Arc<AppState>, user_id: &str, org_id: i64) -> i32 {
    let cached_seconds = get_cached_org_seconds(state, user_id, org_id).await;
    let active_org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);
    let current_seconds = if active_org_id == org_id {
        state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst)
    } else {
        0
    };
    std::cmp::max(cached_seconds, current_seconds)
}

// =========================================================================
// FUNGSI INTERNAL: UPLOAD SCREENSHOT DENGAN ENKRIPSI TAMENG HMAC
// =========================================================================
pub async fn upload_screenshot_to_proxy_internal(image_bytes: Vec<u8>, _member_id: String) -> Result<String, String> {
    let proxy_url = "https://ubig-tracker-satpam.asyrorikuba.workers.dev/rest/v1/screenshots";

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Time went backwards")
        .as_secs()
        .to_string();

    let mut mac = HmacSha256::new_from_slice(SHARED_SECRET).expect("HMAC key error");
    mac.update(&image_bytes);         
    mac.update(timestamp.as_bytes()); 
    
    let result = mac.finalize();
    let signature_hex = hex::encode(result.into_bytes());

    let mut headers = HeaderMap::new();
    headers.insert("X-UBIG-Signature", HeaderValue::from_str(&signature_hex).unwrap());
    headers.insert("X-UBIG-Timestamp", HeaderValue::from_str(&timestamp).unwrap());
    headers.insert("Content-Type", HeaderValue::from_static("image/png"));

    let client = reqwest::Client::new();
    let response = client.post(proxy_url)
        .headers(headers)
        .body(image_bytes)
        .send()
        .await
        .map_err(|e| format!("Gagal menghubungi proxy: {}", e))?;

    if response.status().is_success() {
        let body = response.text().await.unwrap_or_default();
        // Presumsi: Proxy mengembalikan public_url jika sukses
        if body.starts_with("http") {
            Ok(body)
        } else {
            Ok("Success".to_string())
        }
    } else {
        Err(format!("Ditolak proxy dengan status: {}", response.status()))
    }
}

#[tauri::command]
pub async fn upload_screenshot_to_proxy(image_bytes: Vec<u8>, member_id: String) -> Result<String, String> {
    upload_screenshot_to_proxy_internal(image_bytes, member_id).await
}

#[tauri::command]
async fn take_screenshot(blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
    let window_title = active_win_pos_rs::get_active_window().ok().map(|w| w.title);
    // Use capture_and_process instead of raw capture_screen to get integrity checks too
    crate::screenshot::capture_and_process(blur_factor.is_some(), window_title.as_deref())
}
// =========================================================================

#[tauri::command]
async fn get_organizations(state: State<'_, Arc<AppState>>) -> Result<Vec<Organization>, String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    state.supabase.get_organizations(&token, &user_id).await
}

#[tauri::command]
async fn clear_local_cache(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(pm) = state.persistence.lock().await.as_ref() {
        pm.clear_state();
        pm.clear_queue();
    }
    state.timer_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
    state.slot_seconds_sent.lock().unwrap().clear();
    Ok(())
}

#[tauri::command]
async fn get_org_seconds(
    org_id: i64, 
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>
) -> Result<i32, String> {
    let credentials = {
        let token_guard = state.auth_token.lock().await;
        let user_id_guard = state.user_id.lock().await;
        match (token_guard.as_ref(), user_id_guard.as_ref()) {
            (Some(t), Some(u)) => Some((t.clone(), u.clone())),
            _ => None,
        }
    };

    let (token, user_id) = credentials.ok_or("Not authenticated")?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(std::sync::atomic::Ordering::SeqCst));
    Ok(get_org_seconds_with_local_fallback(&state, &token, &user_id, member_id, org_id).await)
}

#[tauri::command]
async fn get_project_seconds(
    project_id: i64, 
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>
) -> Result<i32, String> {
    let credentials = {
        let token_guard = state.auth_token.lock().await;
        let user_id_guard = state.user_id.lock().await;
        match (token_guard.as_ref(), user_id_guard.as_ref()) {
            (Some(t), Some(u)) => Some((t.clone(), u.clone())),
            _ => None,
        }
    };

    let (token, _user_id) = credentials.ok_or("Not authenticated")?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(Ordering::SeqCst));
    
    let remote_seconds = state.supabase.get_project_stats(&token, member_id, project_id).await.unwrap_or(0);
    let local_seconds = 0;
    
    Ok(std::cmp::max(remote_seconds, local_seconds))
}

#[tauri::command]
async fn get_projects(
    org_id: i64,
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Project>, String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(std::sync::atomic::Ordering::SeqCst));
    state.supabase.get_projects_for_member(&token, member_id, org_id).await
}

#[tauri::command]
async fn get_tasks(
    project_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<TaskModel>, String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
    let org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);

    if let Ok(tasks) = state.supabase.get_tasks(&token, project_id, &user_id).await {
        if !tasks.is_empty() {
            return Ok(tasks);
        }
    }

    if member_id != 0 && org_id != 0 {
        if let Ok(tasks) = state.supabase.get_assigned_tasks(&token, member_id, org_id).await {
            let project_tasks: Vec<TaskModel> = tasks
                .into_iter()
                .filter(|task| task.project_id == 0 || task.project_id == project_id)
                .collect();
            if !project_tasks.is_empty() {
                return Ok(project_tasks);
            }
        }
    }

    state.supabase.get_tasks(&token, project_id, &user_id).await
}

#[tauri::command]
async fn create_task(
    name: String,
    project_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<TaskModel, String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    state.supabase.create_task(&token, &name, project_id, &user_id).await
}

#[tauri::command]
async fn update_task(
    task_id: i64,
    name: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    state.supabase.update_task(&token, task_id, &name).await
}

#[tauri::command]
async fn delete_task(
    task_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    state.supabase.delete_task(&token, task_id).await
}

async fn get_org_seconds_with_local_fallback(
    state: &Arc<AppState>,
    token: &str,
    user_id: &str,
    member_id: i64,
    org_id: i64,
) -> i32 {
    let local_seconds = get_local_org_seconds(state, user_id, org_id).await;

    match state.supabase.get_org_stats(token, member_id, org_id).await {
        Ok(remote_seconds) => std::cmp::max(remote_seconds, local_seconds),
        Err(err) => {
            log_event(&format!(
                "Org stats unavailable for {}: {}. Using local cache: {}s.",
                org_id, err, local_seconds
            ));
            local_seconds
        }
    }
}

#[tauri::command]
fn get_logs() -> String {
    get_recent_logs()
}

#[tauri::command]
async fn set_active_ids(
    project_id: i64,
    task_id: i64,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    let old_member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
    let old_project_id = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
    let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

    spawn_background_sync_with_context(
        state.inner().clone(), 
        counter.inner().clone(), 
        handle.clone(),
        old_member_id,
        p_opt
    );

    state.project_id.store(project_id, std::sync::atomic::Ordering::SeqCst);
    state.task_id.store(task_id, std::sync::atomic::Ordering::SeqCst);
    log_event(&format!("Active IDs set: project={}, task={}", project_id, task_id));
    Ok(())
}

#[tauri::command]
async fn set_active_org(
    org_id: i64,
    current_seconds: Option<i32>,
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<i64, String> {
    let old_member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
    let old_project_id = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
    let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

    spawn_background_sync_with_context(
        state.inner().clone(), 
        counter.inner().clone(), 
        handle.clone(),
        old_member_id,
        p_opt
    );

    let token = {
        let guard = state.auth_token.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("No user ID")?
    };

    let member_id = match member_id {
        Some(id) if id != 0 => id,
        _ => state.supabase.get_member_id(&token, &user_id, org_id).await?,
    };
    let previous_org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);
    let target_local_seconds = get_cached_org_seconds(state.inner(), &user_id, org_id).await;
    if let Some(current_seconds) = current_seconds {
        if previous_org_id != 0 && previous_org_id != org_id {
            state.timer_seconds.store(current_seconds, std::sync::atomic::Ordering::SeqCst);
        }
    }
    if previous_org_id != 0 {
        save_local_timer_state(state.inner()).await;
    }
    state.member_id.store(member_id, std::sync::atomic::Ordering::SeqCst);
    state.organization_id.store(org_id, std::sync::atomic::Ordering::SeqCst);
    
    state.timer_seconds.store(target_local_seconds, std::sync::atomic::Ordering::SeqCst);
    save_local_timer_state(state.inner()).await;

    log_event(&format!("Active organization switched to {}. Local stats: {}s.", org_id, target_local_seconds));
    Ok(member_id)
}

#[tauri::command]
fn quit_app(handle: tauri::AppHandle) {
    log_event("Application quitting via menu...");
    handle.exit(0);
}

#[tauri::command]
fn set_minimize_to_tray(enable: bool, state: State<'_, Arc<AppState>>) {
    state.minimize_to_tray.store(enable, std::sync::atomic::Ordering::SeqCst);
    log_event(&format!("Minimize to tray set to: {}", enable));
}

#[tauri::command]
async fn logout(
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
    counter.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);

    let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
    let project_id = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
    let p_opt = if project_id != 0 { Some(project_id) } else { None };

    if member_id != 0 {
        perform_sync_with_context(
            &state, 
            &counter, 
            &handle, 
            Some(member_id), 
            Some(p_opt)
        ).await;
    }

    {
        let mut p_lock = state.persistence.lock().await;
        if let Some(pm) = p_lock.as_ref() {
            let mut ls = pm.load_state().unwrap_or_default();
            ls.auth_token = None;
            ls.last_user_id = None;
            ls.user_email = None;
            ls.user_nickname = None;
            pm.save_state(&ls);
        }
    }
    {
        let mut auth = state.auth_token.lock().await;
        let mut user = state.user_id.lock().await;
        *auth = None;
        *user = None;
    }
    state.member_id.store(0, std::sync::atomic::Ordering::SeqCst);
    state.organization_id.store(0, std::sync::atomic::Ordering::SeqCst);
    state.project_id.store(0, std::sync::atomic::Ordering::SeqCst);
    state.task_id.store(0, std::sync::atomic::Ordering::SeqCst);
    state.timer_seconds.store(0, std::sync::atomic::Ordering::SeqCst);

    log_event("User logged out. Progress synced and session cleared.");
    Ok(())
}

#[tauri::command]
async fn handle_idle_result(
    result: String,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
) -> Result<(), String> {
    state.is_idle_dialog_open.store(false, std::sync::atomic::Ordering::SeqCst);
    counter.idle_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
    
    match result.as_str() {
        "keep" => { log_event("Idle time kept."); }
        "discard" => {
            log_event("Idle time discarded (-5m). Stopping timer.");
            let current = state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst);
            state.timer_seconds.store(current.saturating_sub(300), std::sync::atomic::Ordering::SeqCst);
            state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        "stop" => {
            log_event("Timer stopped due to idle.");
            state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        _ => {}
    }
    Ok(())
}

#[tauri::command]
fn write_log(message: String) {
    log_event(&message);
}

async fn flush_offline_queue(state: Arc<AppState>, token: String) {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut queue = pm.load_queue();
        if queue.screenshots.is_empty() && queue.activities.is_empty() && queue.usage_batches.is_empty() {
            return;
        }

        log_event(&format!("Flushing offline queue ({} shots, {} activities, {} usage batches)...", 
            queue.screenshots.len(), queue.activities.len(), queue.usage_batches.len()));

        let mut changed = false;

        if !queue.activities.is_empty() {
            let mut successful_indices = Vec::new();
            for (i, act) in queue.activities.iter().enumerate() {
                if let Ok(_) = state.supabase.upsert_activity_rpc(
                    &token, act.organization_member_id, act.project_id, &act.time_slot, 
                    act.duration_seconds, act.keyboard_seconds, act.mouse_seconds, 0, 0
                ).await {
                    successful_indices.push(i);
                } else {
                    break;
                }
            }
            if !successful_indices.is_empty() {
                changed = true;
                for &i in successful_indices.iter().rev() {
                    queue.activities.remove(i);
                }
            }
        }

        if !queue.usage_batches.is_empty() {
            let mut successful_indices = Vec::new();
            let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
            for (i, batch) in queue.usage_batches.iter().enumerate() {
                let mut batch_success = true;
                for app in &batch.app_usage {
                    if let Err(_) = state.supabase.upsert_app_usage_rpc(&token, member_id, app.project_id, &app.app_name, app.time_spent_seconds, app.sessions_added, &batch.recorded_at).await {
                        batch_success = false;
                        break;
                    }
                }
                if batch_success {
                    for url in &batch.url_usage {
                        if let Err(_) = state.supabase.upsert_url_usage_rpc(&token, member_id, url.project_id, &url.domain, &url.title, &url.url, url.time_spent_seconds, &batch.recorded_at).await {
                            batch_success = false;
                            break;
                        }
                    }
                }

                if batch_success {
                    successful_indices.push(i);
                } else {
                    break;
                }
            }
            if !successful_indices.is_empty() {
                changed = true;
                for &i in successful_indices.iter().rev() {
                    queue.usage_batches.remove(i);
                }
            }
        }

        if !queue.screenshots.is_empty() {
            let mut successful_indices = Vec::new();
            for (i, shot) in queue.screenshots.iter().enumerate() {
                match state.supabase.upload_screenshot(&token, shot.metadata.organization_member_id, shot.data.clone()).await {
                    Ok(url) => {
                        let mut meta = shot.metadata.clone();
                        meta.full_url = url.clone();
                        meta.thumb_url = url;
                        if let Ok(_) = state.supabase.register_screenshot(&token, meta).await {
                            successful_indices.push(i);
                        } else {
                            break;
                        }
                    }
                    Err(_) => { break; }
                }
            }
            if !successful_indices.is_empty() {
                changed = true;
                for &i in successful_indices.iter().rev() {
                    queue.screenshots.remove(i);
                }
            }
        }

        if changed {
            pm.save_queue(&queue);
            if queue.screenshots.is_empty() && queue.activities.is_empty() && queue.usage_batches.is_empty() {
                log_event("Offline queue fully cleared.");
            } else {
                log_event("Offline queue partially flushed.");
            }
        }
    }
}

async fn start_sync_loop(state: Arc<AppState>, counter: Arc<ActivityCounter>, handle: tauri::AppHandle) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
    interval.tick().await;

    loop {
        interval.tick().await;
        let now_local = chrono::Local::now();

        if let Some(_pm) = state.persistence.lock().await.as_ref() {
            let last_stored = _pm.load_state();
            if let Some(ls) = last_stored {
                let today = now_local.format("%Y-%m-%d").to_string();
                if ls.last_update_date != today {
                    log_event(&format!("Midnight detected ({} -> {}). Resetting timer.", ls.last_update_date, today));
                    state.timer_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
                    state.slot_seconds_sent.lock().unwrap().clear();
                    save_local_timer_state(&state).await;
                }
            }
        }
        perform_sync(&state, &counter, &handle).await;
    }
}

async fn sync_internal(
    state: &Arc<AppState>,
    counter: &Arc<ActivityCounter>,
    token: &str,
    member_id: i64,
    p_opt: Option<i64>,
    now_utc: chrono::DateTime<chrono::Utc>,
    _user_id: &str,
) {
    let date_str = now_utc.format("%Y-%m-%d").to_string();
    let ten_min_slot = crate::supabase::get_ten_minute_slot_string_utc(now_utc);
    let iso_recorded = now_utc
        .with_minute(0).unwrap()
        .with_second(0).unwrap()
        .with_nanosecond(0).unwrap()
        .to_rfc3339();

    let raw_delta = counter.tracked_seconds_since_sync.swap(0, Ordering::SeqCst);
    
    let net_delta = {
        let mut map = state.slot_seconds_sent.lock().unwrap();
        let already_sent = *map.get(&ten_min_slot).unwrap_or(&0);
        let new_total = already_sent + raw_delta;
        let capped_total = new_total.min(600);
        let net_new = capped_total - already_sent;
        map.insert(ten_min_slot.clone(), capped_total);
        net_new.max(0) 
    };

    state.timer_seconds.fetch_add(raw_delta, std::sync::atomic::Ordering::SeqCst);
    let delta = net_delta;
    
    log_event(&format!("Sync Slot: {} | Delta: {}s | Raw: {}s | NewTotal: {}s", ten_min_slot, delta, raw_delta, net_delta));
    
    {
        let mut last_sync = state.last_metric_sync.lock().await;
        *last_sync = now_utc;
    }

    if delta <= 0 {
        let usage = counter.app_usage.lock().unwrap();
        let urls = counter.url_usage.lock().unwrap();
        if usage.is_empty() && urls.is_empty() && counter.keys_count.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            return;
        }
    }

    let app_records: Vec<AppUsageLog> = {
        let mut usage = counter.app_usage.lock().unwrap();
        let mut sessions = counter.app_sessions.lock().unwrap();
        usage.drain().map(|(name, seconds)| {
            let s_count = sessions.remove(&name).unwrap_or(0);
            AppUsageLog {
                id: None,
                organization_member_id: member_id,
                app_name: name,
                time_spent_seconds: seconds,
                sessions_added: s_count,
                usage_date: date_str.clone(),
                project_id: p_opt,
            }
        }).collect()
    };

    let url_records: Vec<UrlUsageLog> = {
        let mut usage = counter.url_usage.lock().unwrap();
        usage.drain().map(|(url, (title, domain, seconds))| {
            UrlUsageLog {
                id: None,
                organization_member_id: member_id,
                url: url.clone(),
                title,
                domain,
                time_spent_seconds: seconds,
                usage_date: date_str.clone(),
                project_id: p_opt,
            }
        }).collect()
    };

    let keys = counter.keys_count.swap(0, std::sync::atomic::Ordering::SeqCst);
    let clicks = counter.clicks_count.swap(0, std::sync::atomic::Ordering::SeqCst);
    let kb_secs = counter.kb_active_seconds.swap(0, std::sync::atomic::Ordering::SeqCst);
    let mouse_secs = counter.mouse_active_seconds.swap(0, std::sync::atomic::Ordering::SeqCst);
    let unified_active_secs = counter.combined_active_seconds.swap(0, std::sync::atomic::Ordering::SeqCst);

    save_local_timer_state(state).await;

    if state.supabase.is_network_available() {
        let mut any_error = false;
        
        let total_raw = kb_secs + mouse_secs;
        let (send_kb, send_mouse) = if total_raw > 0 {
            let ratio = unified_active_secs as f32 / total_raw as f32;
            let sk = (kb_secs as f32 * ratio).round() as i32;
            let sm = unified_active_secs - sk;
            (sk, sm)
        } else {
            (0, 0)
        };
        
        if delta > 0 || keys > 0 || clicks > 0 {
            if let Err(e) = state.supabase.upsert_activity_rpc(token, member_id, p_opt, &ten_min_slot, delta, send_kb, send_mouse, keys, clicks).await {
                log_event(&format!("Activity sync failed, will save offline: {}", e));
                any_error = true;
            }
        }
        
        let mut failed_apps = Vec::new();
        for app in app_records.clone() {
            if let Err(e) = state.supabase.upsert_app_usage_rpc(token, member_id, p_opt, &app.app_name, app.time_spent_seconds, app.sessions_added, &iso_recorded).await {
                 log_event(&format!("App usage sync failed for {}: {}", app.app_name, e));
                 failed_apps.push(app);
                 any_error = true;
            }
        }
        
        let mut failed_urls = Vec::new();
        for url in url_records.clone() {
            if let Err(e) = state.supabase.upsert_url_usage_rpc(token, member_id, p_opt, &url.domain, &url.title, &url.url, url.time_spent_seconds, &iso_recorded).await {
                log_event(&format!("URL usage sync failed for {}: {}", url.domain, e));
                failed_urls.push(url);
                any_error = true;
            }
        }
        
        if !any_error {
            return;
        }
        
        if let Some(pm) = state.persistence.lock().await.as_ref() {
            if any_error {
                pm.add_activity(ActivityRecord {
                    id: None,
                    organization_member_id: member_id,
                    project_id: p_opt,
                    activity_date: date_str.clone(),
                    time_slot: ten_min_slot.clone(), 
                    starts_at: iso_recorded.clone(),
                    keyboard_seconds: kb_secs,
                    mouse_seconds: mouse_secs,
                    active_seconds: delta,
                    tracked_seconds: delta,
                    duration_seconds: delta,
                    client_type: "desktop".to_string(),
                });
                if !failed_apps.is_empty() || !failed_urls.is_empty() {
                    pm.add_usage(crate::persistence::OfflineUsage {
                        app_usage: failed_apps,
                        url_usage: failed_urls,
                        recorded_at: iso_recorded,
                    });
                }
            }
        }
    } else if let Some(pm) = state.persistence.lock().await.as_ref() {
        if keys > 0 || clicks > 0 || kb_secs > 0 || mouse_secs > 0 || delta > 0 {
            pm.add_activity(ActivityRecord {
                id: None,
                organization_member_id: member_id,
                project_id: p_opt,
                activity_date: date_str,
                time_slot: iso_recorded.clone(),
                starts_at: iso_recorded.clone(),
                keyboard_seconds: kb_secs,
                mouse_seconds: mouse_secs,
                active_seconds: delta,
                tracked_seconds: delta,
                duration_seconds: delta,
                client_type: "desktop".to_string(),
            });
        }
        if !app_records.is_empty() || !url_records.is_empty() {
            pm.add_usage(crate::persistence::OfflineUsage {
                app_usage: app_records,
                url_usage: url_records,
                recorded_at: iso_recorded,
            });
        }
    }
}

async fn perform_sync_with_context(
    state: &Arc<AppState>, 
    counter: &Arc<ActivityCounter>, 
    handle: &tauri::AppHandle,
    override_member_id: Option<i64>,
    override_project_id: Option<Option<i64>>,
) {
    let now_utc = chrono::Utc::now();
    let idle_secs = counter.idle_seconds.load(std::sync::atomic::Ordering::SeqCst);
    
    if idle_secs >= 1200 {
        let is_open = state.is_idle_dialog_open.load(std::sync::atomic::Ordering::SeqCst);
        let idle_mins = idle_secs / 60;
        
        use tauri::Emitter;
        if !is_open {
            state.is_idle_dialog_open.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = handle.emit("show-idle-prompt", idle_mins);
        } else {
            let _ = handle.emit("update-idle-time", idle_mins);
        }
    }

    let credentials = {
        let token_guard = state.auth_token.lock().await;
        let user_id_guard = state.user_id.lock().await;
        match (token_guard.as_ref(), user_id_guard.as_ref()) {
            (Some(t), Some(u)) => Some((t.clone(), u.clone())),
            _ => None,
        }
    };

    if let Some((token, user_id)) = credentials {
        let member_id = override_member_id.unwrap_or_else(|| state.member_id.load(std::sync::atomic::Ordering::SeqCst));
        if member_id == 0 { return; }

        let is_tracking = state.is_tracking.load(std::sync::atomic::Ordering::SeqCst);
        let p_opt = match override_project_id {
            Some(p) => p,
            None => {
                let pid = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
                if pid != 0 { Some(pid) } else { None }
            }
        };

        if is_tracking || counter.keys_count.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            sync_internal(state, counter, &token, member_id, p_opt, now_utc, &user_id).await;
        }

        if state.supabase.is_network_available() {
            flush_offline_queue(state.clone(), token.to_string()).await;

            let org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);
            let server_total = if let Some(pid) = p_opt {
                state.supabase.get_project_stats(&token, member_id, pid).await.ok()
            } else if org_id != 0 {
                state.supabase.get_org_stats(&token, member_id, org_id).await.ok()
            } else {
                None
            };

            if let Some(total) = server_total {
                state.timer_seconds.store(total, std::sync::atomic::Ordering::SeqCst);
                log_event(&format!("Timer snapped to server: {}s", total));
            }
        }
    }
}

async fn perform_sync(state: &Arc<AppState>, counter: &Arc<ActivityCounter>, handle: &tauri::AppHandle) {
    perform_sync_with_context(state, counter, handle, None, None).await;
}

fn spawn_background_sync_with_context(
    state: Arc<AppState>, 
    counter: Arc<ActivityCounter>, 
    handle: tauri::AppHandle,
    member_id: i64,
    project_id: Option<i64>
) {
    tauri::async_runtime::spawn(async move {
        perform_sync_with_context(&state, &counter, &handle, Some(member_id), Some(project_id)).await;
    });
}

async fn start_screenshot_loop(state: Arc<AppState>) {
    let mut pending_shots: Vec<chrono::DateTime<chrono::Local>> = Vec::new();
    let mut current_block_start: Option<chrono::DateTime<chrono::Local>> = None;
    let mut cached_settings: Option<crate::models::ScreenshotSetting> = None;

    loop {
        let auth = {
            let token_guard = state.auth_token.lock().await;
            token_guard.clone()
        };

        if let Some(token) = auth {
            let is_tracking = state.is_tracking.load(std::sync::atomic::Ordering::SeqCst);
            let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
            let org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);

            if is_tracking && member_id != 0 && org_id != 0 {
                let now = chrono::Local::now();
                let block_minute = (now.minute() / 10) * 10;
                let block_start = now.with_minute(block_minute).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap();
                
                if current_block_start != Some(block_start) || cached_settings.is_none() {
                    if let Ok(settings) = state.supabase.get_screenshot_settings(&token, member_id, org_id).await {
                        cached_settings = Some(settings.clone());
                        if settings.is_enabled {
                            current_block_start = Some(block_start);
                            pending_shots.clear();
                            
                            if settings.frequency_seconds > 0 {
                                let count = 600 / settings.frequency_seconds;
                                for i in 0..count {
                                    let min_off = i * settings.frequency_seconds;
                                    let max_off = (i + 1) * settings.frequency_seconds;
                                    let rand_off = min_off + (rand::random::<i32>().abs() % (max_off - min_off));
                                    
                                    let shot_time = block_start + chrono::Duration::seconds(rand_off as i64);
                                    if shot_time > now {
                                        pending_shots.push(shot_time);
                                    }
                                }
                                pending_shots.sort();
                                log_event(&format!("Scheduled {} screenshots for block starting {}", pending_shots.len(), block_start.format("%H:%M")));
                            }
                        }
                    }
                }

                if let Some(settings) = &cached_settings {
                    if settings.is_enabled {
                        if let Some(next_shot) = pending_shots.first() {
                            if now >= *next_shot {
                                pending_shots.remove(0);
                                log_event("Capturing scheduled screenshot...");
                                                    let (window_title, process_name) = if let Ok(win) = active_win_pos_rs::get_active_window() {
                                                        let app = win.process_path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                                                        (Some(win.title), Some(app))
                                                    } else {
                                                        (None, None)
                                                    };

                                                    if let Ok(all_data) = crate::screenshot::capture_and_process(settings.blur_screenshots, window_title.as_deref()) {

                                                    for (i, data) in all_data.into_iter().enumerate() {
                                                        // Integrated HMAC-Signed Proxy Upload
                                                        match upload_screenshot_to_proxy_internal(data.clone(), member_id.to_string()).await {
                                                            Ok(_public_url) => {
                                                                log_event(&format!("Screenshot {} uploaded via Proxy. Active Window: {:?}", i+1, window_title));
                                                                
                                                                let project_id_val = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
                                                                let p_opt = if project_id_val != 0 { Some(project_id_val) } else { None };
                                                                let task_id_val = state.task_id.load(std::sync::atomic::Ordering::SeqCst);
                                                                let t_opt = if task_id_val != 0 { Some(task_id_val) } else { None };
                                                                
                                                                let now_utc = chrono::Utc::now();
                                                                let slot_minute = (now_utc.minute() / 10) * 10;
                                                                let slot_str = now_utc.with_minute(slot_minute).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap().to_rfc3339();
                                                                
                                                                let activity_id = state.supabase.upsert_activity_rpc(
                                                                    &token, 
                                                                    member_id, 
                                                                    p_opt, 
                                                                    &slot_str, 
                                                                    0, 0, 0, 0, 0
                                                                ).await.ok().flatten();
                                                                
                                                                let ss_record = crate::models::ScreenshotRecord {
                                                                    id: None,
                                                                    organization_member_id: member_id,
                                                                    project_id: p_opt,
                                                                    task_id: t_opt,
                                                                    activity_id,
                                                                    screenshot_date: now_utc.format("%Y-%m-%d").to_string(),
                                                                    time_slot: slot_str,
                                                                    recorded_at: now_utc.to_rfc3339(),
                                                                    full_url: _public_url.clone(),
                                                                    thumb_url: _public_url,
                                                                    screen_number: i as i32 + 1,
                                                                    active_window: window_title.clone(),
                                                                    active_process: process_name.clone(),
                                                                };
                                                                let _ = state.supabase.register_screenshot(&token, ss_record).await;
                                                                log_event(&format!("Screenshot {} uploaded and registered with window metadata.", i+1));
                                                            },
                                                            Err(e) => log_event(&format!("Screenshot {} proxy upload failed: {}", i+1, e)),
                                                        }
                                                    }
                                                }
                            }
                        }
                    }
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = dotenvy::dotenv();
    
    // Linux Environment Diagnostic
    #[cfg(target_os = "linux")]
    {
        let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_string());
        log_event(&format!("Linux session type detected: {}", session_type));
        if session_type == "wayland" {
            log_event("Wayland detected: Using XDG Portal & Security Checker for screenshots.");
        }
    }
    let supabase_url = std::env::var("SUPABASE_URL")
        .or_else(|_| {
            option_env!("SUPABASE_URL").map(String::from).ok_or("MISSING")
        })
        .unwrap_or_else(|_| "https://oxkuxwkehinhyxfsauqe.supabase.co".to_string());
        
    let supabase_key = std::env::var("SUPABASE_KEY")
        .or_else(|_| {
            option_env!("SUPABASE_KEY").map(String::from).ok_or("MISSING")
        })
        .unwrap_or_else(|_| "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6Im94a3V4d2tlaGluaHl4ZnNhdXFlIiwicm9sZSI6ImFub24iLCJpYXQiOjE3NTc5NDYxOTMsImV4cCI6MjA3MzUyMjE5M30.g3BjGtZCSFxnBDwMWkaM2mEcnCkoDL92fvTP_gUgR20".to_string());

    let supabase_client = Arc::new(SupabaseClient::new(supabase_url, supabase_key));

    let extension_state = Arc::new(ExtensionState {
        current_url: std::sync::Mutex::new(None),
    });

    let app_state = Arc::new(AppState {
        supabase: supabase_client.clone(),
        auth_token: tokio::sync::Mutex::new(None),
        user_id: tokio::sync::Mutex::new(None),
        member_id: std::sync::atomic::AtomicI64::new(0),
        organization_id: std::sync::atomic::AtomicI64::new(0),
        project_id: std::sync::atomic::AtomicI64::new(0),
        task_id: std::sync::atomic::AtomicI64::new(0),
        is_tracking: std::sync::atomic::AtomicBool::new(false),
        timer_seconds: std::sync::atomic::AtomicI32::new(0),
        _current_slot: tokio::sync::Mutex::new(None),
        persistence: tokio::sync::Mutex::new(None),
        last_metric_sync: tokio::sync::Mutex::new(chrono::Utc::now()),
        is_idle_dialog_open: std::sync::atomic::AtomicBool::new(false),
        minimize_to_tray: std::sync::atomic::AtomicBool::new(true),
        slot_seconds_sent: std::sync::Mutex::new(std::collections::HashMap::new()),
    });

    let counter = Arc::new(ActivityCounter::new());

    start_tracking(counter.clone(), extension_state.clone());
    start_server(extension_state.clone());

    let gitlab_token = std::env::var("GITLAB_TOKEN").unwrap_or_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_updater::Builder::new()
                .header("Private-Token", gitlab_token)
                .unwrap()
                .build(),
        )
        .manage(app_state.clone())
        .manage(counter.clone())
        .manage(extension_state)
        .setup(move |app| {
            init_logger(&app.handle());
            app_state.minimize_to_tray.store(true, std::sync::atomic::Ordering::SeqCst);

            let sec = crate::security_checker::check_session_security();
            log_event(&format!("[Security] Session type: {}. Isolated XWayland: {}", sec.session_type, sec.is_isolated));

            supabase_client.clone().start_heartbeat();
            let pm = PersistenceManager::new(&app.handle());
            
            {
                let mut p_lock = app_state.persistence.blocking_lock();
                *p_lock = Some(pm);
            }

            let sync_state = app_state.clone();
            let sync_counter = counter.clone();
            let sync_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                start_sync_loop(sync_state, sync_counter, sync_handle).await;
            });

            let ss_state = app_state.clone();
            tauri::async_runtime::spawn(async move {
                start_screenshot_loop(ss_state).await;
            });

            let window = app.get_webview_window("main")
                .expect("CRITICAL: Main window label 'main' not found in config.");
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            let window_clone = window.clone();
            let app_state_close = app_state.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let min_to_tray = app_state_close.minimize_to_tray.load(std::sync::atomic::Ordering::SeqCst);
                    
                    if min_to_tray {
                        api.prevent_close();
                        window_clone.hide().unwrap();
                        log_event("Window minimized to tray.");
                    } else {
                        api.prevent_close();
                        let window_inner = window_clone.clone();
                        tauri::async_runtime::spawn(async move {
                            use tauri_plugin_dialog::DialogExt;
                            window_inner.dialog().message("Apakah Anda yakin ingin keluar dari Absensi Tracker?")
                                .title("Konfirmasi Keluar")
                                .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom("Ya".to_string(), "Tidak".to_string()))
                                .show(move |confirmed| {
                                    if confirmed {
                                        window_inner.app_handle().exit(0);
                                    }
                                });
                        });
                    }
                }
            });

            use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
            use tauri::menu::{Menu, MenuItem};

            let quit_i = MenuItem::with_id(app, "quit", "Quit Absensi Tracker", true, None::<&str>)?;
            let show_i = MenuItem::with_id(app, "show", "Show Main Window", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().cloned()
                    .expect("CRITICAL: No default window icon found."))
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => {
                        log_event("Application quitting via tray menu...");
                        app.exit(0);
                    }
                    "show" => {
                        let window = app.get_webview_window("main").unwrap();
                        let _ = window.show();
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                        log_event("Window restored from tray menu.");
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.unminimize();
                            let _ = window.set_focus();
                            log_event("Window restored from tray icon.");
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            login,
            get_activity,
            get_projects,
            get_project_seconds,
            clear_local_cache,
            get_tasks,
            take_screenshot,
            upload_screenshot_to_proxy, // <--- BERHASIL TERDAFTAR DI SINI!
            get_organizations,
            get_logs,
            write_log,
            toggle_tracking,
            set_active_ids,
            set_active_org,
            get_timer_seconds,
            handle_idle_result,
            logout,
            get_session,
            quit_app,
            set_minimize_to_tray,
            get_org_seconds,
            create_task,
            update_task,
            delete_task
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}