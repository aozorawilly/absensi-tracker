use crate::AppState;
use crate::logging::log_event;
use crate::tracking::ActivityCounter;
use crate::sync::scheduler::perform_sync_with_context;
use crate::persistence::VaultManager;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn login(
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
                // ls.auth_token is skipped and won't be serialized to local_cache
                ls.last_user_id = Some(user_id.to_string());
                ls.user_email = Some(email.clone());
                ls.user_nickname = Some(nickname.to_string());
                pm.save_state(&ls);
                
                // Save sensitive tokens to Vault
                let _ = VaultManager::save_token("auth_token", token);
                if let Some(r_token) = refresh_token {
                    let _ = VaultManager::save_token("refresh_token", r_token);
                }
                let _ = VaultManager::save_token("token_expires_at", &expires_at.to_string());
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
pub async fn logout(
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
            ls.last_user_id = None;
            ls.user_email = None;
            ls.user_nickname = None;
            pm.save_state(&ls);
            
            // Delete from Vault
            let _ = VaultManager::delete_token("auth_token");
            let _ = VaultManager::delete_token("refresh_token");
            let _ = VaultManager::delete_token("token_expires_at");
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
