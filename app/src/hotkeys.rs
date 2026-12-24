//! Shortcuts that work in any app, also in the middle of a game.

use crate::{show, Shared};
use b3rmix_engine::model::{HotkeyId, Hotkeys};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn release(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
}

/// Claims the chosen shortcuts and remembers which ones another app already has.
pub fn register(app: &AppHandle) {
    release(app);
    let wanted = app.state::<Shared>().lock().hotkeys().clone();
    let taken = Hotkeys::IDS
        .into_iter()
        .filter(|id| !wanted.get(*id).is_empty() && !claim(app, *id, wanted.get(*id)))
        .collect();
    app.state::<Shared>().lock().set_taken_hotkeys(taken);
}

fn claim(app: &AppHandle, id: HotkeyId, keys: &str) -> bool {
    app.global_shortcut()
        .on_shortcut(keys, move |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                app.state::<Shared>().lock().press(id);
                show(app);
            }
        })
        .is_ok()
}
