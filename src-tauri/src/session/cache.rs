use crate::AppState;
use crate::logging::log_event;
use crate::models::{Organization, Project};
use std::sync::Arc;
use tauri::State;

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
pub async fn get_minimize_to_tray(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    Ok(state.minimize_to_tray.load(std::sync::atomic::Ordering::SeqCst))
}

#[tauri::command]
pub async fn set_minimize_to_tray(enable: bool, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.minimize_to_tray.store(enable, std::sync::atomic::Ordering::SeqCst);
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        ls.minimize_to_tray = enable;
        pm.save_state(&ls);
    }
    log_event(&format!("Minimize to tray set to: {}", enable));
    Ok(())
}

#[tauri::command]
pub async fn get_start_minimized(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            return Ok(ls.start_minimized);
        }
    }
    Ok(false)
}

#[tauri::command]
pub async fn set_start_minimized(enable: bool, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        ls.start_minimized = enable;
        pm.save_state(&ls);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_launch_on_startup(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Some(ls) = pm.load_state() {
            return Ok(ls.launch_on_startup);
        }
    }
    Ok(true)
}

#[tauri::command]
pub async fn set_launch_on_startup(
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
pub async fn get_last_selected(state: State<'_, Arc<AppState>>) -> Result<Option<LastSelectedInfo>, String> {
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
pub async fn set_last_selected(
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
pub async fn get_cached_organizations(state: State<'_, Arc<AppState>>) -> Result<Vec<Organization>, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        Ok(pm.load_organizations())
    } else {
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn get_cached_projects(org_id: i64, state: State<'_, Arc<AppState>>) -> Result<Vec<Project>, String> {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        Ok(pm.load_projects(org_id))
    } else {
        Ok(Vec::new())
    }
}
