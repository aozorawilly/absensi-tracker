use crate::AppState;
use crate::logging::log_event;
use crate::persistence::VaultManager;
use std::sync::Arc;
use tauri::State;

pub async fn get_valid_token_or_refresh(state: &AppState) -> Result<String, String> {
    // 1. Check in-memory token and its expiry
    let mut auth_guard = state.auth_token.lock().await;
    
    // Read VaultManager instead of LocalState
    let (refresh_token, expires_at) = {
        let r = VaultManager::get_token("refresh_token").ok();
        let e = VaultManager::get_token("token_expires_at")
            .ok()
            .and_then(|s| s.parse::<i64>().ok());
        (r, e)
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
        if let Ok(tok) = VaultManager::get_token("auth_token") {
            *auth_guard = Some(tok.clone());
            return Ok(tok);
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
                    
                    // Save sensitive tokens to Vault
                    let _ = VaultManager::save_token("auth_token", new_access);
                    if let Some(r_token) = new_refresh {
                        let _ = VaultManager::save_token("refresh_token", r_token);
                    }
                    let _ = VaultManager::save_token("token_expires_at", &new_expires_at.to_string());
                    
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
pub async fn get_session(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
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
                    if VaultManager::get_token("auth_token").is_ok() {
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
