mod db;
mod logging;
mod models;
mod screenshot;
mod server;
mod supabase;
mod tracking;
mod tracker;
mod persistence;
mod crypto;

pub mod startup;
pub mod session;
pub mod sync;
pub mod notifications;

use crate::logging::{get_recent_logs, log_event, init_logger};
use crate::server::{start_server, ExtensionState};
use crate::supabase::{AppState, SupabaseClient};
use crate::tracking::{start_tracking, ActivityCounter};
use crate::persistence::PersistenceManager;
use crate::session::refresh::get_valid_token_or_refresh;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::{State, Manager};

#[tauri::command]
fn get_activity(counter: State<'_, Arc<ActivityCounter>>) -> serde_json::Value {
    serde_json::json!({
        "keys": counter.keys_count.load(Ordering::SeqCst),
        "clicks": counter.clicks_count.load(Ordering::SeqCst),
    })
}

#[tauri::command]
fn get_is_tracking(state: State<'_, Arc<AppState>>) -> bool {
    state.is_tracking.load(Ordering::SeqCst)
}

#[tauri::command]
fn get_timer_seconds(state: State<'_, Arc<AppState>>) -> i32 {
    state.timer_seconds.load(Ordering::SeqCst)
}

#[tauri::command]
fn get_realtime_seconds(
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>
) -> i32 {
    let saved = state.timer_seconds.load(Ordering::SeqCst);
    let running = counter.tracked_seconds_since_sync.load(Ordering::SeqCst);
    saved + running
}

#[tauri::command]
async fn take_screenshot(blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
    crate::screenshot::capture_screen(blur_factor).ok_or_else(|| "Failed to capture screen".to_string())
}

#[tauri::command]
fn get_logs() -> String {
    get_recent_logs()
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

/// Query status extension dari frontend (PreferencesModal, onboarding modal, dll).
/// Membaca langsung dari ExtensionState — tidak perlu network call ke server.
#[tauri::command]
fn check_extension_status(state: State<'_, Arc<ExtensionState>>) -> serde_json::Value {
    let tokens = state.pairing_tokens.lock().unwrap();
    let paired = !tokens.is_empty();
    let paired_count = tokens.len();
    drop(tokens);
    let (last_url, last_seen_secs_ago) = {
        let guard = state.current_url.lock().unwrap();
        if let Some(payload) = guard.as_ref() {
            let url = payload.url.clone();
            let secs_ago = payload.timestamp
                .map(|ts| (chrono::Local::now() - ts).num_seconds())
                .unwrap_or(-1);
            (Some(url), Some(secs_ago))
        } else {
            (None, None)
        }
    };

    serde_json::json!({
        "paired": paired,
        "paired_count": paired_count,
        "last_url": last_url,
        "last_seen_secs_ago": last_seen_secs_ago,
    })
}

#[tauri::command]
fn quit_app(
    handle: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    log_event("Application quitting requested by user...");
    state.is_quitting.store(true, Ordering::SeqCst);
    tauri::async_runtime::block_on(crate::sync::scheduler::save_local_timer_state(state.inner()));
    handle.exit(0);
    Ok(())
}

#[tauri::command]
fn set_active_ids(
    project_id: i64,
    task_id: i64,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    let old_member_id = state.member_id.load(Ordering::SeqCst);
    let old_project_id = state.project_id.load(Ordering::SeqCst);
    let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

    state.project_id.store(project_id, Ordering::SeqCst);
    state.task_id.store(task_id, Ordering::SeqCst);

    if state.is_tracking.load(Ordering::SeqCst) && old_member_id != 0 {
        crate::sync::scheduler::spawn_background_sync_with_context(
            state.inner().clone(), 
            counter.inner().clone(), 
            handle,
            old_member_id,
            p_opt
        );
    }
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
    // Pastikan tidak ada reset harian yang ketinggalan sebelum baca live_secs
    let did_reset = crate::sync::scheduler::check_and_reset_if_new_day(state.inner(), &handle).await;

    let previous_org_id = state.organization_id.load(Ordering::SeqCst);
    let is_same_org = previous_org_id != 0 && previous_org_id == org_id;
    let live_secs = state.timer_seconds.load(Ordering::SeqCst); // dijamin 0 kalau memang baru ganti hari

    let token = get_valid_token_or_refresh(state.inner()).await?;
    let user_id = {
        let guard = state.user_id.lock().await;
        guard.clone().ok_or("Not authenticated")?
    };

    let m_id = match member_id {
        Some(m) => m,
        None => state.supabase.get_member_id(&token, &user_id, org_id).await.unwrap_or(0),
    };
    
    let old_member_id = state.member_id.load(Ordering::SeqCst);
    let old_project_id = state.project_id.load(Ordering::SeqCst);
    let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

    state.organization_id.store(org_id, Ordering::SeqCst);
    state.member_id.store(m_id, Ordering::SeqCst);

    if state.is_tracking.load(Ordering::SeqCst) && old_member_id != 0 {
        crate::sync::scheduler::spawn_background_sync_with_context(
            state.inner().clone(), 
            counter.inner().clone(), 
            handle.clone(),
            old_member_id,
            p_opt
        );
    }

    if !is_same_org {
        counter.tracked_seconds_since_sync.store(0, Ordering::SeqCst);
    }

    let cached_secs = crate::sync::rpc::get_cached_org_seconds(&state, &user_id, org_id).await;
    if let Some(secs) = current_seconds {
        // Abaikan nilai basi dari frontend kalau baru saja ganti hari
        let effective_secs = if did_reset { 0 } else { secs };
        let final_secs = if is_same_org {
            live_secs.max(effective_secs).max(cached_secs)
        } else {
            cached_secs
        };
        state.timer_seconds.store(final_secs, Ordering::SeqCst);
    } else {
        let stats_opt = state.supabase.get_org_stats(&token, m_id, org_id).await.ok();
        let final_secs = if is_same_org {
            live_secs.max(stats_opt.unwrap_or(0)).max(cached_secs)
        } else {
            stats_opt.unwrap_or(0).max(cached_secs)
        };
        state.timer_seconds.store(final_secs, Ordering::SeqCst);
    }
    
    crate::sync::scheduler::save_local_timer_state(state.inner()).await;
    
    Ok(m_id)
}

#[tauri::command]
async fn toggle_tracking(
    enable: bool,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
    handle: tauri::AppHandle,
) -> Result<(), String> {
    if enable {
        let current_project_id = state.project_id.load(Ordering::SeqCst);
        let current_org_id = state.organization_id.load(Ordering::SeqCst);
        if current_project_id == 0 || current_org_id == 0 {
            return Err("Cannot start tracking: No organization or project selected.".into());
        }
    }

    state.is_tracking.store(enable, Ordering::SeqCst);
    counter.is_tracking.store(enable, Ordering::SeqCst);
    
    if !enable {
        let pending_delta = counter.tracked_seconds_since_sync.swap(0, Ordering::SeqCst);
        if pending_delta > 0 {
            state.timer_seconds.fetch_add(pending_delta, Ordering::SeqCst);
        }

        let old_member_id = state.member_id.load(Ordering::SeqCst);
        let old_project_id = state.project_id.load(Ordering::SeqCst);
        let p_opt = if old_project_id != 0 { Some(old_project_id) } else { None };

        crate::sync::scheduler::spawn_background_sync_with_context(
            state.inner().clone(), 
            counter.inner().clone(), 
            handle.clone(),
            old_member_id,
            p_opt
        );

        crate::sync::scheduler::save_local_timer_state(state.inner()).await;
    }

    log_event(&format!("Tracking toggled: {}", enable));
    Ok(())
}

#[tauri::command]
async fn handle_idle_result(
    result: String,
    state: State<'_, Arc<AppState>>,
    counter: State<'_, Arc<ActivityCounter>>,
) -> Result<(), String> {
    state.is_idle_dialog_open.store(false, Ordering::SeqCst);
    let pre_threshold_idle = state.saved_idle_seconds.swap(0, Ordering::SeqCst);
    let extra_idle = state.dialog_open_extra_seconds.swap(0, Ordering::SeqCst);
    let total_idle_secs = pre_threshold_idle + extra_idle;
    counter.idle_seconds.store(0, Ordering::SeqCst);

    log_event(&format!(
        "Idle result: '{}', pre-threshold: {}s, extra: {}s, total: {}s",
        result, pre_threshold_idle, extra_idle, total_idle_secs
    ));

    match result.as_str() {
        "keep" => {
            // Bagian pre-threshold sudah otomatis kehitung sebelumnya, jangan ditambah lagi.
            // Cuma bagian "extra" (selama dialog kebuka, yang di-freeze) yang perlu ditambahkan.
            state.timer_seconds.fetch_add(extra_idle, Ordering::SeqCst);
        }
        "stop" => {
            // Sama seperti "keep" (radio = keep idle time), cuma tombolnya "stop".
            state.timer_seconds.fetch_add(extra_idle, Ordering::SeqCst);
            state.is_tracking.store(false, Ordering::SeqCst);
            counter.is_tracking.store(false, Ordering::SeqCst);
        }
        "discard_resume" => {
            // Cuma bagian pre-threshold yang perlu dikurangi (yang "extra" memang belum
            // pernah ditambahkan ke timer_seconds sama sekali, jadi tidak perlu dikurangi lagi).
            let current = state.timer_seconds.load(Ordering::SeqCst);
            state.timer_seconds.store(current.saturating_sub(pre_threshold_idle), Ordering::SeqCst);

            let token = { let guard = state.auth_token.lock().await; guard.clone() };
            let member_id = state.member_id.load(Ordering::SeqCst);
            if let Some(t) = token {
                if member_id != 0 {
                    let end_time = chrono::Utc::now();
                    let start_time = end_time - chrono::Duration::seconds(total_idle_secs as i64);
                    let sb = state.supabase.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = sb.rollback_idle_time(&t, member_id, start_time, end_time).await;
                    });
                }
            }
        }
        "discard" => {
            let current = state.timer_seconds.load(Ordering::SeqCst);
            state.timer_seconds.store(current.saturating_sub(pre_threshold_idle), Ordering::SeqCst);
            state.is_tracking.store(false, Ordering::SeqCst);
            counter.is_tracking.store(false, Ordering::SeqCst);

            let token = { let guard = state.auth_token.lock().await; guard.clone() };
            let member_id = state.member_id.load(Ordering::SeqCst);
            if let Some(t) = token {
                if member_id != 0 {
                    let end_time = chrono::Utc::now();
                    let start_time = end_time - chrono::Duration::seconds(total_idle_secs as i64);
                    let sb = state.supabase.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = sb.rollback_idle_time(&t, member_id, start_time, end_time).await;
                    });
                }
            }
        }
        _ => {}
    }
    Ok(())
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

    // ExtensionState diinisialisasi kosong;
    // token dari disk di-load di setup block setelah PersistenceManager ready.
    let extension_state = Arc::new(ExtensionState::new());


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
        dialog_open_extra_seconds: std::sync::atomic::AtomicI32::new(0),
        minimize_to_tray: std::sync::atomic::AtomicBool::new(true),
        slot_seconds_sent: std::sync::Mutex::new(std::collections::HashMap::new()),
        tracker_manager: std::sync::Mutex::new(None),
        is_quitting: std::sync::atomic::AtomicBool::new(false),
        idle_threshold_seconds: std::sync::atomic::AtomicI32::new(300),
    });

    let counter = Arc::new(ActivityCounter::new());

    start_tracking(counter.clone(), extension_state.clone(), app_state.clone());
    // CATATAN: start_server() dipindah ke dalam .setup() block (lihat di bawah),
    // dipanggil SETELAH token di-load dari disk untuk menghilangkan startup race.

    let ext_state_for_setup = extension_state.clone();
    let app_state_setup = app_state.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app_state.clone())
        .manage(counter.clone())
        .manage(extension_state)
        .setup(move |app| {
            init_logger(app.handle());
            let pm = PersistenceManager::new(app.handle());
            let ls = pm.load_state().unwrap_or_else(|| {
                let default_state = crate::persistence::LocalState::default();
                pm.save_state(&default_state);
                default_state
            });

            {
                let mut user_id_lock = app_state_setup.user_id.blocking_lock();
                *user_id_lock = ls.last_user_id.clone();
                let mut token_lock = app_state_setup.auth_token.blocking_lock();
                *token_lock = ls.auth_token.clone();
            }

            use tauri_plugin_autostart::ManagerExt;
            let autostart_manager = app.handle().autolaunch();
            let is_enabled = autostart_manager.is_enabled().unwrap_or(false);
            if ls.launch_on_startup && !is_enabled {
                let _ = autostart_manager.enable();
            } else if !ls.launch_on_startup && is_enabled {
                let _ = autostart_manager.disable();
            }

            app_state_setup.minimize_to_tray.store(ls.minimize_to_tray, Ordering::SeqCst);
            supabase_client.clone().start_heartbeat();

            // --- Load pairing tokens dari disk ke ExtensionState ---
            {
                let ext_state_setup = app.state::<Arc<ExtensionState>>();

                // Load Vec<String> dari disk (empty kalau belum pernah pair atau migrasi awal)
                let saved_tokens = ls.extension_pairing_tokens.clone();
                if !saved_tokens.is_empty() {
                    // PENTING: assignment (overwrite) ini aman HANYA karena start_server()
                    // belum dipanggil saat titik ini — pairing_tokens dijamin masih kosong.
                    // Kalau start_server() dipindah ke posisi lain (sebelum baris ini),
                    // ganti menjadi pola merge untuk hindari race yang sama:
                    //   let mut tokens = ext_state_setup.pairing_tokens.lock().unwrap();
                    //   for t in &saved_tokens { if !tokens.contains(t) { tokens.push(t.clone()); } }
                    *ext_state_setup.pairing_tokens.lock().unwrap() = saved_tokens.clone();
                    log_event(&format!("[server] Loaded {} pairing token(s) from disk.", saved_tokens.len()));
                }

                // Pasang persist callback: dipanggil server.rs saat /pair atau /unpair selesai.
                // Menerima Vec<String> lengkap — bukan satu token — langsung dump ke disk.
                // Menggunakan tokio::spawn (fire-and-forget) karena callback dipanggil
                // dari thread server (bukan async), menghindari deadlock.
                let pm_arc = app.state::<Arc<ExtensionState>>();
                let app_state_for_persist = app_state_setup.clone();
                *pm_arc.persist_token_fn.lock().unwrap() = Some(Box::new(move |tokens: Vec<String>| {
                    let app_state_c = app_state_for_persist.clone();
                    let tokens_c = tokens.clone();
                    tauri::async_runtime::spawn(async move {
                        let pm_guard = app_state_c.persistence.lock().await;
                        if let Some(pm) = pm_guard.as_ref() {
                            let mut current_state = pm.load_state().unwrap_or_default();
                            current_state.extension_pairing_tokens = tokens_c;
                            pm.save_state(&current_state);
                        }
                    });
                }));
            }

            // Server start di sini — SETELAH pairing_tokens terisi dari disk di atas.
            // start_server() non-blocking: spawn thread sendiri dan langsung return.
            // Urutan ini menghilangkan jendela race antara server listen dan token populated.
            // Jika load_state() gagal (disk error) → tokens kosong → server start dengan
            // state "belum paired" (sama dengan fresh install) — server TETAP selalu start.
            start_server(ext_state_for_setup);

            {
                let mut p_lock = app_state_setup.persistence.blocking_lock();
                *p_lock = Some(pm);
            }

            let sync_state = app_state_setup.clone();
            let sync_counter = counter.clone();
            let sync_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                crate::sync::scheduler::start_sync_loop(sync_state, sync_counter, sync_handle).await;
            });

            // Loop khusus cek ganti hari, independen dari network backoff
            let midnight_state = app_state_setup.clone();
            let midnight_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                crate::sync::scheduler::start_midnight_check_loop(midnight_state, midnight_handle).await;
            });

            let ss_state = app_state_setup.clone();
            let ss_counter = counter.clone();
            tauri::async_runtime::spawn(async move {
                crate::sync::scheduler::start_screenshot_loop(ss_state, ss_counter).await;
            });

            let cleanup_state = app_state_setup.clone();
            tauri::async_runtime::spawn(async move {
                crate::sync::scheduler::start_cleanup_loop(cleanup_state).await;
            });

            let window = app.get_webview_window("main").unwrap();
            let window_clone = window.clone();
            let app_state_close = app_state_setup.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    // If quit was requested programmatically, allow close without dialog
                    if app_state_close.is_quitting.load(Ordering::SeqCst) {
                        log_event("Quitting: allowing close (is_quitting=true).");
                        return;
                    }

                    let min_to_tray = app_state_close.minimize_to_tray.load(Ordering::SeqCst);
                    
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
                                        app_state_inner.is_quitting.store(true, std::sync::atomic::Ordering::SeqCst);
                                        tauri::async_runtime::block_on(crate::sync::scheduler::save_local_timer_state(&app_state_inner));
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
            get_activity,
            get_is_tracking,
            crate::sync::rpc::clear_local_cache,
            take_screenshot,
            get_logs,
            write_log,
            toggle_tracking,
            set_active_ids,
            set_active_org,
            get_timer_seconds,
            get_realtime_seconds,
            handle_idle_result,
            quit_app,
            get_session_type,
            get_diagnostics,
            check_extension_status,
            crate::session::auth::login,
            crate::session::auth::logout,
            crate::session::refresh::get_session,
            crate::session::cache::get_minimize_to_tray,
            crate::session::cache::set_minimize_to_tray,
            crate::session::cache::get_start_minimized,
            crate::session::cache::set_start_minimized,
            crate::session::cache::get_launch_on_startup,
            crate::session::cache::set_launch_on_startup,
            crate::session::cache::get_last_selected,
            crate::session::cache::set_last_selected,
            crate::session::cache::get_cached_organizations,
            crate::session::cache::get_cached_projects,
            crate::sync::rpc::get_organizations,
            crate::sync::rpc::get_org_seconds,
            crate::sync::rpc::get_project_seconds,
            crate::sync::rpc::get_projects,
            crate::sync::rpc::get_tasks,
            crate::sync::rpc::create_task,
            crate::sync::rpc::update_task,
            crate::sync::rpc::delete_task
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    let app_state_exit = app_state;
    app.run(move |app_handle, event| {
        match event {
            tauri::RunEvent::Ready => {
                log_event("Application ready event fired. Executing startup window behavior...");
                crate::startup::StartupManager::decide_window_behavior(app_handle);
            }
            tauri::RunEvent::ExitRequested { .. } => {
                log_event("Exit requested. Saving timer state and graceful flushing...");
                tauri::async_runtime::block_on(async {
                    crate::sync::scheduler::save_local_timer_state(&app_state_exit).await;
                    log_event("Attempting final graceful flush (max 5 seconds)...");
                    if let Ok(token) = crate::session::refresh::get_valid_token_or_refresh(&app_state_exit).await {
                       let _ = tokio::time::timeout(
                           std::time::Duration::from_secs(5), 
                           crate::sync::queue::flush_offline_queue(app_state_exit.clone(), token)
                       ).await;
                    }
                    log_event("Graceful shutdown sequence complete.");
                });
            }
            _ => {}
        }
    });
}