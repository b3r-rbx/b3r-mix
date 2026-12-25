//! Shortcuts that work in any app, also in the middle of a game.

use crate::{show, Shared};
use b3rmix_engine::model::Job;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn release(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
}

/// Claims the chosen shortcuts and remembers which ones another app already has.
pub fn register(app: &AppHandle) {
    release(app);
    let wanted = app.state::<Shared>().lock().hotkeys();
    let taken = wanted.iter().filter(|hotkey| !claim(app, hotkey.job, &hotkey.keys));
    let taken = taken.map(|hotkey| hotkey.job).collect();
    app.state::<Shared>().lock().set_hotkeys(wanted, taken);
}

fn claim(app: &AppHandle, job: Job, keys: &str) -> bool {
    app.global_shortcut()
        .on_shortcut(keys, move |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                app.state::<Shared>().lock().press(job);
                show(app);
            }
        })
        .is_ok()
}
