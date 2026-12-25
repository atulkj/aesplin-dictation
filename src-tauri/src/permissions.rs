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
//! - An app that is running may go on getting the answer that macOS gave it
//!   first, but a new one gets the right one. So Aesplin starts itself once more
//!   just to ask (`ask_anew`), and starts again if only a new one may type.
//! - When it is taken back, Aesplin starts again, and shows how to allow it.
//! - macOS asks about the microphone by itself, once. After a no, only System
//!   Settings can change it.

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};

use log::warn;
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

/// The numbers are what an Aesplin that was started just to ask ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TypingPermission {
    Allowed = 10,
    /// Only in the apps that a person chose.
    SomeApps = 11,
    NotAllowed = 12,
}

/// Whether macOS has said no since Aesplin started.
#[cfg(target_os = "macos")]
static REFUSED: AtomicBool = AtomicBool::new(false);

#[tauri::command(async)]
#[specta::specta]
pub fn typing_permission() -> TypingPermission {
    #[cfg(target_os = "macos")]
    {
        let first = own_answer();
        if first != TypingPermission::Allowed {
            let answer = ask_anew().unwrap_or(first);
            if answer != TypingPermission::Allowed {
                REFUSED.store(true, Ordering::SeqCst);
            }
            return answer;
        }
    }
    TypingPermission::Allowed
}

/// What macOS tells this process.
#[cfg(target_os = "macos")]
fn own_answer() -> TypingPermission {
    let types = objc2_core_graphics::CGPreflightPostEventAccess();
    match crate::mac_ax::is_trusted() {
        true if types => TypingPermission::Allowed,
        true => TypingPermission::SomeApps,
        false => TypingPermission::NotAllowed,
    }
}

/// What Aesplin is started with just to ask.
#[cfg(target_os = "macos")]
const ASK: &str = "--typing-permission";

/// What macOS tells a new process.
#[cfg(target_os = "macos")]
fn ask_anew() -> Option<TypingPermission> {
    let aesplin = std::env::current_exe().ok()?;
    let asked = std::process::Command::new(aesplin).arg(ASK).status().ok()?;
    [
        TypingPermission::Allowed,
        TypingPermission::SomeApps,
        TypingPermission::NotAllowed,
    ]
    .into_iter()
    .find(|answer| asked.code() == Some(*answer as i32))
}

/// The other end of `ask_anew`, before anything else starts.
#[cfg(target_os = "macos")]
pub fn answer_if_asked() {
    if std::env::args().nth(1).as_deref() == Some(ASK) {
        std::process::exit(own_answer() as i32);
    }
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
        // Only after a no, or it could go on starting again for ever.
        #[cfg(target_os = "macos")]
        if REFUSED.load(Ordering::SeqCst)
            && !(crate::mac_ax::is_trusted() && crate::mac_shortcuts::may_listen())
        {
            warn!("macOS allows typing to a new Aesplin only; starting again");
            start_again(&app);
            return;
        }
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
    use std::time::Duration;

    static WATCHING: AtomicBool = AtomicBool::new(false);

    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut news = News::listen();
        if typing_permission() != TypingPermission::Allowed {
            while typing_permission() != TypingPermission::Allowed {
                news.wait(Some(Duration::from_secs(5)));
            }
            // This process may hear of it a little later than a new one.
            std::thread::sleep(Duration::from_secs(1));
            let start = app.clone();
            let _ = app.run_on_main_thread(move || start_input(start));
        }
        while ask_anew().is_none_or(|answer| answer == TypingPermission::Allowed) {
            news.wait(None);
        }
        warn!("macOS no longer lets Aesplin type; starting again");
        start_again(&app);
    });
}

/// Has macOS open Aesplin once this one is gone, as after a double click. If it
/// started itself, its window would stay behind the others.
#[cfg(target_os = "macos")]
fn start_again(app: &AppHandle) {
    const OPEN: &str = r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; open -n "$1""#;
    let opens = std::env::current_exe().and_then(|aesplin| {
        // Aesplin Dictation.app/Contents/MacOS/aesplin
        let bundle = aesplin.ancestors().nth(3).unwrap_or(&aesplin);
        std::process::Command::new("sh")
            .args(["-c", OPEN, &std::process::id().to_string()])
            .arg(bundle)
            .spawn()
    });
    match opens {
        Ok(_) => app.exit(0),
        Err(_) => app.restart(),
    }
}

/// Word from macOS that something was allowed to an app, or no longer is.
#[cfg(target_os = "macos")]
struct News(std::ffi::c_int);

#[cfg(target_os = "macos")]
impl News {
    fn listen() -> Self {
        use std::ffi::{c_char, c_int};

        extern "C" {
            fn notify_register_file_descriptor(
                name: *const c_char,
                file: *mut c_int,
                flags: c_int,
                token: *mut c_int,
            ) -> u32;
        }
        const NAME: &std::ffi::CStr = c"com.apple.tcc.access.changed";

        let (mut file, mut token) = (-1, 0);
        // SAFETY: the name lasts, and the rest are local variables.
        let error =
            unsafe { notify_register_file_descriptor(NAME.as_ptr(), &mut file, 0, &mut token) };
        if error != 0 {
            warn!("macOS won't say when what apps may do changes: {error}");
        }
        Self(file)
    }

    /// Waits for it, though no longer than `at_most`.
    fn wait(&mut self, at_most: Option<std::time::Duration>) {
        let mut file = libc::pollfd {
            fd: self.0,
            events: libc::POLLIN,
            revents: 0,
        };
        let at_most = at_most.map_or(-1, |time| time.as_millis() as i32);
        let mut token = [0u8; 4];
        // SAFETY: both get one local variable, of the size they are told.
        unsafe {
            if libc::poll(&mut file, 1, at_most) > 0
                && libc::read(self.0, token.as_mut_ptr().cast(), token.len()) <= 0
            {
                self.0 = -1; // It broke off. `poll` passes over this one.
            }
        }
    }
}

/// Whether a person told their Mac to keep the microphone from Aesplin.
#[tauri::command]
#[specta::specta]
pub fn mac_microphone_blocked() -> bool {
    cfg!(target_os = "macos")
        && handy_recorder::permission_status() == handy_recorder::Permission::Denied
}
