// No console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod mix;
mod problems;
mod quit;
mod sign;
mod startup;
mod store;
mod tray;
mod update;

use b3rmix_engine::cables::{self, Cable, CableError};
use b3rmix_engine::engine::{self, mic_level, put_volumes_back, running_copies, turn_down, Meters};
use b3rmix_engine::guide::Seen;
use b3rmix_engine::model::{Action, OutputSlot};
use mix::{Mix, View};
use serde::Deserialize;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindowBuilder, Window, WindowEvent};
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
/// What went wrong, for the report about a problem.
const PROBLEMS: &str = "problems.txt";
/// How the report is called on the desktop.
const REPORT: &str = "b3r Mix report.txt";
/// The folder for these files, which Tauri names after the app.
const IDENTIFIER: &str = "com.b3r.mix";

pub struct Shared(Mutex<Mix>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Mix> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Finds out what other apps, Windows and the cables are like now.
    fn look(&self) -> Result<(), String> {
        let seen = Seen::now()?;
        let unsure = self.lock().is_unsure_about_cables(&seen.list);
        let cables = unsure.then(cables::look);
        self.lock().see(seen, cables);
        self.look_at_mic();
        self.lock().set_start_blocked(startup::is_blocked());
        Ok(())
    }

    fn look_at_mic(&self) {
        let mic = self.lock().real_mic();
        let level = mic.and_then(mic_level);
        self.lock().set_mic_level(level);
    }
}

#[tauri::command]
fn load(shared: State<Shared>) -> View {
    shared.lock().view()
}

#[tauri::command]
fn act(app: AppHandle, shared: State<Shared>, action: Action) -> View {
    // The shortcuts were let go while the person pressed new ones.
    let was_paused = matches!(action, Action::SetHotkey { .. });
    let started = shared.lock().settings().background.start;
    shared.lock().apply(action);
    let start = shared.lock().settings().background.start;
    if start != started {
        start_with_windows(start);
    }
    if was_paused || shared.lock().hotkeys_changed() {
        hotkeys::register(&app);
    }
    shared.lock().view()
}

fn start_with_windows(on: bool) {
    if let Err(e) = startup::set(on) {
        problems::note(format!("Windows didn't change whether it starts b3r Mix: {e}"));
    }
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

/// Looks around right now, for somebody who just changed something outside.
#[tauri::command(async)]
fn look(shared: State<Shared>) -> Result<View, String> {
    shared.look()?;
    Ok(shared.lock().view())
}

/// The programs on this PC, by their names in the Start menu.
#[tauri::command(async)]
fn installed() -> Vec<String> {
    engine::installed()
}

/// Makes the cables that the person needs, after Windows asked for permission, and uses
/// them. Only a cable that was there before leaves another device alone.
#[tauri::command(async)]
fn add_cables(shared: State<Shared>) -> Result<View, String> {
    let settings = shared.lock().settings().clone();
    let needed = Cable::needed(&settings);
    let names: Vec<&str> = needed.iter().map(|cable| cable.id()).collect();
    let is_mine = |cable: &Cable| cable.fits(&settings) || cables::find(*cable).is_none();
    let mine: Vec<Cable> = needed.iter().copied().filter(is_mine).collect();
    let defaults = cables::defaults();
    cables::as_administrator(&format!("{ADD_CABLES} {}", names.join(" ")))
        .map_err(|e| noted(CableError::text(e)))?;
    {
        let mut mix = shared.lock();
        mix.use_cables(&mine);
        cables::give_defaults_back(defaults, mix.settings());
    }
    look(shared)
}

/// Keeps a problem for the report, and hands it on.
fn noted(problem: String) -> String {
    problems::note(&problem);
    problem
}

/// Makes Windows use the headphones or the real mic for apps that don't choose one.
#[tauri::command(async)]
fn fix_default(shared: State<Shared>, playback: bool) -> Result<View, String> {
    if let Some(device) = shared.lock().best_default(playback) {
        cables::use_by_default(device, playback).map_err(noted)?;
    }
    look(shared)
}

/// For a mic that is so loud that the voice cracks.
#[tauri::command(async)]
fn turn_mic_down(shared: State<Shared>) -> Result<View, String> {
    let mic = shared.lock().real_mic();
    if let Some(mic) = mic {
        turn_down(mic).map_err(noted)?;
        shared.lock().forget_cracks();
    }
    look(shared)
}

/// Changes how loud the mic is in Windows, for all apps.
#[tauri::command(async)]
fn set_mic_level(shared: State<Shared>, level: u8) -> Result<View, String> {
    let mic = shared.lock().real_mic();
    if let Some(mic) = mic {
        engine::set_mic_level(mic, level).map_err(noted)?;
    }
    shared.look_at_mic();
    let mut mix = shared.lock();
    mix.forget_cracks();
    Ok(mix.view())
}

#[tauri::command(async)]
fn try_out(shared: State<Shared>, mix: Option<OutputSlot>, tune: bool) -> Result<(), String> {
    shared.look()?;
    shared.lock().try_out(mix, tune);
    Ok(())
}

/// Plays the recording without the effects, to compare.
#[tauri::command]
fn play_plain(shared: State<Shared>, plain: bool) {
    shared.lock().play_plain(plain);
}

#[tauri::command(async)]
fn stop_trial(shared: State<Shared>) {
    shared.lock().stop_trial();
}

#[tauri::command(async)]
fn look_for_update(shared: State<Shared>, updater: State<Updater>) -> View {
    let news = updater.look();
    let mut mix = shared.lock();
    mix.set_news(news);
    mix.view()
}

/// What the person answered when b3r Mix asked about going on without its window.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    /// Closes only the window.
    Stay,
    Quit,
    /// Closes nothing.
    Cancel,
}

#[tauri::command]
fn answer_closing(app: AppHandle, answer: Answer) {
    ASKED.store(false, Ordering::Relaxed);
    match answer {
        Answer::Stay => {
            if let Some(window) = app.get_webview_window(WINDOW) {
                let _ = window.destroy();
            }
        }
        Answer::Quit => app.exit(0),
        Answer::Cancel => {}
    }
}

/// Closes b3r Mix, and the installer opens the new version.
#[tauri::command(async)]
fn update_now(app: AppHandle, updater: State<Updater>) -> Result<(), String> {
    updater.install().map_err(noted)?;
    app.exit(0);
    Ok(())
}

/// What this version and the ones before it changed.
#[tauri::command]
fn news() -> &'static str {
    include_str!("../../release/news.md")
}

/// Opens the page of the newest version in the browser.
#[tauri::command]
fn show_release() {
    open_outside(update::NEWEST.as_ref());
}

/// Puts the report on the desktop, and returns what it's called there.
#[tauri::command(async)]
fn save_report(app: AppHandle, shared: State<Shared>) -> Result<&'static str, String> {
    let _ = shared.look().map_err(noted);
    let parts = shared.lock().report();
    let file = app.path().desktop_dir().map(|desktop| desktop.join(REPORT));
    let saved = file
        .map_err(|e| e.to_string())
        .and_then(|file| std::fs::write(file, problems::report(&parts)).map_err(|e| e.to_string()));
    saved.map(|()| REPORT).map_err(|e| noted(format!("The report couldn’t be saved: {e}")))
}

/// Opens Steam's own page in the browser.
#[tauri::command]
fn get_steam() {
    open_outside("https://store.steampowered.com/about/".as_ref());
}

/// Opens the public page of b3r Mix where it says how to ask a question.
#[tauri::command]
fn get_help() {
    open_outside(update::HELP.as_ref());
}

/// Opens the licences of everything that b3r Mix is made with. The installer puts them
/// next to it.
#[tauri::command]
fn show_licences() {
    if let Ok(program) = std::env::current_exe() {
        open_outside(program.with_file_name("licences.txt").as_os_str());
    }
}

/// Opens a page or a file in the program that Windows has for it.
#[cfg(windows)]
fn open_outside(what: &OsStr) {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::core::w;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let what: Vec<u16> = what.encode_wide().chain([0]).collect();
    // SAFETY: all texts end with a zero and live until Windows is done with them.
    unsafe { ShellExecuteW(null_mut(), w!("open"), what.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

#[cfg(not(windows))]
fn open_outside(_: &OsStr) {}

fn keep_looking_for_updates(app: AppHandle) {
    loop {
        let news = app.state::<Updater>().look();
        let pause = if matches!(news, News::Failed { .. }) { TRY_AGAIN } else { LOOK_FOR_UPDATE };
        app.state::<Shared>().lock().set_news(news);
        std::thread::sleep(pause);
    }
}

const WINDOW: &str = "main";
/// Whether the window asks right now if b3r Mix should go on without it.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Opens the window, or brings it to the front. While it's closed it doesn't exist, so that
/// b3r Mix takes up little memory.
pub fn open_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    let app = app.clone();
    // Windows gets stuck if the thread that handles its messages waits for a new window.
    std::thread::spawn(move || {
        if let Err(e) = make_window(&app) {
            // Two clicks in a row ask for it twice.
            if app.get_webview_window(WINDOW).is_none() {
                problems::note(format!("the window doesn't open: {e}"));
            }
        }
    });
}

fn make_window(app: &AppHandle) -> tauri::Result<()> {
    ASKED.store(false, Ordering::Relaxed);
    let window = WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?.build()?;
    window.set_focus()
}

/// Asks the first time that somebody closes the window, because then others stop hearing
/// them, or b3r Mix goes on where they can't see it.
fn before_closing(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    let undecided = {
        let shared = window.state::<Shared>();
        let mix = shared.lock();
        mix.settings().ready && mix.settings().background.stay.is_none()
    };
    // Without an answer, the second time closes it.
    if undecided && !ASKED.swap(true, Ordering::Relaxed) {
        api.prevent_close();
        let _ = window.emit("closing", ());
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
        let hidden = app.get_webview_window(WINDOW).is_none_or(|w| w.is_minimized().unwrap_or(false));
        if !hidden && looked.is_none_or(|at| at.elapsed() > LOOK) {
            looked = Some(Instant::now());
            let _ = shared.look();
        }
        let changed = shared.lock().check();
        if changed {
            show(&app);
        }
        tray::show(&app);
    }
}

/// Jobs that need another run of this program, either with administrator rights or
/// while it is being uninstalled. They show no window and end with 0 if they worked.
const ADD_CABLES: &str = "--add-cables";
const REMOVE_CABLES: &str = "--remove-cables";
const PUT_VOLUMES_BACK: &str = "--put-volumes-back";
/// Uninstalling a version from before 1.0 asks for this.
const FORGET_KEY: &str = "--forget-key";

fn job(name: &str, others: &[String]) -> Option<i32> {
    let code = |result: Result<(), CableError>| result.map_or_else(CableError::code, |()| 0);
    match name {
        ADD_CABLES => {
            let named: Vec<Cable> =
                Cable::ALL.into_iter().filter(|c| others.iter().any(|name| name == c.id())).collect();
            Some(code(cables::create(if others.is_empty() { &Cable::ALL } else { &named })))
        }
        REMOVE_CABLES => Some(code(cables::remove())),
        PUT_VOLUMES_BACK => {
            close_the_other();
            if let Some(folder) = std::env::var_os("APPDATA") {
                put_volumes_back(Path::new(&folder).join(IDENTIFIER).join(VOLUMES));
            }
            Some(0)
        }
        FORGET_KEY => {
            update::forget_old_key();
            Some(0)
        }
        _ => None,
    }
}

/// Closes b3r Mix if it's open, in the way that lets it tidy up.
fn close_the_other() {
    if !quit::ask() {
        let mut kill = Command::new("taskkill");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000); // no console window
        let _ = kill.args(["/IM", "b3r-mix.exe"]).status();
    }
    let start = Instant::now();
    while running_copies() > 1 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = arguments.split_first().and_then(|(name, others)| job(name, others)) {
        std::process::exit(code);
    }
    let in_background = |arguments: &[String]| arguments.iter().any(|a| a == startup::IN_BACKGROUND);
    let hidden = in_background(&arguments);
    tauri::Builder::default()
        // Two copies would play everything twice, so a second one shows the first.
        .plugin(tauri_plugin_single_instance::init(move |app, arguments, _| {
            if !in_background(&arguments) {
                open_window(app);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            load,
            act,
            pause_hotkeys,
            meters,
            look,
            installed,
            add_cables,
            get_steam,
            get_help,
            show_licences,
            fix_default,
            turn_mic_down,
            set_mic_level,
            try_out,
            play_plain,
            stop_trial,
            answer_closing,
            look_for_update,
            update_now,
            news,
            show_release,
            save_report
        ])
        .on_window_event(before_closing)
        .setup(move |app| {
            let folder = app.path().app_config_dir()?;
            problems::keep_in(folder.join(PROBLEMS));
            update::forget_old_key();
            app.manage(Shared(Mutex::new(Mix::start(folder.join("settings.json"), folder.join(VOLUMES)))));
            app.manage(Updater::new(app.path().app_local_data_dir()?.join("updates")));
            hotkeys::register(app.handle());
            tray::add(app.handle())?;
            sign::start(app.handle().clone());
            let handle = app.handle().clone();
            quit::when_asked(move || handle.exit(0));

            let settings = app.state::<Shared>().lock().settings().clone();
            if settings.background.start {
                // It can be in another folder by now.
                start_with_windows(true);
            }
            if !hidden || !settings.ready {
                make_window(app.handle())?;
            }
            for job in [watch, keep_looking_for_updates] {
                let handle = app.handle().clone();
                std::thread::spawn(move || job(handle));
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("b3r Mix can start")
        .run(|app, event| match event {
            // There is no code when it's only because the last window closed.
            RunEvent::ExitRequested { code: None, api, .. } => {
                if app.state::<Shared>().lock().settings().background.stay == Some(true) {
                    api.prevent_exit();
                }
            }
            RunEvent::Exit => app.state::<Shared>().lock().finish(),
            _ => {}
        });
}
