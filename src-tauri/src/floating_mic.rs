//! The floating microphone: a small always-on-top button, like the DragonBar
//! microphone, that shows Aesplin is ready and turns red once it hears you
//! (`mic_light` decides the colour).
//!
//! Hold it to dictate, or click it once to start and again to stop: presses
//! go through the same path as the keyboard shortcut. The window never takes
//! keyboard focus, so text still goes to the app the user was typing in.
//! Drag it by its grip; the position is remembered.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use log::{debug, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{
    AppHandle, Listener, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use crate::settings::{get_settings, write_settings};

pub const LABEL: &str = "floating_mic";
/// How presses of the floating microphone name themselves to the shortcut handler.
pub const SOURCE: &str = "floating-mic";
/// Logical size: a grip strip and a round microphone button.
const WIDTH: f64 = 74.0;
const HEIGHT: f64 = 52.0;
/// Gap from the screen edge (above the taskbar) for the default position.
const MARGIN: f64 = 24.0;
/// Sent by the floating microphone (`FloatingMic.tsx`) on right-click.
const MENU_EVENT: &str = "floating-mic-menu";

/// Top-left corner of the floating microphone, in logical pixels.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Type)]
pub struct FloatingMicPosition {
    pub x: f64,
    pub y: f64,
}

/// Debounces saving the position while the window is being dragged.
static MOVE_GENERATION: AtomicU64 = AtomicU64::new(0);
static LAST_POSITION: Mutex<Option<FloatingMicPosition>> = Mutex::new(None);

/// Bottom-right corner of the primary screen's work area (above the taskbar).
fn default_position(app: &AppHandle) -> Option<FloatingMicPosition> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let x = area.position.x as f64 / scale + area.size.width as f64 / scale - WIDTH - MARGIN;
    let y = area.position.y as f64 / scale + area.size.height as f64 / scale - HEIGHT - MARGIN;
    Some(FloatingMicPosition { x, y })
}

/// A saved position, if it is still on one of the connected screens.
fn saved_position_on_screen(app: &AppHandle, saved: FloatingMicPosition) -> bool {
    let Ok(monitors) = app.available_monitors() else {
        return false;
    };
    monitors.iter().any(|m| {
        let scale = m.scale_factor();
        let left = m.position().x as f64 / scale;
        let top = m.position().y as f64 / scale;
        let right = left + m.size().width as f64 / scale;
        let bottom = top + m.size().height as f64 / scale;
        saved.x >= left - 10.0
            && saved.y >= top - 10.0
            && saved.x + WIDTH <= right + 10.0
            && saved.y + HEIGHT <= bottom + 10.0
    })
}

/// The setting, as `sync` last saw it.
static ON: AtomicBool = AtomicBool::new(false);

/// Whether the floating microphone is on screen. Never blocks.
pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Set while a thread is building the window.
static CREATING: AtomicBool = AtomicBool::new(false);

/// Shows or hides the floating microphone to match the setting. Safe to call
/// from any thread, including a synchronous command.
pub fn sync(app: &AppHandle) {
    let settings = get_settings(app);
    let existing = app.get_webview_window(LABEL);
    let on = settings.floating_mic && settings.onboarding_completed;
    ON.store(on, Ordering::Relaxed);
    match (on, existing) {
        (true, None) => {
            // Never build the window on the calling thread. Synchronous
            // commands run on Windows' main thread, and building a webview
            // there waits on that same thread: the app freezes (a white box
            // where the microphone should be). A thread of its own avoids it,
            // and the flag stops two callers making two windows.
            if CREATING.swap(true, Ordering::SeqCst) {
                return;
            }
            let app = app.clone();
            let position = settings.floating_mic_position;
            std::thread::spawn(move || {
                create(&app, position);
                CREATING.store(false, Ordering::SeqCst);
            });
        }
        // The app's close handler hides windows rather than destroying them,
        // so a window made earlier is shown and hidden, not recreated.
        (true, Some(window)) => {
            if !window.is_visible().unwrap_or(false) {
                let _ = window.show();
            }
        }
        (false, Some(window)) => {
            let _ = window.hide();
            crate::card::close(app);
        }
        (false, None) => {}
    }
}

fn create(app: &AppHandle, saved: Option<FloatingMicPosition>) {
    let position = saved
        .filter(|p| saved_position_on_screen(app, *p))
        .or_else(|| default_position(app))
        .unwrap_or(FloatingMicPosition { x: 40.0, y: 40.0 });

    // On X11, GTK sizes a non-resizable webview window to 200x200 (see the
    // same note in overlay.rs), so it stays resizable there. It has no frame,
    // so this gives the user nothing to grab.
    #[cfg(target_os = "linux")]
    let resizable = !crate::utils::is_wayland();
    #[cfg(not(target_os = "linux"))]
    let resizable = false;

    let mut builder = WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("src/floating-mic/index.html".into()),
    )
    .title("Aesplin Dictation microphone")
    .inner_size(WIDTH, HEIGHT)
    .position(position.x, position.y)
    // Windows otherwise stretches a window to its minimum width (about
    // 136 px), which left empty space beside the button.
    .min_inner_size(WIDTH, HEIGHT)
    .resizable(resizable)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .accept_first_mouse(true)
    // Never take keyboard focus: dictation pastes into the app in front.
    .focusable(false)
    .focused(false)
    .visible(true);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    match builder.build() {
        Ok(window) => {
            #[cfg(target_os = "macos")]
            crate::mac_panel::never_take_the_keyboard(&window);
            #[cfg(target_os = "linux")]
            if let Ok(gtk_window) = window.gtk_window() {
                use gtk::prelude::GtkWindowExt;
                gtk_window.set_focus_on_map(false);
            }
            // Windows creates the window at least its minimum width (about
            // 136 px), leaving empty space beside the button. Resizing it now
            // that `min_inner_size` is set gives it its real size.
            if let Err(e) = window.set_size(LogicalSize::new(WIDTH, HEIGHT)) {
                warn!("Could not size the floating microphone: {e}");
            }
            let menu_app = app.clone();
            let menu_window = window.clone();
            window.listen(MENU_EVENT, move |_| show_menu(&menu_app, &menu_window));
            let app = app.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::Moved(physical) = event {
                    remember_position(&app, physical.x, physical.y);
                    crate::card::follow_mic(&app);
                }
            });
            debug!("Floating microphone shown at {:?}", position);
        }
        Err(e) => warn!("Could not create the floating microphone: {e}"),
    }
}

/// Right-click: the tray icon's menu, so both offer the same choices. Its
/// clicks go to the tray's menu handler.
fn show_menu(app: &AppHandle, window: &WebviewWindow) {
    let Some(menu) = crate::tray::current_menu(app) else {
        return;
    };
    crate::paste_last::before_menu(app);
    if let Err(e) = window.popup_menu(&menu) {
        warn!("Could not show the floating microphone's menu: {e}");
    }
}

/// Saves the position half a second after the window stops moving.
fn remember_position(app: &AppHandle, physical_x: i32, physical_y: i32) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let position = FloatingMicPosition {
        x: physical_x as f64 / scale,
        y: physical_y as f64 / scale,
    };
    *LAST_POSITION.lock().unwrap() = Some(position);
    let generation = MOVE_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        if MOVE_GENERATION.load(Ordering::SeqCst) != generation {
            return; // still moving
        }
        let Some(position) = *LAST_POSITION.lock().unwrap() else {
            return;
        };
        let mut settings = get_settings(&app);
        if settings.floating_mic_position != Some(position) {
            settings.floating_mic_position = Some(position);
            write_settings(&app, settings);
        }
    });
}

// --- Commands --------------------------------------------------------------

/// The floating microphone was pressed (`true`) or released (`false`).
/// Works exactly like the dictation shortcut: hold to talk, or tap to start
/// and tap again to stop.
#[tauri::command]
#[specta::specta]
pub fn floating_mic_press(app: AppHandle, pressed: bool) {
    crate::shortcut::handler::handle_shortcut_event(&app, "transcribe", SOURCE, pressed);
}

/// Turns the floating microphone on or off.
#[tauri::command]
#[specta::specta]
pub fn change_floating_mic_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.floating_mic = enabled;
    write_settings(&app, settings);
    sync(&app);
}

/// Puts the floating microphone back in the bottom-right corner.
#[tauri::command]
#[specta::specta]
pub fn reset_floating_mic_position(app: AppHandle) {
    let mut settings = get_settings(&app);
    settings.floating_mic_position = None;
    write_settings(&app, settings);
    if let (Some(window), Some(position)) = (app.get_webview_window(LABEL), default_position(&app))
    {
        let _ = window.set_position(tauri::LogicalPosition::new(position.x, position.y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_round_trips_through_settings_json() {
        let p = FloatingMicPosition {
            x: 1200.5,
            y: 820.0,
        };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(
            serde_json::from_str::<FloatingMicPosition>(&json).unwrap(),
            p
        );
    }
}
