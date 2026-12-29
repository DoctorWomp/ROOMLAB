// RoomLab desktop entry point. Hides the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use std::sync::Arc;
use std::time::Duration;

use roomlab_core::runner::MAX_PARALLEL;
use roomlab_core::scheduler::Lane;
use roomlab_core::settings::DataPaths;
use roomlab_core::Engine;
use tauri::{Emitter, Manager};

pub struct AppState {
    pub engine: Arc<Engine>,
    pub wake: Arc<tokio::sync::Notify>,
    pub last_health: std::sync::Mutex<Option<roomlab_core::contracts::ProviderHealth>>,
    /// The test that is running now, if any.
    pub bench: std::sync::Mutex<Option<LiveTest>>,
}

#[derive(Clone)]
pub struct LiveTest {
    pub id: String,
    pub stop: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(windows)]
fn fatal_box(msg: &str) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }
    let w = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (t, c) = (w(msg), w("RoomLab"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10);
    }
}
#[cfg(not(windows))]
fn fatal_box(msg: &str) {
    eprintln!("{msg}");
}

fn main() {
    // T63: clear failure route when the WebView2 runtime is missing.
    if let Err(e) = tauri::webview_version() {
        fatal_box(&format!(
            "RoomLab needs the Microsoft Edge WebView2 Runtime, which was not found ({e}).\n\nInstall the Evergreen WebView2 Runtime from Microsoft (https://developer.microsoft.com/microsoft-edge/webview2/) and start RoomLab again."
        ));
        std::process::exit(2);
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| std::path::PathBuf::from("."));
    let override_dir = std::env::var_os("ROOMLAB_DATA_DIR").map(std::path::PathBuf::from);
    let paths = match DataPaths::resolve(&exe_dir, override_dir) {
        Ok(p) => p,
        Err(e) => {
            fatal_box(&format!("RoomLab could not create a writable data folder: {e}\n\nTry moving the RoomLab folder somewhere you can write to (e.g. Documents)."));
            std::process::exit(3);
        }
    };
    let engine = match Engine::open(paths.clone()) {
        Ok(e) => Arc::new(e),
        Err(e) => {
            fatal_box(&format!(
                "RoomLab could not open its database at {}:\n{e}\n\nIf the file is damaged, move it aside (a backup is kept next to it during upgrades) and start again.",
                paths.db_file.display()
            ));
            std::process::exit(4);
        }
    };
    // For the app's own tests: a pretend web on this computer, so they need no internet.
    if let Some(port) = std::env::var("ROOMLAB_WEB_TEST_PORT").ok().and_then(|p| p.parse().ok()) {
        engine.pretend_web(port);
    }
    roomlab_core::redact::log_line(&paths.logs, &[], &format!("RoomLab {} starting; data={}", roomlab_core::contracts::APP_VERSION, paths.data.display()));
    let state = AppState { engine: engine.clone(), wake: Arc::new(tokio::sync::Notify::new()), last_health: Default::default(), bench: Default::default() };
    let wake = state.wake.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(move |app| {
            let handle = app.handle().clone();
            let engine = engine.clone();
            let wake = wake.clone();
            // Off the UI thread. One worker for scripted agents, which are paced for reading, and one per
            // reply the model may write at the same time. Workers beyond the setting stay idle.
            for worker in 0..=MAX_PARALLEL {
                tauri::async_runtime::spawn(work(handle.clone(), engine.clone(), wake.clone(), worker.checked_sub(1)));
            }
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            fatal_box(&format!("RoomLab failed to start its window: {e}"));
            std::process::exit(5);
        });

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            // Kill only the llama-server this app started (if any). External servers are untouched.
            let st = handle.state::<AppState>();
            let engine = st.engine.clone();
            tauri::async_runtime::block_on(async move {
                if let Some(mut m) = engine.managed.lock().await.take() {
                    m.stop().await;
                }
            });
            match st.engine.save_to_main_file() {
                Ok(()) => roomlab_core::redact::log_line(&st.engine.paths.logs, &[], "RoomLab exited cleanly"),
                Err(e) => roomlab_core::redact::log_line(&st.engine.paths.logs, &[], &format!("RoomLab exited; keep roomlab.sqlite-wal with the database: {e}")),
            }
        }
    });
}

/// `model_worker` is None for the scripted worker.
async fn work(handle: tauri::AppHandle, engine: Arc<Engine>, wake: Arc<tokio::sync::Notify>, model_worker: Option<u32>) {
    let mut last_look = std::time::Instant::now();
    loop {
        let Some(run) = engine.settings().active_run_id.clone() else {
            let _ = tokio::time::timeout(Duration::from_millis(500), wake.notified()).await;
            continue;
        };
        let (h2, e2) = (handle.clone(), engine.clone());
        let mut sink = move |d: roomlab_core::runner::DraftUpdate| {
            // Participant view must not glimpse private replies meant for someone else, or what is said elsewhere in a story.
            if !d.may_be_watched(e2.view_role()) {
                return;
            }
            let _ = h2.emit("roomlab://draft", d);
        };
        let done = match model_worker {
            None => engine.process(&run, Lane::Scripted, &mut sink).await,
            Some(n) => engine.process_model(n, &run, &mut sink).await,
        };
        match done {
            Ok(Some(report)) => {
                let _ = handle.emit("roomlab://changed", serde_json::json!({"run_id": run, "reason": "job", "report": report}));
                // This turn may have given the other workers something to do.
                wake.notify_waiters();
                if model_worker.is_none() {
                    // Pace scripted turns so humans can follow the chat.
                    tokio::time::sleep(Duration::from_millis(engine.settings().demo_turn_delay_ms.min(5000))).await;
                }
            }
            Ok(None) => {
                if model_worker.is_none() && last_look.elapsed() > Duration::from_secs(5) {
                    last_look = std::time::Instant::now();
                    match engine.offer_opener(&run, roomlab_core::ids::now_ms()) {
                        Ok(true) => wake.notify_waiters(),
                        Ok(false) => {}
                        Err(e) => roomlab_core::redact::log_line(&engine.paths.logs, &engine.secret_values(), &format!("opener: {e}")),
                    }
                }
                let _ = tokio::time::timeout(Duration::from_millis(400), wake.notified()).await;
            }
            Err(e) => {
                roomlab_core::redact::log_line(&engine.paths.logs, &engine.secret_values(), &format!("runner error: {e}"));
                let _ = handle.emit("roomlab://error", e.to_string());
                tokio::time::sleep(Duration::from_millis(1000)).await;
            }
        }
    }
}
