use crate::AppState;
use crate::logging::log_event;
use crate::models::{Organization, Project, TaskModel};
use crate::session::refresh::get_valid_token_or_refresh;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::State;

fn today_local() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub async fn get_cached_org_seconds(state: &Arc<AppState>, user_id: &str, org_id: i64) -> i32 {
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

pub async fn get_local_org_seconds(state: &Arc<AppState>, user_id: &str, org_id: i64) -> i32 {
    let cached_seconds = get_cached_org_seconds(state, user_id, org_id).await;
    let active_org_id = state.organization_id.load(Ordering::SeqCst);
    let current_seconds = if active_org_id == org_id {
        state.timer_seconds.load(Ordering::SeqCst)
    } else {
        0
    };
    std::cmp::max(cached_seconds, current_seconds)
}

#[tauri::command]
pub async fn get_organizations(state: State<'_, Arc<AppState>>) -> Result<Vec<Organization>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    match state.supabase.get_organizations(&token, &user_id).await {
        Ok(orgs) => {
            if let Some(pm) = state.persistence.lock().await.as_ref() {
                pm.save_organizations(&orgs);
            }
            Ok(orgs)
        }
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn clear_local_cache(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(pm) = state.persistence.lock().await.as_ref() {
        pm.clear_state();
        pm.clear_queue();
    }
    state.timer_seconds.store(0, Ordering::SeqCst);
    state.slot_seconds_sent.lock().unwrap().clear();
    Ok(())
}

#[tauri::command]
pub async fn get_org_seconds(
    org_id: i64, 
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>
) -> Result<i32, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let user_id_guard = state.user_id.lock().await;
        user_id_guard.clone().ok_or("Not authenticated")?
    };

    let member_id = member_id.unwrap_or_else(|| state.member_id.load(Ordering::SeqCst));
    let secs = get_org_seconds_with_local_fallback(&state, &token, &user_id, member_id, org_id).await;
    if state.organization_id.load(Ordering::SeqCst) == org_id {
        state.timer_seconds.store(secs, Ordering::SeqCst);
    }
    Ok(secs)
}

#[tauri::command]
pub async fn get_project_seconds(
    project_id: i64, 
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>
) -> Result<i32, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(Ordering::SeqCst));
    
    // Remote stats
    let remote_seconds = match state.supabase.get_project_stats(&token, member_id, project_id).await {
        Ok(v) => v,
        Err(e) => {
            crate::logging::log_event(&format!("Project stats unavailable for {}: {}", project_id, e));
            0
        }
    };
    
    // Local fallback: Try to get from persistence, otherwise use 0
    let local_seconds = {
        let mut p_lock = state.persistence.lock().await;
        if let Some(_pm) = p_lock.as_mut() {
            0
        } else {
            0
        }
    };
    
    let final_secs = std::cmp::max(remote_seconds, local_seconds);
    crate::logging::log_event(&format!("[Sync] get_project_seconds returning {} for proj {}", final_secs, project_id));
    Ok(final_secs)
}

#[tauri::command]
pub async fn get_projects(
    org_id: i64,
    member_id: Option<i64>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Project>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let member_id = member_id.unwrap_or_else(|| state.member_id.load(Ordering::SeqCst));
    match state.supabase.get_projects_for_member(&token, member_id, org_id).await {
        Ok(projects) => {
            if let Some(pm) = state.persistence.lock().await.as_ref() {
                pm.save_projects(org_id, &projects);
            }
            Ok(projects)
        }
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn get_tasks(
    project_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<TaskModel>, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let member_id = state.member_id.load(Ordering::SeqCst);
    let org_id = state.organization_id.load(Ordering::SeqCst);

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
pub async fn create_task(
    name: String,
    project_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<TaskModel, String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };
    let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
    state.supabase.create_task(&token, &name, project_id, &user_id, member_id).await
}

#[tauri::command]
pub async fn update_task(
    task_id: i64,
    name: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    state.supabase.update_task(&token, task_id, &name).await
}

#[tauri::command]
pub async fn delete_task(
    task_id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let token = get_valid_token_or_refresh(state.inner()).await?;
    state.supabase.delete_task(&token, task_id).await
}

pub async fn get_org_seconds_with_local_fallback(
    state: &Arc<AppState>,
    token: &str,
    user_id: &str,
    member_id: i64,
    org_id: i64,
) -> i32 {
    let local_seconds = get_local_org_seconds(state, user_id, org_id).await;

    match state.supabase.get_org_stats(token, member_id, org_id).await {
        Ok(remote_seconds) => remote_seconds,
        Err(err) => {
            log_event(&format!(
                "[Sync] Org stats unavailable for {}: {}. Using local cache: {}s.",
                org_id, err, local_seconds
            ));
            local_seconds
        }
    }
}
