// No console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod mix;
mod store;

use b3rmix_engine::engine::{list_devices, DeviceList, Meters};
use b3rmix_engine::model::Action;
use mix::{Mix, View};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

/// How often to look for unplugged devices and save changes.
const CHECK: Duration = Duration::from_millis(500);

pub struct Shared(Mutex<Mix>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Mix> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
fn load(shared: State<Shared>) -> View {
    shared.lock().view()
}

#[tauri::command]
fn act(app: AppHandle, shared: State<Shared>, action: Action) -> View {
    let is_hotkey = matches!(action, Action::SetHotkey { .. });
    shared.lock().apply(action);
    if is_hotkey {
        hotkeys::register(&app);
    }
    shared.lock().view()
}

/// Lets go of the shortcuts while the person presses new ones.
#[tauri::command]
fn pause_hotkeys(app: AppHandle, paused: bool) {
    if paused {
        hotkeys::release(&app);
    } else {
        hotkeys::register(&app);
    }
}

#[tauri::command]
fn meters(shared: State<Shared>) -> Meters {
    shared.lock().meters()
}

#[tauri::command(async)]
fn devices() -> Result<DeviceList, String> {
    list_devices()
}

/// Sends the current state to the window after a change it didn't make itself.
pub fn show(app: &AppHandle) {
    let view = app.state::<Shared>().lock().view();
    let _ = app.emit("view", view);
}

fn watch(app: AppHandle) {
    loop {
        std::thread::sleep(CHECK);
        let shared = app.state::<Shared>();
        let changed = shared.lock().check();
        if changed {
            show(&app);
        }
    }
}

fn main() {
    tauri::Builder::default()
        // Two copies would play everything twice, so a second one shows the first.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![load, act, pause_hotkeys, meters, devices])
        .setup(|app| {
            let file = app.path().app_config_dir()?.join("settings.json");
            app.manage(Shared(Mutex::new(Mix::start(file))));
            hotkeys::register(app.handle());
            let handle = app.handle().clone();
            std::thread::spawn(move || watch(handle));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("b3r Mix can start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Shared>().lock().finish();
            }
        });
}
