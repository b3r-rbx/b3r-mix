//! The icon next to the clock, which is all there is of b3r Mix while its window is closed.

use crate::{open_window, Shared};
use b3rmix_engine::model::{Job, MIC};
use b3rmix_engine::sign;
use std::sync::{Mutex, PoisonError};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

/// What the icon and its menu say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub muted: bool,
    /// The version that is ready to be installed.
    pub newer: Option<String>,
}

pub struct Tray {
    icon: TrayIcon,
    open: MenuItem<Wry>,
    mute: MenuItem<Wry>,
    /// The picture for an open mic, and the one for a muted mic.
    pictures: [Image<'static>; 2],
    shown: Mutex<Shown>,
}

pub fn add(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", OPEN, true, None::<&str>)?;
    let mute = MenuItem::with_id(app, "mute", MUTE, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit b3r Mix", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &mute, &PredefinedMenuItem::separator(app)?, &quit])?;

    let usual = app.default_window_icon().cloned().expect("b3r Mix has an icon").to_owned();
    let (width, height) = (usual.width(), usual.height());
    let mut dotted = usual.rgba().to_vec();
    sign::add_dot(&mut dotted, width);
    let pictures = [usual, Image::new_owned(dotted, width, height)];

    let icon = TrayIconBuilder::with_id("b3r-mix")
        .icon(pictures[0].clone())
        .tooltip(NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open_window(app),
            "mute" => {
                app.state::<Shared>().lock().press(Job::Mute { channel: MIC });
                crate::show(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open_window(icon.app_handle());
            }
        })
        .build(app)?;
    app.manage(Tray { icon, open, mute, pictures, shown: Mutex::default() });
    Ok(())
}

const NAME: &str = "b3r Mix";
const OPEN: &str = "Open b3r Mix";
const MUTE: &str = "Mute my mic";

/// Brings the icon and its menu up to date.
pub fn show(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let now = app.state::<Shared>().lock().for_tray();
    let mut shown = tray.shown.lock().unwrap_or_else(PoisonError::into_inner);
    if *shown == now {
        return;
    }
    // If Windows doesn't take one of these, the next change tries again.
    let _ = tray.icon.set_icon(Some(tray.pictures[usize::from(now.muted)].clone()));
    let _ = tray.icon.set_tooltip(Some(if now.muted { "b3r Mix: your mic is muted" } else { NAME }));
    let _ = tray.mute.set_text(if now.muted { "Unmute my mic" } else { MUTE });
    let _ = tray.open.set_text(match &now.newer {
        Some(version) => format!("{OPEN} (version {version} is ready)"),
        None => OPEN.into(),
    });
    *shown = now;
}
