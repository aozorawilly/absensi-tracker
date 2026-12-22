use crate::AppState;
use crate::logging::log_event;
use crate::models::{AppUsageLog, UrlUsageLog, ActivityRecord};
use crate::session::refresh::get_valid_token_or_refresh;
use crate::sync::queue::flush_offline_queue;
use crate::tracking::ActivityCounter;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use chrono::Timelike;
use tauri::{AppHandle, Emitter};


pub async fn save_local_timer_state(state: &Arc<AppState>) {
    let timer_val = state.timer_seconds.load(Ordering::SeqCst);
    let org_id = state.organization_id.load(Ordering::SeqCst);
    
    let p_lock = state.persistence.lock().await;
    if let Some(pm) = p_lock.as_ref() {
        let mut ls = pm.load_state().unwrap_or_default();
        
        let user_id_guard = state.user_id.lock().await;
        if let Some(uid) = user_id_guard.as_ref() {
            ls.last_user_id = Some(uid.clone());
        }
        
        if ls.last_update_date.is_empty() {
            ls.last_update_date = chrono::Local::now().format("%Y-%m-%d").to_string();
        }
        if org_id != 0 {
            ls.org_seconds.insert(org_id, timer_val);
        }
        pm.save_state(&ls);
    }
}

pub fn spawn_background_sync_with_context(
    state: Arc<AppState>, 
    counter: Arc<ActivityCounter>, 
    handle: AppHandle,
    member_id: i64,
    project_id: Option<i64>
) {
    tauri::async_runtime::spawn(async move {
        perform_sync_with_context(&state, &counter, &handle, Some(member_id), Some(project_id)).await;
    });
}

pub async fn perform_sync(state: &Arc<AppState>, counter: &Arc<ActivityCounter>, handle: &AppHandle) {
    perform_sync_with_context(state, counter, handle, None, None).await;
}

pub async fn perform_sync_with_context(
    state: &Arc<AppState>, 
    counter: &Arc<ActivityCounter>, 
    handle: &AppHandle,
    override_member_id: Option<i64>,
    override_project_id: Option<Option<i64>>,
) {
    let now_utc = chrono::Utc::now();
    let idle_secs = counter.idle_seconds.load(Ordering::SeqCst);
    let is_tracking = state.is_tracking.load(Ordering::SeqCst);
    
    // Scoped Idle prompt trigger
    let is_open = state.is_idle_dialog_open.load(Ordering::SeqCst);

    if is_open {
        // Tampilkan TOTAL (pre-threshold + tambahan selama dialog kebuka) ke user,
        // tapi kedua komponen ini disimpan terpisah di backend untuk kalkulasi nanti.
        let pre_threshold = state.saved_idle_seconds.load(Ordering::SeqCst);
        let extra = state.dialog_open_extra_seconds.load(Ordering::SeqCst);
        let idle_mins = (pre_threshold + extra) / 60;
        let _ = handle.emit("update-idle-time", idle_mins);
    } else if is_tracking && idle_secs >= state.idle_threshold_seconds.load(Ordering::SeqCst) {
        // Pertama kali nyebrang threshold: buka dialog, seed nilai awal counter
        state.is_idle_dialog_open.store(true, Ordering::SeqCst);
        state.saved_idle_seconds.store(idle_secs, Ordering::SeqCst); // seed: durasi pre-threshold
        state.dialog_open_extra_seconds.store(0, Ordering::SeqCst);  // reset: mulai dari 0
        let idle_mins = idle_secs / 60;
        crate::notifications::dispatch_idle_alert(handle, idle_mins);
    }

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

    let member_id = match override_member_id {
        Some(m) => m,
        None => {
            let m = state.member_id.load(Ordering::SeqCst);
            if m != 0 { m } else { return; }
        }
    };

    let p_opt = match override_project_id {
        Some(p) => p,
        None => {
            let pid = state.project_id.load(Ordering::SeqCst);
            if pid != 0 { Some(pid) } else { None }
        }
    };

    // 0. Ensure active time_entry session has been synced to server (retries if initial START failed)
    if is_tracking
        && !state.active_session_synced.load(Ordering::SeqCst)
        && state.supabase.is_network_available()
    {
        let session_uuid = state.current_session_uuid.lock().await.clone();
        let start_ts = state.current_session_start_ts.load(Ordering::SeqCst);
        if !session_uuid.is_empty() && start_ts > 0 {
            let starts_at = chrono::TimeZone::timestamp_opt(&chrono::Utc, start_ts, 0)
                .single()
                .unwrap_or(now_utc);
            match state
                .supabase
                .upsert_time_entry(&token, member_id, p_opt, &session_uuid, starts_at, None, 0, 0)
                .await
            {
                Ok(()) => {
                    let active_uuid = state.current_session_uuid.lock().await;
                    if *active_uuid == session_uuid {
                        state.active_session_synced.store(true, Ordering::SeqCst);
                    }
                    log_event(&format!("[TimeEntry] Retry START upsert succeeded for session {}", session_uuid));
                }
                Err(e) => {
                    log_event(&format!("[TimeEntry] Retry START upsert failed: {}", e));
                }
            }
        }
    }

    // 1. Sync metrics to server (Delta sync)
    if is_tracking || counter.keys_count.load(Ordering::SeqCst) > 0 || counter.tracked_seconds_since_sync.load(Ordering::SeqCst) > 0 {
        sync_internal(state, counter, &token, member_id, p_opt, now_utc, &user_id).await;
    }

    // 2. Snap to Server (Reverse sync) - ensures desktop matches web
    if state.supabase.is_network_available() {
        // STEP A: Flush old offline data FIRST
        flush_offline_queue(state.clone(), token.to_string()).await;

        // STEP B: Now read the authoritative total
        let org_id = state.organization_id.load(Ordering::SeqCst);
        let server_total = if org_id != 0 {
            state.supabase.get_org_stats(&token, member_id, org_id).await.ok()
        } else {
            None
        };

        if let Some(total) = server_total {
            let current = state.timer_seconds.load(Ordering::SeqCst);
            
            let queue_is_empty = {
                let p_lock = state.persistence.lock().await;
                if let Some(pm) = p_lock.as_ref() {
                    if let Ok(conn) = pm.db.pool.get() {
                        let has_pending_act = crate::db::repositories::activity::get_pending_batch(&conn, 1)
                            .map(|rows| !rows.is_empty())
                            .unwrap_or(false);
                        let has_pending_usage = crate::db::repositories::usage::get_pending_batch(&conn, 1)
                            .map(|rows| !rows.is_empty())
                            .unwrap_or(false);
                        let has_pending_shots = crate::db::repositories::screenshot::get_pending_metadata(&conn, 1)
                            .map(|rows| !rows.is_empty())
                            .unwrap_or(false);
                        !has_pending_act && !has_pending_usage && !has_pending_shots
                    } else {
                        false
                    }
                } else {
                    true
                }
            };

            const SNAP_DOWN_TOLERANCE_SECONDS: i32 = 60;

            // Safe Snapping Logic
            if is_tracking || !queue_is_empty {
                if total > current {
                    state.timer_seconds.store(total, Ordering::SeqCst);
                    save_local_timer_state(state).await;
                    log_event(&format!("Timer snapped to larger server total: {}s (was {}s)", total, current));
                }
            } else {
                if total > current {
                    state.timer_seconds.store(total, Ordering::SeqCst);
                    save_local_timer_state(state).await;
                    log_event(&format!("Timer snapped to larger authoritative server total: {}s (was {}s)", total, current));
                } else if current.saturating_sub(total) > SNAP_DOWN_TOLERANCE_SECONDS {
                    // Cuma koreksi ke bawah kalau selisihnya signifikan (>30 detik) —
                    // selisih kecil dianggap lag pemrosesan server yang wajar, bukan bug,
                    // dan tidak boleh menimpa nilai lokal yang sudah benar.
                    state.timer_seconds.store(total, Ordering::SeqCst);
                    save_local_timer_state(state).await;
                    log_event(&format!("Timer snapped DOWN to server total (significant drift): {}s (was {}s)", total, current));
                }
            }
        }
    }
}

/// Cek apakah tanggal lokal sudah berganti sejak update terakhir. Kalau iya,
/// reset timer ke 0 dan emit event ke frontend. Return `true` kalau reset terjadi.
/// Fungsi ini idempotent dan aman dipanggil bersamaan dari berbagai tempat.
pub async fn check_and_reset_if_new_day(state: &Arc<AppState>, handle: &AppHandle) -> bool {
    let now_local = chrono::Local::now();
    let today = now_local.format("%Y-%m-%d").to_string();

    let mut should_reset = false;
    let mut needs_date_init = false;
    let mut last_date_str = String::new();

    if let Some(pm) = state.persistence.lock().await.as_ref() {
        if let Some(ls) = pm.load_state() {
            if ls.last_update_date.is_empty() {
                needs_date_init = true;
            } else if ls.last_update_date != today {
                should_reset = true;
                last_date_str = ls.last_update_date.clone();
            }
        }
    }

    if needs_date_init {
        if let Some(pm) = state.persistence.lock().await.as_ref() {
            let mut ls = pm.load_state().unwrap_or_default();
            ls.last_update_date = today.clone();
            pm.save_state(&ls);
        }
    }

    if should_reset {
        log_event(&format!("Midnight detected ({} -> {}). Resetting timer.", last_date_str, today));
        state.timer_seconds.store(0, Ordering::SeqCst);
        state.slot_seconds_sent.lock().unwrap().clear();
        save_local_timer_state(state).await;

        if let Some(pm) = state.persistence.lock().await.as_ref() {
            let mut ls = pm.load_state().unwrap_or_default();
            ls.last_update_date = today.clone();
            ls.org_seconds.clear(); // Clear cached timer values for all orgs
            pm.save_state(&ls);
        }

        // Kabari frontend secara aktif, jangan cuma nunggu di-poll
        let _ = handle.emit("midnight-reset", ());
        log_event("Emitted 'midnight-reset' event to frontend.");
    }

    should_reset
}

/// Loop khusus untuk mendeteksi pergantian hari, independen dari sync loop
/// (yang intervalnya bisa membesar karena backoff jaringan). Interval tetap
/// 30 detik supaya reset selalu terjadi mendekati real-time, terlepas dari
/// kondisi koneksi.
pub async fn start_midnight_check_loop(state: Arc<AppState>, handle: AppHandle) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        check_and_reset_if_new_day(&state, &handle).await;
    }
}

pub async fn start_sync_loop(state: Arc<AppState>, counter: Arc<ActivityCounter>, handle: AppHandle) {
    let mut backoff_seconds = 5;

    loop {
        tokio::time::sleep(std::time::Duration::from_secs(backoff_seconds)).await;

        // Gunakan helper terpusat — termasuk emit "midnight-reset" ke frontend
        check_and_reset_if_new_day(&state, &handle).await;

        perform_sync(&state, &counter, &handle).await;
        
        sync_tracking_settings(&state).await;

        let mut anything_flushed = false;
        
        if let Ok(token) = get_valid_token_or_refresh(&state).await {
            anything_flushed = flush_offline_queue(state.clone(), token).await;
        }
        
        // Adaptive Jitter Polling based on User Blueprint
        if anything_flushed {
            backoff_seconds = 5; // Fast flush
        } else {
            backoff_seconds = match backoff_seconds {
                5 => 10,
                10 => 20,
                20..=90 => 30, // Stabilize at 30s when idle
                _ => 30
            };
        }
    }
}

async fn sync_tracking_settings(state: &Arc<AppState>) {
    if !state.is_tracking.load(Ordering::SeqCst) {
        return;
    }

    if let Ok(token) = get_valid_token_or_refresh(state).await {
        let m_id = state.member_id.load(Ordering::SeqCst);
        let o_id = state.organization_id.load(Ordering::SeqCst);

        if m_id != 0 && o_id != 0 {
            if let Ok(new_settings) = state.supabase.get_tracking_settings(&token, m_id, o_id).await {
                let mut current = state.current_tracking_settings.lock().await;
                if *current != new_settings {
                    log_event(&format!("Tracking settings changed dynamically to: {:?}", new_settings));
                    *current = new_settings;
                    
                    let manager_opt = state.tracker_manager.lock().unwrap().clone();
                    if let Some(manager) = manager_opt {
                        manager.stop();
                        if let Some(ext_state) = state.ext_state.lock().await.as_ref() {
                            manager.start(ext_state.clone(), new_settings.0, new_settings.1);
                        }
                    }
                }
            }
        }
    }
}

pub async fn start_cleanup_loop(state: Arc<AppState>) {
    loop {
        // Run cleanup every 1 Hour
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        if let Some(pm) = state.persistence.lock().await.as_ref() {
            if let Ok(conn) = pm.db.pool.get() {
                let a = crate::db::repositories::activity::cleanup_synced(&conn).unwrap_or(0);
                let u = crate::db::repositories::usage::cleanup_synced(&conn).unwrap_or(0);
                let s = crate::db::repositories::screenshot::cleanup_synced(&conn).unwrap_or(0);
                
                if a > 0 || u > 0 || s > 0 {
                    log_event(&format!("Cleanup Worker: Deleted {} synced activities, {} usage, {} screenshots.", a, u, s));
                }
                
                // Incremental vacuum to shrink file
                if let Err(e) = conn.execute("PRAGMA incremental_vacuum(500)", []) {
                    log_event(&format!("Cleanup Worker Vacuum error: {}", e));
                }
            }
        }
    }
}

pub async fn start_screenshot_loop(state: Arc<AppState>, counter: Arc<ActivityCounter>) {
    let mut pending_shots: Vec<chrono::DateTime<chrono::Local>> = Vec::new();
    let mut current_block_start: Option<chrono::DateTime<chrono::Local>> = None;
    let mut cached_settings: Option<crate::models::ScreenshotSetting> = None;

    loop {
        let auth = {
            let token_guard = state.auth_token.lock().await;
            token_guard.clone()
        };

        if let Some(token) = auth {
            let is_tracking = state.is_tracking.load(Ordering::SeqCst);
            let member_id = state.member_id.load(Ordering::SeqCst);
            let org_id = state.organization_id.load(Ordering::SeqCst);

            let idle_secs = counter.idle_seconds.load(Ordering::SeqCst);
            let dialog_open = state.is_idle_dialog_open.load(Ordering::SeqCst);
            let is_currently_idle = dialog_open || idle_secs >= state.idle_threshold_seconds.load(Ordering::SeqCst);

            if !is_tracking {
                pending_shots.clear();
            }

            if is_tracking && !is_currently_idle && member_id != 0 && org_id != 0 {
                let now = chrono::Local::now();
                let block_minute = (now.minute() / 10) * 10;
                let block_start = now.with_minute(block_minute).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap();
                
                if current_block_start != Some(block_start) || cached_settings.is_none() {
                    if let Ok(settings) = state.supabase.get_screenshot_settings(&token, member_id, org_id).await {
                        cached_settings = Some(settings.clone());

                        // --- Refresh idle threshold (same 10-min cadence, no extra DB cost) ---
                        if let Ok(threshold) = state.supabase.get_idle_timeout_setting(&token, member_id, org_id).await {
                            let prev = state.idle_threshold_seconds.swap(threshold, Ordering::SeqCst);
                            if prev != threshold {
                                log_event(&format!("Idle threshold updated: {}s -> {}s", prev, threshold));
                            }
                        }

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
                                                
                                                let project_id_val = state.project_id.load(Ordering::SeqCst);
                                                let p_opt = if project_id_val != 0 { Some(project_id_val) } else { None };
                                                let task_id_val = state.task_id.load(Ordering::SeqCst);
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
                                                    let project_id_val = state.project_id.load(Ordering::SeqCst);
                                                    let p_opt = if project_id_val != 0 { Some(project_id_val) } else { None };
                                                    let task_id_val = state.task_id.load(Ordering::SeqCst);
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

    state.timer_seconds.fetch_add(raw_delta, Ordering::SeqCst);
    let delta = net_delta;
    
    log_event(&format!("Sync Slot: {} | Delta: {}s | Raw: {}s | NewTotal: {}s", ten_min_slot, delta, raw_delta, net_delta));
    
    {
        let mut last_sync = state.last_metric_sync.lock().await;
        *last_sync = now_utc;
    }

    if delta <= 0 {
        let usage = counter.app_usage.lock().unwrap();
        let urls = counter.url_usage.lock().unwrap();
        if usage.is_empty() && urls.is_empty() && counter.keys_count.load(Ordering::SeqCst) == 0 {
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

    let keys = counter.keys_count.swap(0, Ordering::SeqCst);
    log_event(&format!("[Sync] Drained {} app_records, {} url_records", app_records.len(), url_records.len()));
    let clicks = counter.clicks_count.swap(0, Ordering::SeqCst);
    let kb_secs = counter.kb_active_seconds.swap(0, Ordering::SeqCst);
    let mouse_secs = counter.mouse_active_seconds.swap(0, Ordering::SeqCst);
    let unified_active_secs = counter.combined_active_seconds.swap(0, Ordering::SeqCst);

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
