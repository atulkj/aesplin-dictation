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
//! - When it is taken back, Aesplin starts again. The shortcuts see every key and
//!   click before other apps do, and a Mac waits for an answer that it no longer
//!   accepts: nothing on it can be typed or clicked until Aesplin is gone.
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
pub fn ask_typing_permission(app: AppHandle) {
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        const PAGE: &str =
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
        let chooses_apps = objc2_foundation::NSOperatingSystemVersion {
            majorVersion: 27,
            minorVersion: 3,
            patchVersion: 0,
        };
        // After an update the list still has the version before it, whose switch
        // does nothing for this one. Without it, macOS adds the one that asks.
        if typing_permission() == TypingPermission::NotAllowed {
            let _ = Command::new("tccutil")
                .args(["reset", "Accessibility", &app.config().identifier])
                .status();
        }
        let system = objc2_foundation::NSProcessInfo::processInfo();
        if !system.isOperatingSystemAtLeastVersion(chooses_apps) {
            crate::mac_ax::ask_to_be_trusted();
            return;
        }
        objc2_core_graphics::CGRequestPostEventAccess();
        if let Err(e) = Command::new("open").arg(PAGE).spawn() {
            warn!("Couldn't open System Settings: {e}");
        }
    }
}

/// Starts typing and the shortcuts, on a Mac once it allows them.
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
    }
    #[cfg(target_os = "macos")]
    watch(app);
}

/// Waits until typing is allowed, and then for as long as it is. A thread of its
/// own, since the window that asks for it may be closed.
#[cfg(target_os = "macos")]
fn watch(app: AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};

    static WATCHING: AtomicBool = AtomicBool::new(false);

    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let check = || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        typing_permission() == TypingPermission::Allowed
    };
    std::thread::spawn(move || {
        if typing_permission() != TypingPermission::Allowed {
            while !check() {}
            let start = app.clone();
            let _ = app.run_on_main_thread(move || start_input(start));
        }
        // More than once, in case macOS was too busy to say.
        while check() || check() || check() {}
        warn!("macOS no longer lets Aesplin type; starting again");
        app.restart();
    });
}

/// Whether a person told their Mac to keep the microphone from Aesplin.
#[tauri::command]
#[specta::specta]
pub fn mac_microphone_blocked() -> bool {
    cfg!(target_os = "macos")
        && handy_recorder::permission_status() == handy_recorder::Permission::Denied
}
