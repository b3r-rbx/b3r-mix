// No console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod mix;
mod store;
mod update;

use b3rmix_engine::cables::{self, CableError, Cables};
use b3rmix_engine::engine::{list_devices, put_volumes_back, running_copies, DeviceList, Meters};
use b3rmix_engine::guide::{Guide, Seen};
use b3rmix_engine::model::{Action, OutputSlot};
use mix::{Mix, View};
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use update::{News, Updater};

/// How often to look for unplugged devices and save changes.
const CHECK: Duration = Duration::from_millis(500);
/// How often to look at what other apps use.
const LOOK: Duration = Duration::from_secs(4);
/// How often to look for a new version of b3r Mix.
const LOOK_FOR_UPDATE: Duration = Duration::from_secs(6 * 60 * 60);
/// How soon to try again when that didn't work, as when the internet isn't there yet.
const TRY_AGAIN: Duration = Duration::from_secs(5 * 60);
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

/// What to choose in other apps, and what they use now.
#[tauri::command(async)]
fn guide(shared: State<Shared>) -> Result<Guide, String> {
    let seen = Seen::now()?;
    let mut mix = shared.lock();
    mix.see(seen);
    Ok(mix.guide())
}

/// Makes Windows use the headphones or the real mic for apps that don't choose one.
#[tauri::command(async)]
fn fix_default(shared: State<Shared>, playback: bool) -> Result<View, String> {
    if let Some(device) = shared.lock().best_default(playback) {
        cables::use_by_default(device, playback)?;
    }
    let seen = Seen::now()?;
    let mut mix = shared.lock();
    mix.see(seen);
    Ok(mix.view())
}

#[tauri::command(async)]
fn try_out(shared: State<Shared>, mix: OutputSlot) -> Result<(), String> {
    let seen = Seen::now()?;
    let mut shared = shared.lock();
    shared.see(seen);
    shared.try_out(mix);
    Ok(())
}

#[tauri::command(async)]
fn stop_trial(shared: State<Shared>) {
    shared.lock().stop_trial();
}

/// Opens the page on GitHub where the person makes the key for updates.
#[tauri::command]
fn open_key_page() {
    update::open_key_page();
}

/// Tries a key, and keeps it if it works.
#[tauri::command(async)]
fn use_key(shared: State<Shared>, updater: State<Updater>, pasted: String) -> Result<View, String> {
    let key = update::clean_key(&pasted).ok_or("That isn’t a key. Copy it on GitHub once more.")?;
    let news = updater.look(key);
    if let News::BadKey { reason } | News::Failed { reason } = news {
        return Err(reason);
    }
    update::key::write(key).map_err(|e| format!("Windows couldn’t keep the key: {e}"))?;
    let mut mix = shared.lock();
    mix.set_news(news);
    Ok(mix.view())
}

#[tauri::command(async)]
fn forget_key(shared: State<Shared>) -> View {
    update::key::delete();
    let mut mix = shared.lock();
    mix.set_news(News::NoKey);
    mix.view()
}

#[tauri::command(async)]
fn look_for_update(shared: State<Shared>, updater: State<Updater>) -> View {
    let news = look(&updater);
    let mut mix = shared.lock();
    mix.set_news(news);
    mix.view()
}

/// Closes b3r Mix, and the installer opens the new version.
#[tauri::command(async)]
fn update_now(app: AppHandle, updater: State<Updater>) -> Result<(), String> {
    updater.install()?;
    app.exit(0);
    Ok(())
}

fn look(updater: &Updater) -> News {
    update::key::read().map_or(News::NoKey, |key| updater.look(&key))
}

fn keep_looking_for_updates(app: AppHandle) {
    loop {
        let news = look(&app.state::<Updater>());
        let pause = if matches!(news, News::Failed { .. }) { TRY_AGAIN } else { LOOK_FOR_UPDATE };
        app.state::<Shared>().lock().set_news(news);
        std::thread::sleep(pause);
    }
}

/// Sends the current state to the window after a change it didn't make itself.
pub fn show(app: &AppHandle) {
    let view = app.state::<Shared>().lock().view();
    let _ = app.emit("view", view);
}

fn watch(app: AppHandle) {
    let mut looked = None::<Instant>;
    loop {
        std::thread::sleep(CHECK);
        let shared = app.state::<Shared>();
        let hidden = app.get_webview_window("main").is_none_or(|w| w.is_minimized().unwrap_or(false));
        if !hidden && looked.is_none_or(|at| at.elapsed() > LOOK) {
            looked = Some(Instant::now());
            if let Ok(seen) = Seen::now() {
                shared.lock().see(seen);
            }
        }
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
const FORGET_KEY: &str = "--forget-key";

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
        FORGET_KEY => {
            update::key::delete();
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
            add_cables,
            guide,
            fix_default,
            try_out,
            stop_trial,
            open_key_page,
            use_key,
            forget_key,
            look_for_update,
            update_now
        ])
        .setup(|app| {
            let folder = app.path().app_config_dir()?;
            app.manage(Shared(Mutex::new(Mix::start(folder.join("settings.json"), folder.join(VOLUMES)))));
            app.manage(Updater::new(app.path().app_local_data_dir()?.join("updates")));
            hotkeys::register(app.handle());
            for job in [watch, keep_looking_for_updates] {
                let handle = app.handle().clone();
                std::thread::spawn(move || job(handle));
            }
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
