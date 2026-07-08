use crate::AppState;
use crate::logging::log_event;
use std::sync::Arc;
use crate::db::repositories::{activity, usage, screenshot};

pub async fn flush_offline_queue(state: Arc<AppState>, token: String) -> bool {
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        if let Ok(conn) = pm.db.pool.get() {
            let mut activities_flushed = 0;
            let mut usages_flushed = 0;
            let mut screenshots_flushed = 0;

            // 1. Process Activities (Batch of 50)
            if let Ok(rows) = activity::get_pending_batch(&conn, 50) {
                if !rows.is_empty() {
                    let uuids: Vec<String> = rows.iter().map(|r| r.uuid.clone()).collect();
                    let _ = activity::mark_uploading(&conn, &uuids);
                    
                    for r in rows {
                        let act = r.record;
                        match state.supabase.upsert_activity_rpc(
                            &token, act.organization_member_id, act.project_id, &act.time_slot, 
                            act.duration_seconds, act.keyboard_seconds, act.mouse_seconds, 
                            r.keys_count, r.clicks_count
                        ).await {
                            Ok(_) => {
                                let _ = activity::mark_synced(&conn, &[r.uuid]);
                                activities_flushed += 1;
                            }
                            Err(e) => {
                                let is_fatal = e.contains("401") || e.contains("403") || e.contains("404");
                                let _ = activity::record_failure(&conn, &[r.uuid], &e, is_fatal);
                            }
                        }
                    }
                }
            }

            // 2. Process Usage (Batch of 50)
            if let Ok(rows) = usage::get_pending_batch(&conn, 50) {
                if !rows.is_empty() {
                    let uuids: Vec<String> = rows.iter().map(|r| r.uuid.clone()).collect();
                    let _ = usage::mark_uploading_synced_failure(&conn, &uuids, "uploading", None, false);
                    
                    let member_id = state.member_id.load(std::sync::atomic::Ordering::SeqCst);
                    
                    for r in rows {
                        let success = match r.record {
                            usage::OfflineUsageRecord::App(app) => {
                                state.supabase.upsert_app_usage_rpc(
                                    &token, member_id, app.project_id, &app.app_name, 
                                    app.time_spent_seconds, app.sessions_added, &app.usage_date
                                ).await
                            }
                            usage::OfflineUsageRecord::Url(url) => {
                                state.supabase.upsert_url_usage_rpc(
                                    &token, member_id, url.project_id, &url.domain, 
                                    &url.title, &url.url, url.time_spent_seconds, &url.usage_date
                                ).await
                            }
                        };
                        
                        match success {
                            Ok(_) => {
                                let _ = usage::mark_uploading_synced_failure(&conn, &[r.uuid], "synced", None, false);
                                usages_flushed += 1;
                            }
                            Err(e) => {
                                let is_fatal = e.contains("401") || e.contains("403");
                                let _ = usage::mark_uploading_synced_failure(&conn, &[r.uuid], "failed", Some(&e), is_fatal);
                            }
                        }
                    }
                }
            }

            // 3. Process Screenshots (Batch of 20 - limit lower for BLOB payloads = ~2-5 MB)
            if let Ok(rows) = screenshot::get_pending_metadata(&conn, 20) {
                if !rows.is_empty() {
                    for meta in rows {
                        // Dynamically retrieve BLOB only when about to upload it!
                        if let Ok(blob_data) = screenshot::get_blob_and_mark_uploading(&conn, &meta.uuid) {
                            let mut upload_success = false;
                            let mut err_msg = String::new();
                            
                            match state.supabase.upload_screenshot(&token, meta.record.organization_member_id, blob_data).await {
                                Ok(url) => {
                                    let mut rec = meta.record.clone();
                                    rec.full_url = url.clone();
                                    rec.thumb_url = url;
                                    
                                    if let Err(e) = state.supabase.register_screenshot(&token, rec).await {
                                        err_msg = format!("DB Registration fail: {}", e);
                                    } else {
                                        upload_success = true;
                                    }
                                }
                                Err(e) => {
                                    err_msg = format!("Upload fail: {}", e);
                                }
                            }
                            
                            if upload_success {
                                let _ = screenshot::update_status(&conn, &meta.uuid, "synced", None, false);
                                screenshots_flushed += 1;
                            } else {
                                let is_fatal = err_msg.contains("401") || err_msg.contains("403");
                                let _ = screenshot::update_status(&conn, &meta.uuid, "failed", Some(&err_msg), is_fatal);
                            }
                        }
                    }
                }
            }
            
            if activities_flushed > 0 || usages_flushed > 0 || screenshots_flushed > 0 {
                log_event(&format!(
                    "Flushed batch: {} activities, {} usages, {} screenshots.",
                    activities_flushed, usages_flushed, screenshots_flushed
                ));
                return true;
            }
        }
    }
    
    false
}
