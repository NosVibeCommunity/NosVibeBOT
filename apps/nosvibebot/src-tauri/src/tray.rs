//! NosVibeBOT's icon in the notification area. When the player wants it (Settings), the bots
//! play on while the window is closed: the icon stays, opens the window again when clicked,
//! and its menu is where NosVibeBOT is quit.

use anyhow::{Context, Result};
use tauri::{
    AppHandle,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// Puts the icon in the notification area, for as long as NosVibeBOT runs.
pub fn show(app: &AppHandle) -> Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "open", "Open NosVibeBOT", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit NosVibeBOT", true, None::<&str>)?,
        ],
    )
    .context("cannot make the menu of the icon")?;

    TrayIconBuilder::with_id("nosvibebot")
        .tooltip("NosVibeBOT")
        .icon(app.default_window_icon().context("NosVibeBOT was built without its icon")?.clone())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => crate::show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|icon, event| {
            let clicked = matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                    | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
            );
            if clicked {
                crate::show(icon.app_handle());
            }
        })
        .build(app)
        .context("cannot put the icon in the notification area")?;
    Ok(())
}
