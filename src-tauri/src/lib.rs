mod logging;
mod models;
mod screenshot;
mod server;
mod supabase;
mod tracking;
mod tracker;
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

        let refresh_token = result.get("refresh_token").and_then(|r| r.as_str());
        let expires_in = result.get("expires_in").and_then(|e| e.as_i64()).unwrap_or(3600);
        let expires_at = chrono::Utc::now().timestamp() + expires_in;

        // Save to persistence
        {
            let p_lock = state.persistence.lock().await;
            if let Some(pm) = p_lock.as_ref() {
                let mut ls = pm.load_state().unwrap_or_default();
                ls.auth_token = Some(token.to_string());
                ls.refresh_token = refresh_token.map(|r| r.to_string());
                ls.token_expires_at = Some(expires_at);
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

async fn get_valid_token_or_refresh(state: &AppState) -> Result<String, String> {
    // 1. Check in-memory token and its expiry
    let mut auth_guard = state.auth_token.lock().await;
    
    // Read LocalState
    let (refresh_token, expires_at) = {
        let p_lock = state.persistence.lock().await;
        if let Some(pm) = p_lock.as_ref() {
            if let Some(ls) = pm.load_state() {
                (ls.refresh_token, ls.token_expires_at)
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    };

    let now = chrono::Utc::now().timestamp();
    let is_expired = match expires_at {
        Some(exp) => now >= (exp - 300), // Refresh if within 5 minutes of expiry
        None => true,
    };

    if !is_expired {
        if let Some(tok) = auth_guard.as_ref() {
            return Ok(tok.clone());
        }
    }

    // If network is offline, we cannot refresh. Fall back to existing cached token to allow offline tracking.
    if !state.supabase.is_network_available() {
        if let Some(tok) = auth_guard.as_ref() {
            return Ok(tok.clone());
        }
        let p_lock = state.persistence.lock().await;
        if let Some(pm) = p_lock.as_ref() {
            if let Some(ls) = pm.load_state() {
                if let Some(tok) = ls.auth_token {
                    *auth_guard = Some(tok.clone());
                    return Ok(tok);
                }
            }
        }
        return Err("Offline and no cached auth token".to_string());
    }

    // 2. Attempt refresh if online
    if let Some(ref_tok) = refresh_token {
        log_event("Token expired or expiring soon, attempting refresh...");
        match state.supabase.refresh_session(&ref_tok).await {
            Ok(result) => {
                if let Some(new_access) = result.get("access_token").and_then(|t| t.as_str()) {
                    let new_refresh = result.get("refresh_token").and_then(|r| r.as_str());
                    let expires_in = result.get("expires_in").and_then(|e| e.as_i64()).unwrap_or(3600);
                    let new_expires_at = chrono::Utc::now().timestamp() + expires_in;

                    // Update memory
                    *auth_guard = Some(new_access.to_string());
                    
                    // Update persistence
                    let p_lock = state.persistence.lock().await;
                    if let Some(pm) = p_lock.as_ref() {
                        let mut ls = pm.load_state().unwrap_or_default();
                        ls.auth_token = Some(new_access.to_string());
                        ls.refresh_token = new_refresh.map(|r| r.to_string());
                        ls.token_expires_at = Some(new_expires_at);
                        pm.save_state(&ls);
                    }
                    
                    log_event("Session refreshed successfully.");
                    return Ok(new_access.to_string());
                } else {
                    return Err("Refresh returned invalid response".to_string());
                }
            }
            Err(e) => {
                log_event(&format!("Failed to refresh token: {}", e));
                // If refresh fails but we have a token, fall back to allow offline usage
                if let Some(tok) = auth_guard.as_ref() {
                    return Ok(tok.clone());
                }
                return Err(format!("Auth expired and refresh failed: {}", e));
            }
        }
    }

    Err("No cached session or refresh token available".to_string())
}

#[tauri::command]
async fn get_session(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    match get_valid_token_or_refresh(state.inner()).await {
        Ok(_) => {
            let p_lock = state.persistence.lock().await;
            if let Some(pm) = p_lock.as_ref() {
                if let Some(ls) = pm.load_state() {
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
            Ok(serde_json::json!({ "authenticated": false }))
        }
        Err(e) => {
            log_event(&format!("get_session auto-login refresh failed, checking cached token: {}", e));
            // As a ultimate fallback, check if we still have local user details for offline mode
            let p_lock = state.persistence.lock().await;
            if let Some(pm) = p_lock.as_ref() {
                if let Some(ls) = pm.load_state() {
                    if ls.auth_token.is_some() {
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
    }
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
        
        ls.is_tracking_running = state.is_tracking.load(std::sync::atomic::Ordering::SeqCst);
        ls.timer_last_updated = Some(chrono::Utc::now().timestamp());
        ls.active_org_id = if org_id != 0 { Some(org_id) } else { None };
        
        let pid = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
        ls.active_project_id = if pid != 0 { Some(pid) } else { None };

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

#[tauri::command]
async fn take_screenshot(blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
    crate::screenshot::capture_screen(blur_factor).ok_or_else(|| "Failed to capture screen".to_string())
}

#[tauri::command]
async fn get_organizations(state: State<'_, Arc<AppState>>) -> Result<Vec<Organization>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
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
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let user_id_guard = state.user_id.lock().await;
        user_id_guard.clone().ok_or("Not authenticated")?
    };

    let member_id = member_id.unwrap_or_else(|| state.member_id.load(std::sync::atomic::Ordering::SeqCst));
    Ok(get_org_seconds_with_local_fallback(&state, &token, &user_id, member_id, org_id).await)
}

#[tauri::command]
async fn get_project_seconds(
    project_id: i64, 
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>
) -> Result<i32, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(Ordering::SeqCst));
    
    // Remote stats
    let remote_seconds = state.supabase.get_project_stats(&token, member_id, project_id).await.unwrap_or(0);
    
    // Local fallback - not yet implemented for projects, use 0
    let local_seconds = 0;
    
    Ok(std::cmp::max(remote_seconds, local_seconds))
}

#[tauri::command]
async fn get_projects(
    org_id: i64,
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Project>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(std::sync::atomic::Ordering::SeqCst));
    state.supabase.get_projects_for_member(&token, member_id, org_id).await
}

#[tauri::command]
async fn get_tasks(
    project_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<TaskModel>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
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
    let token = get_valid_token_or_refresh(state.inner()).await?;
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
    let token = get_valid_token_or_refresh(state.inner()).await?;
    state.supabase.update_task(&token, task_id, &name).await
}

#[tauri::command]
async fn delete_task(
    task_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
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

    // FIX: Token dan User ID disalin cepat, Lock langsung hancur di sini
    let token = get_valid_token_or_refresh(state.inner()).await?;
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
async fn quit_app(state: State<'_, Arc<AppState>>, handle: tauri::AppHandle) -> Result<(), String> {
    log_event("Application quitting via menu...");
    save_local_timer_state(state.inner()).await;
    handle.exit(0);
    Ok(())
}

#[tauri::command]
fn get_minimize_to_tray(state: State<'_, Arc<AppState>>) -> bool {
    state.minimize_to_tray.load(std::sync::atomic::Ordering::SeqCst)
}

#[tauri::command]
fn set_minimize_to_tray(enable: bool, state: State<'_, Arc<AppState>>) {
    state.minimize_to_tray.store(enable, std::sync::atomic::Ordering::SeqCst);
    log_event(&format!("Minimize to tray set to: {}", enable));
}

#[derive(Debug, serde::Serialize, serde::Deserialize, Clone)]
pub struct LastSelectedInfo {
    #[serde(rename = "orgId")]
    pub org_id: Option<i64>,
    #[serde(rename = "orgName")]
    pub org_name: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: Option<i64>,
    #[serde(rename = "projectName")]
    pub project_name: Option<String>,
}

#[tauri::command]
async fn get_last_selected(state: State<'_, Arc<AppState>>) -> Result<Option<LastSelectedInfo>, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            if ls.last_org_id.is_some() || ls.last_project_id.is_some() {
                return Ok(Some(LastSelectedInfo {
                    org_id: ls.last_org_id,
                    org_name: ls.last_org_name,
                    project_id: ls.last_project_id,
                    project_name: ls.last_project_name,
                }));
            }
        }
    }
    Ok(None)
}

#[tauri::command]
async fn set_last_selected(
    org_id: Option<i64>,
    org_name: Option<String>,
    project_id: Option<i64>,
    project_name: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        ls.last_org_id = org_id;
        ls.last_org_name = org_name;
        ls.last_project_id = project_id;
        ls.last_project_name = project_name;
        pm.save_state(&ls);
    }
    Ok(())
}

#[tauri::command]
async fn get_start_minimized(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            return Ok(ls.start_minimized);
        }
    }
    Ok(false)
}

#[tauri::command]
async fn set_start_minimized(enable: bool, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        ls.start_minimized = enable;
        pm.save_state(&ls);
    }
    Ok(())
}

#[tauri::command]
async fn get_launch_on_startup(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            return Ok(ls.launch_on_startup);
        }
    }
    Ok(true)
}

#[tauri::command]
async fn set_launch_on_startup(
    enable: bool,
    state: State<'_, Arc<AppState>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        ls.launch_on_startup = enable;
        pm.save_state(&ls);
    }
    use tauri_plugin_autostart::ManagerExt;
    let autostart_manager = handle.autolaunch();
    if enable {
        let _ = autostart_manager.enable();
    } else {
        let _ = autostart_manager.disable();
    }
    Ok(())
}

#[tauri::command]
async fn logout(
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    // 1. Immediately Stop Tracking
    state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
    counter.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);

    // 2. Perform Final Sync before wiping session so progress is saved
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

    // 3. Clear persistent and memory state
    {
        let p_lock = state.persistence.lock().await;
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
    // FIX: Read idle duration from saved snapshot, NOT from counter.idle_seconds
    // which gets zeroed by the mouse click on the Discard button itself.
    let idle_secs = state.saved_idle_seconds.swap(0, std::sync::atomic::Ordering::SeqCst);
    counter.idle_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
    state.is_idle_dialog_open.store(false, std::sync::atomic::Ordering::SeqCst);
    
    log_event(&format!("Idle result: '{}', saved idle duration: {}s", result, idle_secs));
    
    match result.as_str() {
        "keep" => { log_event(&format!("Idle time ({}s) kept.", idle_secs)); }
        "discard" => {
            log_event(&format!("Idle time discarded (-{}s). Stopping timer.", idle_secs));
            let current = state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst);
            state.timer_seconds.store(current.saturating_sub(idle_secs), std::sync::atomic::Ordering::SeqCst);
            state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
            counter.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);

            let token = {
                let guard = state.auth_token.lock().await;
                guard.clone()
            };
            let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
            if let Some(t) = token {
                if member_id != 0 {
                    let end_time = chrono::Utc::now();
                    let start_time = end_time - chrono::Duration::seconds(idle_secs as i64);
                    let sb = state.supabase.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = sb.rollback_idle_time(&t, member_id, start_time, end_time).await;
                    });
                }
            }
        }
        "stop" => {
            log_event("Timer stopped due to idle.");
            state.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
            counter.is_tracking.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        _ => {}
    }
    Ok(())
}

#[tauri::command]
fn write_log(message: String) {
    log_event(&message);
}

#[tauri::command]
fn get_session_type() -> String {
    #[cfg(target_os = "windows")]
    { "windows".to_string() }
    #[cfg(target_os = "macos")]
    { "macos".to_string() }
    #[cfg(target_os = "linux")]
    {
        std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    { "unknown".to_string() }
}

#[tauri::command]
fn get_diagnostics() -> String {
    tracker::get_diagnostics_report()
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

        // 1. Process Activities
        if !queue.activities.is_empty() {
            let mut successful_indices = Vec::new();
            for (i, act) in queue.activities.iter().enumerate() {
                if state.supabase.upsert_activity_rpc(
                    &token, act.organization_member_id, act.project_id, &act.time_slot, 
                    act.duration_seconds, act.keyboard_seconds, act.mouse_seconds, 0, 0
                ).await.is_ok() {
                    successful_indices.push(i);
                } else {
                    // Stop on first error for this category to preserve order if needed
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

        // 2. Process Usage Batches
        if !queue.usage_batches.is_empty() {
            let mut successful_indices = Vec::new();
            let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
            for (i, batch) in queue.usage_batches.iter().enumerate() {
                let mut batch_success = true;
                for app in &batch.app_usage {
                    if state.supabase.upsert_app_usage_rpc(&token, member_id, app.project_id, &app.app_name, app.time_spent_seconds, app.sessions_added, &batch.recorded_at).await.is_err() {
                        batch_success = false;
                        break;
                    }
                }
                if batch_success {
                    for url in &batch.url_usage {
                        if state.supabase.upsert_url_usage_rpc(&token, member_id, url.project_id, &url.domain, &url.title, &url.url, url.time_spent_seconds, &batch.recorded_at).await.is_err() {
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

        // 3. Process Screenshots
        if !queue.screenshots.is_empty() {
            let mut successful_indices = Vec::new();
            for (i, shot) in queue.screenshots.iter().enumerate() {
                match state.supabase.upload_screenshot(&token, shot.metadata.organization_member_id, shot.data.clone()).await {
                    Ok(url) => {
                        let mut meta = shot.metadata.clone();
                        meta.full_url = url.clone();
                        meta.thumb_url = url;
                        if state.supabase.register_screenshot(&token, meta).await.is_ok() {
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
    let mut backoff_seconds = 60;

    loop {
        tokio::time::sleep(std::time::Duration::from_secs(backoff_seconds)).await;
        let now_local = chrono::Local::now();

        if let Some(_pm) = state.persistence.lock().await.as_ref() {
            let last_stored = _pm.load_state();
            if let Some(ls) = last_stored {
                let today = now_local.format("%Y-%m-%d").to_string();
                if ls.last_update_date != today {
                    log_event(&format!("Midnight detected ({} -> {}). Resetting timer.", ls.last_update_date, today));
                    state.timer_seconds.store(0, std::sync::atomic::Ordering::SeqCst);
                    // Reset slot tracking so next day starts fresh
                    state.slot_seconds_sent.lock().unwrap().clear();
                    save_local_timer_state(&state).await;
                }
            }
        }
        perform_sync(&state, &counter, &handle).await;

        let is_clean = {
            let mut empty = true;
            if let Some(pm) = state.persistence.lock().await.as_ref() {
                let q = pm.load_queue();
                if !q.screenshots.is_empty() || !q.activities.is_empty() || !q.usage_batches.is_empty() {
                    empty = false;
                }
            }
            empty
        };
        
        if !state.supabase.is_network_available() || !is_clean {
            backoff_seconds = (backoff_seconds * 2).min(480);
            log_event(&format!("Sync issues detected. Increasing backoff to {} seconds", backoff_seconds));
        } else {
            if backoff_seconds > 60 {
                log_event("Connection stable. Resetting sync interval to 60s.");
            }
            backoff_seconds = 60;
        }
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
    
    // IDEMPOTENCY: Compute net-new seconds for this specific time slot.
    // If this slot was already partially sent (e.g. after a retry), only send the new increment.
    let net_delta = {
        let mut map = state.slot_seconds_sent.lock().unwrap();
        let already_sent = *map.get(&ten_min_slot).unwrap_or(&0);
        let new_total = already_sent + raw_delta;
        // Cap at 600 seconds (max possible in a 10-minute slot)
        let capped_total = new_total.min(600);
        let net_new = capped_total - already_sent;
        map.insert(ten_min_slot.clone(), capped_total);
        net_new.max(0) // never send negative
    };

    // Update global daily timer by raw_delta (local counter is always accurate)
    state.timer_seconds.fetch_add(raw_delta, std::sync::atomic::Ordering::SeqCst);
    let delta = net_delta;
    
    log_event(&format!("Sync Slot: {} | Delta: {}s | Raw: {}s | NewTotal: {}s", ten_min_slot, delta, raw_delta, net_delta));
    
    // Safety: ensure we updated last_sync timestamp even if delta is from counter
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

    // We NO LONGER fetch_add(delta) locally here.
    // Instead, we trust the server to do the addition, 
    // and we fetch the new total in perform_sync_with_context 
    // to snap our local timer_seconds to the server's truth.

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
        
        // 1. Sync Activity
        if delta > 0 || keys > 0 || clicks > 0 {
            if let Err(e) = state.supabase.upsert_activity_rpc(token, member_id, p_opt, &ten_min_slot, delta, send_kb, send_mouse, keys, clicks).await {
                log_event(&format!("Activity sync failed, will save offline: {}", e));
                any_error = true;
            }
        }
        
        // 2. Sync App Usage
        let mut failed_apps = Vec::new();
        for app in app_records.clone() {
            if let Err(e) = state.supabase.upsert_app_usage_rpc(token, member_id, p_opt, &app.app_name, app.time_spent_seconds, app.sessions_added, &iso_recorded).await {
                 log_event(&format!("App usage sync failed for {}: {}", app.app_name, e));
                 failed_apps.push(app);
                 any_error = true;
            }
        }
        
        // 3. Sync URL Usage
        let mut failed_urls = Vec::new();
        for url in url_records.clone() {
            if let Err(e) = state.supabase.upsert_url_usage_rpc(token, member_id, p_opt, &url.domain, &url.title, &url.url, url.time_spent_seconds, &iso_recorded).await {
                log_event(&format!("URL usage sync failed for {}: {}", url.domain, e));
                failed_urls.push(url);
                any_error = true;
            }
        }
        
        if !any_error {
            // Success! We can even flush the queue here if we want, but it's handled in perform_sync
            return;
        }
        
        // If there were any errors, we save the FAILED parts back to offline queue
        if let Some(pm) = state.persistence.lock().await.as_ref() {
            if any_error {
                // If activity failed, add it back
                pm.add_activity(ActivityRecord {
                    id: None,
                    organization_member_id: member_id,
                    project_id: p_opt,
                    activity_date: date_str.clone(),
                    time_slot: ten_min_slot.clone(), // FIX: use 10-min slot, not hour-pinned
                    starts_at: iso_recorded.clone(),
                    keyboard_seconds: kb_secs,
                    mouse_seconds: mouse_secs,
                    active_seconds: delta,
                    tracked_seconds: delta,
                    duration_seconds: delta,
                    client_type: "desktop".to_string(),
                });
                // If usage failed, add them back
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
    
    // Threshold changed from 120s (2m) to 1200s (20m)
    if idle_secs >= 1200 {
        let is_open = state.is_idle_dialog_open.load(std::sync::atomic::Ordering::SeqCst);
        let idle_mins = idle_secs / 60;
        
        // Always emit or emit update if already open
        use tauri::Emitter;
        if !is_open {
            state.is_idle_dialog_open.store(true, std::sync::atomic::Ordering::SeqCst);
            // FIX: Snapshot idle_secs NOW so clicking Discard later can read a stable value
            state.saved_idle_seconds.store(idle_secs, std::sync::atomic::Ordering::SeqCst);
            let _ = handle.emit("show-idle-prompt", idle_mins);
        } else {
            // Send update to frontend to increment minutes in the modal
            // FIX: Also update saved snapshot so Discard always uses the latest value
            state.saved_idle_seconds.store(idle_secs, std::sync::atomic::Ordering::SeqCst);
            let _ = handle.emit("update-idle-time", idle_mins);
        }
    }

    // FIX: Scope Token & User ID super pendek agar tidak mengunci loop sync
    let token = match get_valid_token_or_refresh(state).await {
        Ok(t) => t,
        Err(e) => {
            log_event(&format!("Background sync failed to get valid token: {}", e));
            return;
        }
    };
    let user_id = {
        let guard = state.user_id.lock().await;
        match guard.as_ref() {
            Some(uid) => uid.clone(),
            None => return,
        }
    };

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

    // 1. Sync metrics to server (Delta sync)
    if is_tracking || counter.keys_count.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        sync_internal(state, counter, &token, member_id, p_opt, now_utc, &user_id).await;
    }

    // 2. Snap to Server (Reverse sync) - ensures desktop matches web
    if state.supabase.is_network_available() {
        // STEP A: Flush old offline data FIRST so the server has everything before we read
        flush_offline_queue(state.clone(), token.to_string()).await;

        // STEP B: Now read the settled, authoritative total from the server
        let org_id = state.organization_id.load(std::sync::atomic::Ordering::SeqCst);
        let server_total = if let Some(pid) = p_opt {
            state.supabase.get_project_stats(&token, member_id, pid).await.ok()
        } else if org_id != 0 {
            state.supabase.get_org_stats(&token, member_id, org_id).await.ok()
        } else {
            None
        };

        if let Some(total) = server_total {
            let current = state.timer_seconds.load(std::sync::atomic::Ordering::SeqCst);
            
            let queue_is_empty = {
                let p_lock = state.persistence.lock().await;
                if let Some(pm) = p_lock.as_ref() {
                    let q = pm.load_queue();
                    q.screenshots.is_empty() && q.activities.is_empty() && q.usage_batches.is_empty()
                } else {
                    true
                }
            };

            // Safe Snapping Logic:
            // If tracking is active OR we have unsynced queue items, only snap if server has a GREATER total.
            // If tracking is paused AND queue is clean, we snap unconditionally (so web dashboard deletions sync).
            if is_tracking || !queue_is_empty {
                if total > current {
                    state.timer_seconds.store(total, std::sync::atomic::Ordering::SeqCst);
                    save_local_timer_state(state).await;
                    log_event(&format!("Timer snapped to larger server total: {}s (was {}s)", total, current));
                }
            } else {
                if total != current {
                    state.timer_seconds.store(total, std::sync::atomic::Ordering::SeqCst);
                    save_local_timer_state(state).await;
                    log_event(&format!("Timer snapped to authoritative server total: {}s (was {}s)", total, current));
                }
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
        // FIX FATAL: Mengambil clone token dengan instant scope, lock langsung di-drop!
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
                
                // FIX: Cache settings to avoid 3600 API calls per hour.
                // Fetch settings once per 10-minute block or when org changes.
                if current_block_start != Some(block_start) || cached_settings.is_none() {
                    if let Ok(settings) = state.supabase.get_screenshot_settings(&token, member_id, org_id).await {
                        cached_settings = Some(settings.clone());
                        if settings.is_enabled {
                            current_block_start = Some(block_start);
                            pending_shots.clear();
                            
                            if settings.frequency_seconds > 0 {
                                let count = 600 / settings.frequency_seconds;
                                let mut schedule_count = 0;
                                let block_end = block_start + chrono::Duration::seconds(600);
                                
                                for i in 0..count {
                                    let min_off = i * settings.frequency_seconds;
                                    let max_off = (i + 1) * settings.frequency_seconds;
                                    let margin = if max_off - min_off > 120 { 60 } else { 0 };
                                    let safe_min = min_off + margin;
                                    let safe_max = max_off - margin;
                                    let interval_range = (safe_max - safe_min).max(1);
                                    let rand_off = safe_min + (rand::random::<i32>().abs() % interval_range);
                                    
                                    let shot_time = block_start + chrono::Duration::seconds(rand_off as i64);
                                    if shot_time > now {
                                        pending_shots.push(shot_time);
                                        schedule_count += 1;
                                    }
                                }
                                
                                if schedule_count < count && now < block_end {
                                    let remaining_secs = (block_end - now).num_seconds();
                                    if remaining_secs > 10 {
                                        let max_delay = 20.min(remaining_secs as i32 - 5).max(2);
                                        let force_delay = 5 + (rand::random::<i32>().abs() % max_delay);
                                        let force_time = now + chrono::Duration::seconds(force_delay as i64);
                                        pending_shots.push(force_time);
                                    } else {
                                        pending_shots.push(now + chrono::Duration::seconds(1));
                                    }
                                    log_event("Timer started late in block. Added an Instant Force Shot.");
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
                                if let Ok(all_data) = crate::screenshot::capture_and_process(settings.blur_screenshots) {
                                    for (i, data) in all_data.into_iter().enumerate() {
                                        match state.supabase.upload_screenshot(&token, member_id, data.clone()).await {
                                            Ok(_public_url) => {
                                                log_event(&format!("Screenshot {} uploaded to storage.", i+1));
                                                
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
                                                };
                                                let _ = state.supabase.register_screenshot(&token, ss_record).await;
                                                log_event(&format!("Screenshot {} uploaded and registered.", i+1));
                                            },
                                            Err(e) => {
                                                log_event(&format!("Screenshot {} upload failed, caching offline: {}", i+1, e));
                                                if let Some(pm) = state.persistence.lock().await.as_ref() {
                                                    let project_id_val = state.project_id.load(std::sync::atomic::Ordering::SeqCst);
                                                    let p_opt = if project_id_val != 0 { Some(project_id_val) } else { None };
                                                    let task_id_val = state.task_id.load(std::sync::atomic::Ordering::SeqCst);
                                                    let t_opt = if task_id_val != 0 { Some(task_id_val) } else { None };
                                                    
                                                    let now_utc = chrono::Utc::now();
                                                    let slot_minute = (now_utc.minute() / 10) * 10;
                                                    let slot_str = now_utc.with_minute(slot_minute).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap().to_rfc3339();

                                                    let offline_shot = crate::persistence::OfflineScreenshot {
                                                        base_name: format!("offline_ss_{}_{}.jpg", member_id, now_utc.timestamp()),
                                                        data: data.clone(),
                                                        metadata: crate::models::ScreenshotRecord {
                                                            id: None,
                                                            organization_member_id: member_id,
                                                            project_id: p_opt,
                                                            task_id: t_opt,
                                                            activity_id: None,
                                                            screenshot_date: now_utc.format("%Y-%m-%d").to_string(),
                                                            time_slot: slot_str,
                                                            recorded_at: now_utc.to_rfc3339(),
                                                            full_url: String::new(),
                                                            thumb_url: String::new(),
                                                            screen_number: i as i32 + 1,
                                                        },
                                                    };
                                                    pm.add_screenshot(offline_shot);
                                                }
                                            }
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
        saved_idle_seconds: std::sync::atomic::AtomicI32::new(0),
        minimize_to_tray: std::sync::atomic::AtomicBool::new(true),
        slot_seconds_sent: std::sync::Mutex::new(std::collections::HashMap::new()),
        tracker_manager: std::sync::Mutex::new(None),
    });

    let counter = Arc::new(ActivityCounter::new());

    start_tracking(counter.clone(), extension_state.clone(), app_state.clone());
    start_server(extension_state.clone());

    let gitlab_token = std::env::var("GITLAB_TOKEN").unwrap_or_default();

    let app_state_setup = app_state.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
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
            init_logger(app.handle());
            app_state_setup.minimize_to_tray.store(true, std::sync::atomic::Ordering::SeqCst);
            // Start background heartbeat INSIDE setup (inside Tokio runtime)
            supabase_client.clone().start_heartbeat();

            let pm = PersistenceManager::new(app.handle());
            if let Some(ls) = pm.load_state() {
                use tauri_plugin_autostart::ManagerExt;
                let autostart_manager = app.handle().autolaunch();
                let is_enabled = autostart_manager.is_enabled().unwrap_or(false);
                if ls.launch_on_startup && !is_enabled {
                    let _ = autostart_manager.enable();
                } else if !ls.launch_on_startup && is_enabled {
                    let _ = autostart_manager.disable();
                }
            } else {
                use tauri_plugin_autostart::ManagerExt;
                let autostart_manager = app.handle().autolaunch();
                let _ = autostart_manager.enable();
            }

            {
                let mut p_lock = app_state_setup.persistence.blocking_lock();
                *p_lock = Some(pm);
            }

            let sync_state = app_state_setup.clone();
            let sync_counter = counter.clone();
            let sync_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                start_sync_loop(sync_state, sync_counter, sync_handle).await;
            });

            let ss_state = app_state_setup.clone();
            tauri::async_runtime::spawn(async move {
                start_screenshot_loop(ss_state).await;
            });

            let args: Vec<String> = std::env::args().collect();
            let is_autostart = args.iter().any(|arg| arg == "--minimized");
            let start_minimized = if is_autostart {
                let pm2 = PersistenceManager::new(app.handle());
                pm2.load_state().map(|s| s.start_minimized).unwrap_or(false)
            } else {
                false
            };

            let window = app.get_webview_window("main")
                .expect("CRITICAL: Main window label 'main' not found in config.");

            if start_minimized {
                let _ = window.hide();
                log_event("Application started minimized to tray.");
            } else {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
                log_event("Application window shown at startup.");
            }
             let window_clone = window.clone();
            let app_state_close = app_state_setup.clone();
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
                        let app_state_inner = app_state_close.clone();
                        tauri::async_runtime::spawn(async move {
                            use tauri_plugin_dialog::DialogExt;
                            window_inner.dialog().message("Apakah Anda yakin ingin keluar dari Absensi Tracker?")
                                .title("Konfirmasi Keluar")
                                .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom("Ya".to_string(), "Tidak".to_string()))
                                .show(move |confirmed| {
                                    if confirmed {
                                        tauri::async_runtime::block_on(save_local_timer_state(&app_state_inner));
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
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "quit" => {
                        log_event("Application quitting via tray menu...");
                        let state = app.state::<Arc<AppState>>();
                        tauri::async_runtime::block_on(save_local_timer_state(&state));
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
            delete_task,
            get_session_type,
            get_diagnostics,
            get_last_selected,
            get_minimize_to_tray,
            set_last_selected,
            get_start_minimized,
            set_start_minimized,
            get_launch_on_startup,
            set_launch_on_startup
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    let app_state_exit = app_state;
    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            log_event("Exit requested. Saving timer state...");
            tauri::async_runtime::block_on(save_local_timer_state(&app_state_exit));
        }
    });
}