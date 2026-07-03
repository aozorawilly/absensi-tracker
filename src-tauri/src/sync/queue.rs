use crate::AppState;
use crate::logging::log_event;
use std::sync::Arc;

pub async fn flush_offline_queue(state: Arc<AppState>, token: String) {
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
