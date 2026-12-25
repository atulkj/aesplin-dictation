//! The card beside the floating microphone: one title, one sentence, at most
//! one button, and Dismiss. It says when a dictation didn't go in, which used
//! to show only on the tray icon and in the main window.
//!
//! - Notices are the one source of failures. A dictation notice (`notices.rs`) shows its
//!   card, and the card closes when that notice ends: Dismiss, the next
//!   dictation, or a paste that worked. The microphone's red "!" follows the
//!   same notice (`FloatingMic.tsx`). The only other cards are
//!   "Discarded" and "Writing it now" (`bring_back.rs`), "No sound"
//!   (`mic_light.rs`), and "Check these words" (`second_typist.rs`), which waits
//!   until any other card is gone.
//! - It shows only while the floating microphone is on. Without it, the tray
//!   icon and the main window still show the notice.
//! - It holds a code, never the dictation: its words are `CARDS` in
//!   `strings.ts`, and the card asks for the words to check itself
//!   (`words_to_check`). What its button does is decided here.
//! - Paste Again is offered only when nothing went in. After typing that
//!   stopped partway it would put the first part in twice.
//! - It never takes the keyboard or the cursor from the app in use, so Paste
//!   Again goes where the cursor is.
//! - It is a window of its own, exactly the card's size, and hidden when there
//!   is nothing to say, so it never blocks a click meant for another app.
//! - A recording too short to hold a word, such as a tap of the shortcut by
//!   mistake, shows nothing (`nothing_heard`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use log::warn;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::floating_mic;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};

const LABEL: &str = "floating_card";
/// Logical width. The page measures how tall its words make it.
const WIDTH: f64 = 264.0;
/// Between the card and the microphone.
const GAP: f64 = 8.0;
/// Tells the card's page to ask for the card again.
const CHANGED_EVENT: &str = "card-changed";
/// Tells the main window to show the microphone settings.
const MICROPHONE_SETTINGS_EVENT: &str = "open-microphone-settings";

/// A shorter recording with nothing in it was a slip, not a dictation.
pub const SHORTEST_DICTATION: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CardButton {
    PasteAgain,
    /// Opens Settings at the microphone.
    Microphone,
    /// Both write the held recording (`bring_back.rs`).
    BringBack,
    TryAgain,
}

/// What the card can say besides a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Message {
    DiscardedMedical,
    DiscardedEveryday,
    WritingItNow,
    /// While listening, 4 seconds in (`mic_light.rs`).
    NoSound,
    /// Its page lists what to check (`second_typist.rs`).
    CheckWords,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum CardText {
    Notice(NoticeCode),
    Message(Message),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Card {
    pub text: CardText,
    pub button: Option<CardButton>,
}

impl Card {
    /// `recording_held` is whether there is a recording to try again.
    fn for_notice(code: NoticeCode, recording_held: bool) -> Self {
        let button = match code {
            NoticeCode::PasteFailed
            | NoticeCode::PasteBlockedElevated
            | NoticeCode::PasteLastNeedsClick => Some(CardButton::PasteAgain),
            NoticeCode::NoWordsHeard
            | NoticeCode::MicrophoneSilent
            | NoticeCode::MicrophoneStopped
            | NoticeCode::NoMicrophone
            | NoticeCode::RecordingFailed => Some(CardButton::Microphone),
            NoticeCode::BringBackNeedsClick if recording_held => Some(CardButton::BringBack),
            NoticeCode::TranscriptionFailed | NoticeCode::TranscriptionOutOfMemory
                if recording_held =>
            {
                Some(CardButton::TryAgain)
            }
            _ => None,
        };
        Self {
            text: CardText::Notice(code),
            button,
        }
    }
}

/// The notice for a recording that gave no text, if it deserves one.
pub fn nothing_heard(recorded: Duration, silent: bool, cut_short: bool) -> Option<NoticeCode> {
    if recorded < SHORTEST_DICTATION {
        None
    } else if cut_short {
        Some(NoticeCode::MicrophoneStopped)
    } else if silent {
        Some(NoticeCode::MicrophoneSilent)
    } else {
        Some(NoticeCode::NoWordsHeard)
    }
}

static SHOWN: Mutex<Option<Card>> = Mutex::new(None);

fn shown() -> MutexGuard<'static, Option<Card>> {
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Called whenever the notices change. It only posts work to other threads,
/// since the notices are locked meanwhile.
pub fn follow_notices(app: &AppHandle, active: &[Notice], raised: Option<&Notice>) {
    if let Some(notice) = raised.filter(|notice| notice.source == NoticeSource::Dictation) {
        let recording_held = crate::bring_back::menu_entry().is_some();
        show(app, Card::for_notice(notice.code, recording_held), None);
    } else if !active.iter().any(|n| n.source == NoticeSource::Dictation) {
        close_if(app, |text| matches!(text, CardText::Notice(_)));
    }
}

/// A dictation is starting, so what the last one had to say is over.
pub fn dictation_starting(app: &AppHandle) {
    crate::second_typist::next_dictation(app);
    notices::clear(app, NoticeSource::Dictation);
    close_if(app, |text| text != CardText::Message(Message::CheckWords));
}

/// Counts the cards, so that a timer closes only its own.
static CARDS_SHOWN: AtomicU64 = AtomicU64::new(0);

/// Shows `card` in place of any other, until something closes it or for as
/// long as `limit`. Returns at once.
pub fn show(app: &AppHandle, card: Card, limit: Option<Duration>) {
    *shown() = Some(card);
    let number = CARDS_SHOWN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    // Not on this thread: building a window waits for the main thread, which
    // may be this one (see `floating_mic::sync`).
    std::thread::spawn(move || {
        open(&app);
        if let Some(limit) = limit {
            std::thread::sleep(limit);
            if CARDS_SHOWN.load(Ordering::SeqCst) == number {
                close(&app);
            }
        }
    });
}

/// Its page asks for the card now, or once it has loaded, and `place_card`
/// then shows the window.
fn open(app: &AppHandle) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _opening = ONE_AT_A_TIME.lock();
    if !floating_mic::is_on() {
        return;
    }
    if app.get_webview_window(LABEL).is_some() {
        let _ = app.emit_to(LABEL, CHANGED_EVENT, ());
    } else {
        create(app);
    }
}

/// Closes the card. Returns at once.
pub fn close(app: &AppHandle) {
    close_if(app, |_| true);
}

pub fn close_if(app: &AppHandle, matches: impl Fn(CardText) -> bool) {
    let Some(closed) = shown().take_if(|card| matches(card.text)) else {
        return;
    };
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // A card shown since then stays.
        if shown().is_none() {
            if let Some(window) = handle.get_webview_window(LABEL) {
                hide_window(&window);
            }
        }
    });
    if closed.text != CardText::Message(Message::CheckWords) {
        // The words to check had to wait for that card.
        crate::second_typist::show(app);
    }
}

/// Keeps the card beside the microphone while that is dragged.
pub fn follow_mic(app: &AppHandle) {
    if shown().is_none() {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        if window.is_visible().unwrap_or(false) {
            if let (Ok(size), Ok(scale)) = (window.outer_size(), window.scale_factor()) {
                // The microphone may be on a screen with another scale by now.
                let size: LogicalSize<f64> = size.to_logical(scale);
                move_beside_mic(app, &window, |scale| size.to_physical::<i32>(scale).into());
            }
        }
    }
}

/// Built hidden, like the floating microphone's window otherwise.
fn create(app: &AppHandle) {
    let mut builder = WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("src/floating-card/index.html".into()),
    )
    .title("Aesplin Dictation message")
    .inner_size(WIDTH, WIDTH / 2.0)
    // On X11 a window that isn't resizable is 200 px tall (see overlay.rs).
    .resizable(cfg!(target_os = "linux"))
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .accept_first_mouse(true)
    // Never take keyboard focus: the text goes to the app in front.
    .focusable(false)
    .focused(false)
    .visible(false);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    match builder.build() {
        #[cfg(target_os = "macos")]
        Ok(window) => crate::mac_panel::never_take_the_keyboard(&window),
        #[cfg(target_os = "linux")]
        Ok(window) => {
            if let Ok(gtk_window) = window.gtk_window() {
                use gtk::prelude::GtkWindowExt;
                gtk_window.set_focus_on_map(false);
            }
        }
        #[cfg(target_os = "windows")]
        Ok(_) => {}
        Err(e) => warn!("Could not create the card: {e}"),
    }
}

/// In physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// The card's top left corner: left of the microphone, or right of it when it
/// is near the left edge. Their lower edges line up, unless that would take
/// the card off `screen`.
fn beside(mic: Rect, (width, height): (i32, i32), gap: i32, screen: Rect) -> (i32, i32) {
    let left = mic.x - gap - width;
    let x = if left >= screen.x {
        left
    } else {
        mic.x + mic.width + gap
    };
    let lowest = screen.y + screen.height - height;
    let y = (mic.y + mic.height - height).min(lowest).max(screen.y);
    (x, y)
}

/// Moves the window beside the microphone and shows it. `size_at` gives its
/// size at the scale of the microphone's screen.
fn move_beside_mic(
    app: &AppHandle,
    window: &WebviewWindow,
    size_at: impl Fn(f64) -> (i32, i32),
) -> Option<()> {
    let mic = app.get_webview_window(floating_mic::LABEL)?;
    let monitor = mic.current_monitor().ok()??;
    let (position, mic_size) = (mic.outer_position().ok()?, mic.outer_size().ok()?);
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let size = size_at(scale);
    let (x, y) = beside(
        Rect {
            x: position.x,
            y: position.y,
            width: mic_size.width as i32,
            height: mic_size.height as i32,
        },
        size,
        (GAP * scale).round() as i32,
        Rect {
            x: area.position.x,
            y: area.position.y,
            width: area.size.width as i32,
            height: area.size.height as i32,
        },
    );
    show_window(
        window,
        Rect {
            x,
            y,
            width: size.0,
            height: size.1,
        },
        scale,
    );
    Some(())
}

/// Tauri's own `show` activates the window on Windows.
#[cfg(target_os = "windows")]
fn show_window(window: &WebviewWindow, to: Rect, _scale: f64) {
    if let Ok(hwnd) = window.hwnd() {
        // Twice: moving to a screen with another scale resizes the window.
        for _ in 0..2 {
            if let Err(e) = show_without_focus(hwnd, to) {
                warn!("Could not show the card: {e}");
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn show_without_focus(
    hwnd: windows::Win32::Foundation::HWND,
    to: Rect,
) -> windows::core::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    // SAFETY: a window that has closed only makes this fail.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            to.x,
            to.y,
            to.width,
            to.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }
}

/// Tauri's own `hide` does nothing to a window that it didn't show.
#[cfg(target_os = "windows")]
fn hide_window(window: &WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: a window that has closed only makes this fail.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

/// `scale` is that of the microphone's screen. A Mac would take pixels for those
/// of the screen that the card was on last.
#[cfg(not(target_os = "windows"))]
fn show_window(window: &WebviewWindow, to: Rect, scale: f64) {
    let points = |pixels: i32| f64::from(pixels) / scale;
    let _ = window.set_size(LogicalSize::new(points(to.width), points(to.height)));
    let _ = window.set_position(tauri::LogicalPosition::new(points(to.x), points(to.y)));
    #[cfg(target_os = "macos")]
    crate::mac_panel::show(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window.show();
}

#[cfg(not(target_os = "windows"))]
fn hide_window(window: &WebviewWindow) {
    let _ = window.hide();
}

/// Windows' own text size, which makes the page's words that much larger.
fn text_scale() -> f64 {
    #[cfg(target_os = "windows")]
    return crate::overlay::windows_text_scale_factor();
    #[cfg(not(target_os = "windows"))]
    1.0
}

// --- Commands, for the card's page ------------------------------------------

/// The card to show, if any.
#[tauri::command]
#[specta::specta]
pub fn current_card() -> Option<Card> {
    *shown()
}

/// The page has drawn the card, `height` CSS pixels tall: puts the window
/// beside the microphone, at that size.
#[tauri::command]
#[specta::specta]
pub fn place_card(app: AppHandle, height: f64) {
    if shown().is_none() {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let height = height.clamp(40.0, 400.0);
        move_beside_mic(&app, &window, |scale| {
            let scale = scale * text_scale();
            (
                (WIDTH * scale).ceil() as i32,
                (height * scale).ceil() as i32,
            )
        });
    }
}

/// The card's button was pressed. Ignored if the card has changed since.
#[tauri::command]
#[specta::specta]
pub fn press_card_button(app: AppHandle, button: CardButton) {
    if shown().is_none_or(|card| card.button != Some(button)) {
        return;
    }
    match button {
        CardButton::PasteAgain => crate::paste_last::paste_again(&app),
        CardButton::BringBack | CardButton::TryAgain => crate::bring_back::request(&app),
        CardButton::Microphone => {
            dismiss_card(app.clone());
            crate::show_main_window(&app);
            let _ = app.emit_to("main", MICROPHONE_SETTINGS_EVENT, ());
        }
    }
}

/// Closes the card, and ends the notice behind it.
#[tauri::command]
#[specta::specta]
pub fn dismiss_card(app: AppHandle) {
    let text = shown().map(|card| card.text);
    if text == Some(CardText::Message(Message::CheckWords)) {
        crate::second_typist::forget(&app);
    } else {
        close(&app);
    }
    notices::clear(&app, NoticeSource::Dictation);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_again_is_offered_only_when_nothing_went_in() {
        use CardButton::{Microphone, PasteAgain};
        for (code, button) in [
            (NoticeCode::PasteFailed, Some(PasteAgain)),
            (NoticeCode::PasteBlockedElevated, Some(PasteAgain)),
            (NoticeCode::PasteLastNeedsClick, Some(PasteAgain)),
            // Part of the text, or none that is held.
            (NoticeCode::TypingStopped, None),
            (NoticeCode::NothingHeld, None),
            (NoticeCode::TranscriptionFailed, None),
            (NoticeCode::NoWordsHeard, Some(Microphone)),
            (NoticeCode::MicrophoneSilent, Some(Microphone)),
            (NoticeCode::MicrophoneStopped, Some(Microphone)),
            // Settings can't help: Windows is blocking it.
            (NoticeCode::MicPermissionDenied, None),
        ] {
            let card = Card::for_notice(code, false);
            assert_eq!(card.button, button, "{code:?}");
        }
    }

    #[test]
    fn try_again_is_offered_only_while_the_recording_is_held() {
        use CardButton::{BringBack, TryAgain};
        for (code, button) in [
            (NoticeCode::TranscriptionFailed, TryAgain),
            (NoticeCode::TranscriptionOutOfMemory, TryAgain),
            (NoticeCode::BringBackNeedsClick, BringBack),
        ] {
            assert_eq!(Card::for_notice(code, true).button, Some(button));
            assert_eq!(Card::for_notice(code, false).button, None, "{code:?}");
        }
        // Held from before, and nothing to do with this failure.
        assert_eq!(
            Card::for_notice(NoticeCode::PasteFailed, true).button,
            Some(CardButton::PasteAgain)
        );
    }

    #[test]
    fn a_tap_by_mistake_says_nothing() {
        for (ms, silent, cut_short, expected) in [
            (0, false, false, None),
            (300, false, false, None),
            (999, true, true, None),
            (1000, false, false, Some(NoticeCode::NoWordsHeard)),
            (5000, true, false, Some(NoticeCode::MicrophoneSilent)),
            (5000, true, true, Some(NoticeCode::MicrophoneStopped)),
        ] {
            assert_eq!(
                nothing_heard(Duration::from_millis(ms), silent, cut_short),
                expected,
                "{ms} ms, silent {silent}, cut short {cut_short}"
            );
        }
    }

    #[test]
    fn the_card_stays_beside_the_microphone_and_on_the_screen() {
        let screen = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        // A second screen, left of the first and higher up.
        let second = Rect {
            x: -1280,
            y: -200,
            width: 1280,
            height: 984,
        };
        for (name, (x, y), screen, expected) in [
            ("bottom right", (1822, 964), screen, (1550, 896)),
            ("bottom left", (10, 964), screen, (92, 896)),
            ("top", (1822, 5), screen, (1550, 0)),
            ("behind the taskbar", (1822, 1020), screen, (1550, 920)),
            ("second screen", (-1270, -190), second, (-1188, -200)),
        ] {
            let mic = Rect {
                x,
                y,
                width: 74,
                height: 52,
            };
            assert_eq!(beside(mic, (264, 120), 8, screen), expected, "{name}");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "needs a Windows desktop"]
    fn showing_leaves_the_app_in_front() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetForegroundWindow, GetWindowRect, IsWindowVisible,
            WINDOW_EX_STYLE, WS_POPUP,
        };
        let to = Rect {
            x: 100,
            y: 120,
            width: 264,
            height: 120,
        };
        // SAFETY: plain calls on a window made and destroyed here.
        unsafe {
            let (class, title) = (w!("STATIC"), w!("card test"));
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                title,
                WS_POPUP,
                0,
                0,
                50,
                50,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let before = GetForegroundWindow();
            show_without_focus(hwnd, to).unwrap();
            let after = GetForegroundWindow();
            let visible = IsWindowVisible(hwnd).as_bool();
            let mut rect = Default::default();
            GetWindowRect(hwnd, &mut rect).unwrap();
            DestroyWindow(hwnd).unwrap();
            assert_eq!(before, after);
            assert!(visible);
            assert_eq!((rect.left, rect.top), (100, 120));
            assert_eq!((rect.right, rect.bottom), (364, 240));
        }
    }
}
