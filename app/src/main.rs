// No console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod mix;
mod store;

use b3rmix_engine::cables::{self, CableError, Cables};
use b3rmix_engine::engine::{list_devices, put_volumes_back, running_copies, DeviceList, Meters};
use b3rmix_engine::model::Action;
use mix::{Mix, View};
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

/// How often to look for unplugged devices and save changes.
const CHECK: Duration = Duration::from_millis(500);
/// Holds the volumes apps had before b3r Mix, for as long as it changes them.
const VOLUMES: &str = "volumes.json";
/// The folder for both files, which Tauri names after the app.
const IDENTIFIER: &str = "com.b3r.mix";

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

#[tauri::command(async)]
fn cables() -> Cables {
    cables::state()
}

/// Makes b3r Mix's own cables, after Windows asked for permission, and uses them.
#[tauri::command(async)]
fn add_cables(shared: State<Shared>) -> Result<View, String> {
    let defaults = cables::defaults();
    cables::as_administrator(ADD_CABLES).map_err(CableError::text)?;
    let mut mix = shared.lock();
    mix.use_cables();
    cables::give_defaults_back(defaults, mix.devices());
    Ok(mix.view())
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

/// Jobs that need another run of this program, either with administrator rights or
/// while it is being uninstalled. They show no window and end with 0 if they worked.
const ADD_CABLES: &str = "--add-cables";
const REMOVE_CABLES: &str = "--remove-cables";
const PUT_VOLUMES_BACK: &str = "--put-volumes-back";

fn job(name: &str) -> Option<i32> {
    let code = |result: Result<(), CableError>| result.map_or_else(CableError::code, |()| 0);
    match name {
        ADD_CABLES => Some(code(cables::create())),
        REMOVE_CABLES => Some(code(cables::remove())),
        PUT_VOLUMES_BACK => {
            close_window();
            if let Some(folder) = std::env::var_os("APPDATA") {
                put_volumes_back(Path::new(&folder).join(IDENTIFIER).join(VOLUMES));
            }
            Some(0)
        }
        _ => None,
    }
}

/// Closes b3r Mix if it's open, in the way that lets it tidy up.
fn close_window() {
    let mut kill = Command::new("taskkill");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000); // no console window
    let _ = kill.args(["/IM", "b3r-mix.exe"]).status();
    let start = Instant::now();
    while running_copies() > 1 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    if let Some(code) = std::env::args().nth(1).and_then(|name| job(&name)) {
        std::process::exit(code);
    }
    tauri::Builder::default()
        // Two copies would play everything twice, so a second one shows the first.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            load,
            act,
            pause_hotkeys,
            meters,
            devices,
            cables,
            add_cables
        ])
        .setup(|app| {
            let folder = app.path().app_config_dir()?;
            app.manage(Shared(Mutex::new(Mix::start(folder.join("settings.json"), folder.join(VOLUMES)))));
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
