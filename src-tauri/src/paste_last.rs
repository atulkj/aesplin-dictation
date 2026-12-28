//! Paste Last Dictation: puts the last dictation in again, wherever the
//! cursor is, for when it went to the wrong place or didn't go in at all.
//!
//! - One dictation is held, Medical or Everyday, in memory only. The next one
//!   replaces it. It is dropped after `HOLD_FOR`, on quit, and on Delete all
//!   history. It is held even when the mode keeps nothing in History.
//! - The text never leaves this file except to be pasted: it is not logged,
//!   saved, put in a notice or sent to a window. The menu gets only its mode
//!   and time.
//! - It is held as it was before `caret_context` fitted it, and fitted afresh
//!   each time it is pasted.
//! - It is used from its shortcut, from the menu of the tray icon and the
//!   floating microphone, or from Paste Again on the card (`card`), which says
//!   so when it is no longer held. A dictation in progress, or another paste of it,
//!   makes it do nothing; it never waits its turn.
//! - Nothing is pasted while Shift, Ctrl, Alt, Windows, a letter or a digit is
//!   down, since they would change what the paste keys mean.
//! - A menu takes the cursor away from the app being typed in, so the app in
//!   front just before it (before the pointer reaches the tray icon) gets it
//!   back. When there was none, such as when the tray icon is among Windows'
//!   hidden icons, a notice says to click where the text goes and use the
//!   shortcut. The same goes for a dictation that ends while a menu's window is
//!   still in front, which would otherwise swallow the text (`leave_menu`).
//!   On a Mac a menu leaves the app being typed in at the front, so only
//!   Aesplin's own window being there brings that notice. A menu that is open
//!   has the keyboard there, and is closed first.
//! - Ctrl+V, Ctrl+Shift+V, Shift+Insert and the start of them can't be the
//!   shortcut (Command on a Mac): Aesplin presses those keys to paste, which
//!   would set it off again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use handy_keys::{Hotkey, Key, Modifiers};
use log::{debug, error};
use tauri::AppHandle;

use crate::actions::ShortcutAction;
use crate::dictation_modes::DictationMode;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::tray;
use crate::tray_i18n::TrayStrings;

/// The shortcut's id, and the menu item's.
pub const BINDING: &str = "paste_last_dictation";
pub const DEFAULT_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "option+shift+v"
} else {
    "alt+shift+v"
};

/// How long a dictation is held.
const HOLD_FOR: Duration = Duration::from_secs(10 * 60);
/// How long to wait for the shortcut's keys to be let go.
const KEYS_UP_WAIT: Duration = Duration::from_secs(2);
/// Longer than the time between two repeats of a key that is held.
const KEYS_SETTLE: Duration = Duration::from_millis(50);

/// The notices about text that didn't go in.
const ABOUT_PASTING: [NoticeCode; 5] = [
    NoticeCode::PasteFailed,
    NoticeCode::PasteBlockedElevated,
    NoticeCode::TypingStopped,
    NoticeCode::PasteLastNeedsClick,
    NoticeCode::NothingHeld,
];

/// The mode and time of the held dictation, for the menu.
pub type MenuEntry = (DictationMode, String);

/// No `Debug` or `Serialize`, so the text can't be logged or sent by accident.
struct Held {
    text: String,
    mode: DictationMode,
    since: Instant,
    /// When it was dictated, such as "2:14 PM".
    time: String,
}

impl Held {
    fn expired(&self, now: Instant) -> bool {
        now.duration_since(self.since) >= HOLD_FOR
    }
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Held>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unexpired(held: &Option<Held>, now: Instant) -> Option<&Held> {
    held.as_ref().filter(|held| !held.expired(now))
}

/// Holds a dictation that is about to be pasted. The menu follows when the
/// dictation ends (`set_tray_state`), so this doesn't delay the paste.
pub fn hold(app: &AppHandle, text: String, mode: DictationMode, dictated: Instant) {
    {
        let mut held = held();
        if was_forgotten(dictated) {
            return;
        }
        *held = Some(Held {
            text,
            mode,
            since: Instant::now(),
            time: chrono::Local::now().format("%-I:%M %p").to_string(),
        });
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(HOLD_FOR).await;
        // A newer dictation has its own timer.
        if held()
            .take_if(|held| held.expired(Instant::now()))
            .is_some()
        {
            tray::update_tray_menu(&app);
        }
    });
}

static FORGOTTEN: Mutex<Option<Instant>> = Mutex::new(None);

/// Drops the held dictation now, and one still being written once it is done.
pub fn forget(app: &AppHandle) {
    {
        let mut held = held();
        *FORGOTTEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        *held = None;
    }
    tray::update_tray_menu(app);
}

/// Whether everything was deleted after this was `dictated`.
pub fn was_forgotten(dictated: Instant) -> bool {
    let forgotten = *FORGOTTEN.lock().unwrap_or_else(PoisonError::into_inner);
    forgotten.is_some_and(|at| at >= dictated)
}

/// What the menu shows, or `None` when nothing is held.
pub fn menu_entry() -> Option<MenuEntry> {
    unexpired(&held(), Instant::now()).map(|held| (held.mode, held.time.clone()))
}

pub fn menu_label(strings: &TrayStrings, (mode, time): &MenuEntry) -> String {
    let label = match mode {
        DictationMode::Medical => &strings.paste_last_medical,
        DictationMode::Everyday => &strings.paste_last_everyday,
    };
    label.replace("{time}", time)
}

/// Refuses a shortcut that Aesplin's own paste would press.
pub fn check_shortcut(shortcut: &str) -> Result<(), String> {
    let Ok(hotkey) = shortcut.parse::<Hotkey>() else {
        return Ok(()); // The caller says what is wrong with it.
    };
    let paste_key = if cfg!(target_os = "macos") {
        Modifiers::CMD
    } else {
        Modifiers::CTRL
    };
    let pressed_to_paste = [
        (paste_key, Key::V),
        (paste_key | Modifiers::SHIFT, Key::V),
        (Modifiers::SHIFT, Key::Insert),
    ]
    .into_iter()
    .any(|(modifiers, key)| {
        hotkey.modifiers.matches(modifiers) && hotkey.key.is_none_or(|k| k == key)
    });
    if pressed_to_paste {
        return Err("Aesplin Dictation presses this one itself to paste. Choose another.".into());
    }
    Ok(())
}

/// The shortcut.
pub struct PasteLastAction;

impl ShortcutAction for PasteLastAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        paste(app, false);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}
}

/// Set while the last dictation is being pasted.
static PASTING: AtomicBool = AtomicBool::new(false);

struct Pasting;
impl Drop for Pasting {
    fn drop(&mut self) {
        PASTING.store(false, Ordering::SeqCst);
    }
}

/// Pastes the held dictation, on a thread of its own: this is called on the
/// shortcut or main thread, and it waits.
pub fn paste(app: &AppHandle, from_click: bool) {
    if PASTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let pasting = Pasting;
    let app = app.clone();
    let thread = std::thread::Builder::new().name("paste-last".into());
    if let Err(e) = thread.spawn(move || {
        let _pasting = pasting;
        paste_held(&app, from_click);
    }) {
        error!("Failed to start the paste-last thread: {e}");
    }
}

/// Paste Again on the card beside the floating microphone.
pub fn paste_again(app: &AppHandle) {
    if menu_entry().is_some() {
        paste(app, true);
    } else {
        notices::raise(
            app,
            Notice::new(NoticeCode::NothingHeld, NoticeSource::Dictation),
        );
    }
}

fn paste_held(app: &AppHandle, from_click: bool) {
    if menu_entry().is_none() || tray::dictation_in_progress(app) {
        return;
    }
    if from_click && !desktop::return_to_app(app) {
        notices::raise(
            app,
            Notice::new(NoticeCode::PasteLastNeedsClick, NoticeSource::Dictation),
        );
        return;
    }
    // Twice, since a key that is let go a little later may repeat in between.
    let let_go = || wait_until(KEYS_UP_WAIT, desktop::keys_up);
    if !(let_go() && {
        std::thread::sleep(KEYS_SETTLE);
        let_go()
    }) {
        debug!("Not pasting the last dictation: its shortcut is still held down");
        return;
    }
    // Either may have changed during the waits.
    if tray::dictation_in_progress(app) {
        return;
    }
    let Some(text) = unexpired(&held(), Instant::now()).map(|held| held.text.clone()) else {
        return;
    };

    let text = crate::caret_context::fit_to_caret(app, text);
    let failure = match crate::utils::paste(text, app.clone()) {
        Ok(crate::utils::PasteOutcome::Pasted) => None,
        Ok(crate::utils::PasteOutcome::Blocked) => Some(NoticeCode::PasteBlockedElevated),
        Err(e) => {
            error!("Failed to paste the last dictation: {e}");
            Some(NoticeCode::for_paste_error(&e))
        }
    };
    // A dictation started meanwhile owns the overlay and its notices.
    let dictating = tray::dictation_in_progress(app);
    match failure.map(|code| Notice::new(code, NoticeSource::Dictation)) {
        Some(notice) if dictating => notices::raise_without_overlay(app, notice),
        Some(notice) => notices::raise(app, notice),
        // It went in, so what was said about it is over. Another dictation's
        // failure stays.
        None => {
            for code in ABOUT_PASTING {
                notices::clear_matching(app, NoticeSource::Dictation, Some(code));
            }
        }
    }
}

/// Checks `ready` until it is true. False if it still isn't after `limit`.
fn wait_until(limit: Duration, ready: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !ready() {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Windows that come to the front but aren't an app to paste into: the
/// taskbar, its hidden-icons pop-up, the desktop, Start and Search, and the
/// stand-in Windows shows while it changes windows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const NOT_APPS: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "ForegroundStaging",
];

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_app(window_class: &str) -> bool {
    !NOT_APPS.contains(&window_class)
}

pub use desktop::{before_menu, leave_menu, return_to_app};

/// The error for a dictation with no app in front to paste into.
pub const NO_APP: &str = "Not pasted: no app was in front";

#[cfg(target_os = "windows")]
mod desktop {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::time::Duration;

    use tauri::{AppHandle, Manager};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_0, VK_9, VK_A, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_Z,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };

    /// How long an app gets to come to the front after a menu closes.
    const FRONT_WAIT: Duration = Duration::from_millis(500);
    /// How long it then gets to put its cursor back.
    const CURSOR_WAIT: Duration = Duration::from_millis(100);

    /// The app in front before the menu opened, or 0.
    static BEFORE_MENU: AtomicIsize = AtomicIsize::new(0);

    /// Remembers the app in front, before a menu takes its place. If the window
    /// of the last menu is still in front, the app remembered then is kept.
    pub fn before_menu(app: &AppHandle) {
        match front(app) {
            Front::App(window) => BEFORE_MENU.store(window, Ordering::SeqCst),
            Front::Menu => {}
            Front::Neither => BEFORE_MENU.store(0, Ordering::SeqCst),
        }
    }

    /// After a menu click: puts back the app the menu covered, and says
    /// whether an app is in front to paste into.
    pub fn return_to_app(app: &AppHandle) -> bool {
        let app_in_front = || matches!(front(app), Front::App(_));
        let before = BEFORE_MENU.swap(0, Ordering::SeqCst);
        if before != 0 && !app_in_front() {
            // SAFETY: a window that has closed since only makes this fail.
            let _ = unsafe { SetForegroundWindow(HWND(before as *mut _)) };
        }
        let in_front = super::wait_until(FRONT_WAIT, app_in_front);
        if in_front {
            std::thread::sleep(CURSOR_WAIT);
        }
        in_front
    }

    /// Before a dictation is pasted: if a menu's window is still in front, puts
    /// the app back. False if it couldn't. Otherwise it does nothing.
    pub fn leave_menu(app: &AppHandle) -> bool {
        !matches!(front(app), Front::Menu) || return_to_app(app)
    }

    enum Front {
        App(isize),
        /// The floating microphone, or the tray icon's hidden window: a menu
        /// brings its window to the front and leaves it there.
        Menu,
        /// Aesplin's main window, the taskbar, the desktop, or nothing.
        Neither,
    }

    fn front(app: &AppHandle) -> Front {
        let mut process = 0;
        let mut class = [0u16; 256];
        // SAFETY: a window that is missing or has closed gives zeros.
        let (window, length) = unsafe {
            let window = GetForegroundWindow();
            GetWindowThreadProcessId(window, Some(&mut process));
            (window, GetClassNameW(window, &mut class))
        };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if process == std::process::id() {
            let main = app.get_webview_window("main").and_then(|w| w.hwnd().ok());
            if main == Some(window) {
                Front::Neither
            } else {
                Front::Menu
            }
        } else if process != 0 && super::is_app(&class) {
            Front::App(window.0 as isize)
        } else {
            Front::Neither
        }
    }

    /// Whether Shift, Ctrl, Alt, Windows, the digits and the letters are up.
    pub(super) fn keys_up() -> bool {
        // The top bit, the sign, is set while a key is down.
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            .map(|key| key.0)
            .chain(VK_0.0..=VK_9.0)
            .chain(VK_A.0..=VK_Z.0)
            // SAFETY: it only reads the state of a key.
            .all(|key| unsafe { GetAsyncKeyState(key.into()) } >= 0)
    }
}

#[cfg(target_os = "macos")]
mod desktop {
    use std::time::Duration;

    use objc2_core_foundation::CFRunLoop;
    use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID};
    use tauri::AppHandle;

    /// How long an app gets to come to the front.
    const FRONT_WAIT: Duration = Duration::from_millis(500);
    /// How long Aesplin's menu gets to close.
    const MENU_WAIT: Duration = Duration::from_secs(2);
    /// The keys that type something are numbered up to this.
    const LAST_KEY: u16 = 50;
    const ESCAPE: u16 = 53;

    pub fn before_menu(_app: &AppHandle) {}

    /// Before a dictation is pasted: closes Aesplin's menu if it is open, since
    /// it has the keyboard. Pasting waits for one that stays open.
    pub fn leave_menu(_app: &AppHandle) -> bool {
        if menu_is_open() {
            for down in [true, false] {
                let key = CGEvent::new_keyboard_event(None, ESCAPE, down);
                CGEvent::post_to_pid(std::process::id() as i32, key.as_deref());
            }
            super::wait_until(MENU_WAIT, || !menu_is_open());
        }
        true
    }

    /// Aesplin's main thread then does nothing else.
    fn menu_is_open() -> bool {
        CFRunLoop::main()
            .and_then(|main| main.current_mode())
            .is_some_and(|mode| mode.to_string() == "NSEventTrackingRunLoopMode")
    }

    /// Whether an app is in front to paste into. A menu whose item was clicked may
    /// still be closing, and the app says where its cursor is only after that.
    pub fn return_to_app(_app: &AppHandle) -> bool {
        super::wait_until(MENU_WAIT, || !menu_is_open());
        super::wait_until(FRONT_WAIT, crate::mac_ax::another_app_is_in_front)
    }

    /// Whether Shift, Control, Option, Command and the typing keys are up.
    pub(super) fn keys_up() -> bool {
        let keys = CGEventSourceStateID::CombinedSessionState;
        let held = CGEventSource::flags_state(keys);
        !held.intersects(
            CGEventFlags::MaskShift
                | CGEventFlags::MaskControl
                | CGEventFlags::MaskAlternate
                | CGEventFlags::MaskCommand,
        ) && !(0..=LAST_KEY).any(|key| CGEventSource::key_state(keys, key))
    }
}

#[cfg(target_os = "linux")]
mod desktop {
    use tauri::AppHandle;

    pub fn before_menu(_app: &AppHandle) {}

    pub fn leave_menu(_app: &AppHandle) -> bool {
        true
    }

    pub fn return_to_app(_app: &AppHandle) -> bool {
        true
    }

    pub(super) fn keys_up() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictation(text: &str, since: Instant) -> Option<Held> {
        Some(Held {
            text: text.into(),
            mode: DictationMode::Medical,
            since,
            time: "2:14 PM".into(),
        })
    }

    #[test]
    fn a_dictation_is_held_for_ten_minutes() {
        let start = Instant::now();
        let held = dictation("No syncope.", start);
        for (seconds, expected) in [(0, true), (599, true), (600, false), (3600, false)] {
            let now = start + Duration::from_secs(seconds);
            assert_eq!(unexpired(&held, now).is_some(), expected, "{seconds} s");
        }
        assert!(unexpired(&None, start).is_none());
    }

    #[test]
    fn an_old_timer_leaves_a_newer_dictation() {
        let start = Instant::now();
        let first_timer = start + HOLD_FOR;
        let mut held = dictation("second", start + Duration::from_secs(1));
        assert!(held.take_if(|held| held.expired(first_timer)).is_none());
        assert!(held.is_some_and(|held| held.text == "second"));
    }

    #[test]
    fn the_menu_shows_the_mode_and_time() {
        let strings = crate::tray_i18n::get_tray_translations(Some("en".into()));
        for (mode, expected) in [
            (
                DictationMode::Medical,
                "Paste Last Dictation (Medical, 2:14 PM)",
            ),
            (
                DictationMode::Everyday,
                "Paste Last Dictation (Everyday, 2:14 PM)",
            ),
        ] {
            assert_eq!(menu_label(&strings, &(mode, "2:14 PM".into())), expected);
        }
    }

    #[test]
    fn refuses_the_keys_aesplin_presses_to_paste() {
        // A Mac pastes with Command instead.
        let here = |shortcut: &str| match cfg!(target_os = "macos") {
            true => shortcut.to_lowercase().replace("ctrl", "command"),
            false => shortcut.to_string(),
        };
        for shortcut in [
            "ctrl+v",
            "ctrl_left+v",
            "Ctrl+V",
            "ctrl+shift+v",
            "shift+ctrl_right+v",
            "shift+insert",
            // Pressed on the way to the ones above.
            "ctrl",
            "shift",
            "ctrl+shift",
        ] {
            assert!(check_shortcut(&here(shortcut)).is_err(), "{shortcut}");
        }
        for shortcut in [
            DEFAULT_SHORTCUT,
            "ctrl+alt+v",
            "ctrl+shift+b",
            "ctrl+insert",
            "shift+f9",
            "f9",
            "ctrl+alt",
        ] {
            assert_eq!(check_shortcut(&here(shortcut)), Ok(()), "{shortcut}");
        }
    }

    #[test]
    fn the_default_shortcut_is_free() {
        let settings = crate::settings::get_default_settings();
        assert_eq!(settings.bindings[BINDING].current_binding, DEFAULT_SHORTCUT);
        let clashes = settings
            .bindings
            .values()
            .filter(|binding| binding.current_binding == DEFAULT_SHORTCUT);
        assert_eq!(clashes.count(), 1);
    }

    #[test]
    fn the_taskbar_and_desktop_are_not_apps() {
        assert!(is_app("Notepad"));
        for class in NOT_APPS {
            assert!(!is_app(class), "{class}");
        }
    }

    #[test]
    fn waiting_stops_when_ready_or_out_of_time() {
        assert!(wait_until(Duration::ZERO, || true));
        assert!(!wait_until(Duration::from_millis(20), || false));
        let start = Instant::now();
        assert!(wait_until(KEYS_UP_WAIT, || start.elapsed()
            >= Duration::from_millis(20)));
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "needs a Windows desktop"]
    fn no_wait_when_no_key_is_down() {
        let start = Instant::now();
        assert!(wait_until(KEYS_UP_WAIT, desktop::keys_up));
        assert!(start.elapsed() < Duration::from_millis(100));
    }
}
