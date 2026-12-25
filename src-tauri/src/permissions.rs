//! Aesplin: what a person must allow on a Mac before Aesplin can hear its
//! shortcuts, type into other apps and use the microphone. Other systems never
//! ask for the first two.
//!
//! - Typing is allowed in System Settings, under Privacy & Security. Up to
//!   macOS 26 the page is Accessibility, in 27.0 to 27.2 Device Control and Data
//!   Access, and from 27.3 System & App Protection Override.
//! - On that last page an app can be allowed everywhere or only in chosen apps.
//!   With only some, macOS calls Aesplin trusted but passes on no shortcut and
//!   drops the keys it presses, so that isn't enough.
//! - Typing and the shortcuts start only once it is allowed. Handy's shortcuts
//!   fail when they start before that, and are then swapped for good for ones
//!   that can't use two modifier keys alone.
//! - macOS asks about the microphone by itself, once. After a no, only System
//!   Settings can change it.

use log::warn;
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TypingPermission {
    Allowed,
    /// Only in the apps that a person chose.
    SomeApps,
    NotAllowed,
}

#[tauri::command]
#[specta::specta]
pub fn typing_permission() -> TypingPermission {
    #[cfg(target_os = "macos")]
    if !objc2_core_graphics::CGPreflightPostEventAccess() {
        return if crate::mac_ax::is_trusted() {
            TypingPermission::SomeApps
        } else {
            TypingPermission::NotAllowed
        };
    }
    TypingPermission::Allowed
}

/// Puts Aesplin on the list in System Settings and leads there. Up to 27.2 macOS
/// does so with a question that has a button for it. From 27.3 it no longer asks
/// that, and the only way onto the list is the narrower question.
#[tauri::command]
#[specta::specta]
pub fn ask_typing_permission() {
    #[cfg(target_os = "macos")]
    {
        const PAGE: &str =
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
        let chooses_apps = objc2_foundation::NSOperatingSystemVersion {
            majorVersion: 27,
            minorVersion: 3,
            patchVersion: 0,
        };
        let system = objc2_foundation::NSProcessInfo::processInfo();
        if !system.isOperatingSystemAtLeastVersion(chooses_apps) {
            crate::mac_ax::ask_to_be_trusted();
            return;
        }
        objc2_core_graphics::CGRequestPostEventAccess();
        if let Err(e) = std::process::Command::new("open").arg(PAGE).spawn() {
            warn!("Couldn't open System Settings: {e}");
        }
    }
}

/// Starts typing and the shortcuts, or waits until macOS allows them.
#[tauri::command]
#[specta::specta]
pub fn start_input(app: AppHandle) {
    if typing_permission() == TypingPermission::Allowed {
        for started in [
            crate::commands::initialize_enigo(app.clone()),
            crate::commands::initialize_shortcuts(app.clone()),
        ] {
            if let Err(e) = started {
                warn!("Failed to start typing or the shortcuts: {e}");
            }
        }
        return;
    }
    #[cfg(target_os = "macos")]
    wait_until_allowed(app);
}

/// On a thread of its own, since the window that asks for it may be closed.
#[cfg(target_os = "macos")]
fn wait_until_allowed(app: AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};

    static WAITING: AtomicBool = AtomicBool::new(false);

    if WAITING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        while typing_permission() != TypingPermission::Allowed {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        WAITING.store(false, Ordering::SeqCst);
        let start = app.clone();
        let _ = app.run_on_main_thread(move || start_input(start));
    });
}

/// Whether a person told their Mac to keep the microphone from Aesplin.
#[tauri::command]
#[specta::specta]
pub fn mac_microphone_blocked() -> bool {
    cfg!(target_os = "macos")
        && handy_recorder::permission_status() == handy_recorder::Permission::Denied
}
