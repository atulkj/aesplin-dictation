//! Aesplin: a small dot beside the text cursor while dictating (off by default).
//! It has the floating microphone's colours: grey until sound arrives, red while
//! listening, amber while writing. Gone otherwise. This is its Windows half and
//! what both share; `mac_dot` is the Mac's.
//!
//! Rules:
//! - It sits just above and to the right of the text cursor, never over the
//!   text to its left, and follows the cursor, into another window too: the
//!   text goes where the cursor is.
//! - No cursor found, no dot: Citrix, Remote Desktop, password boxes and pages
//!   that are only being read. The floating microphone shows the state there.
//! - Windows is asked where the cursor is first. Only apps that draw their own
//!   (browsers) are asked through UI Automation, and only while listening, so
//!   the read `caret_context` makes just before the text goes in never waits
//!   behind this one. While writing, the dot stays where such an app last said,
//!   and goes at the next key or mouse move, since the cursor may have moved.
//! - An app that takes longer than `TOO_SLOW` isn't asked again in that
//!   dictation, and the dot goes.
//!
//! It never slows a dictation: `show` only passes on the new state. The window
//! has one thread and UI Automation another, so an app that hangs can't keep
//! the dot on screen. Between dictations both threads sleep and there is no
//! window; with the switch off there are no threads either.
//!
//! Privacy: it reads where the cursor is, never the text.

// Other systems only run the tests of the decisions below.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::mic_light::Light;
use crate::settings::{get_settings, write_settings};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// How often the dot catches up with the cursor.
pub(crate) const FOLLOW_EVERY: Duration = Duration::from_millis(75);
/// How often an app is asked through UI Automation.
const ASK_EVERY: Duration = Duration::from_millis(300);
pub(crate) const TOO_SLOW: Duration = Duration::from_millis(150);
/// How long letting go of the shortcut's keys may take.
pub(crate) const LETTING_GO: Duration = Duration::from_millis(300);

/// Sizes at 100% scaling: the dot with its white ring, the ring, the gap to
/// the right of the cursor, and how far the dot reaches below the cursor's top.
pub(crate) const SIZE: i32 = 17;
pub(crate) const RING: i32 = 2;
const GAP: i32 = 2;
const OVERLAP: i32 = 5;

/// Shorter cursors are stand-ins some apps give Windows while drawing the real
/// one themselves.
const MIN_CARET_HEIGHT: i32 = 4;

/// Starts or stops the dot to match the setting.
pub fn sync(app: &AppHandle) {
    let on = get_settings(app).cursor_dot;
    #[cfg(windows)]
    win::switch(on);
    #[cfg(target_os = "macos")]
    crate::mac_dot::switch(app, on);
    #[cfg(target_os = "linux")]
    let _ = on;
}

/// Called by `mic_light` when the light changes, first before recording starts.
/// Only passes it on.
pub fn show(state: Light) {
    #[cfg(windows)]
    win::show(state);
    #[cfg(target_os = "macos")]
    crate::mac_dot::show(state);
    #[cfg(target_os = "linux")]
    let _ = state;
}

/// Turns the dot beside the cursor on or off.
#[tauri::command]
#[specta::specta]
pub fn change_cursor_dot_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.cursor_dot = enabled;
    write_settings(&app, settings);
    sync(&app);
}

/// A rectangle in physical screen pixels. Screens left of or above the main
/// one have negative positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Where the dot goes: the top-left corner and size of its square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spot {
    pub x: i32,
    pub y: i32,
    pub size: i32,
}

/// The same as in `floating-mic.css`.
pub(crate) fn colour(state: Light) -> Option<[u8; 3]> {
    match state {
        Light::Ready => None,
        Light::GettingReady | Light::NoSound => Some([0x7b, 0x86, 0x94]),
        Light::Listening => Some([0xdc, 0x26, 0x26]),
        Light::Writing => Some([0xd9, 0x77, 0x06]),
    }
}

/// Where the dot goes for a text cursor. `None` when the cursor isn't inside
/// the window in front, such as one scrolled out of view.
pub(crate) fn place(caret: Rect, window: Rect, monitor: Rect, dpi: u32) -> Option<Spot> {
    let x = (caret.left + caret.right) / 2;
    let y = (caret.top + caret.bottom) / 2;
    if x < window.left || x >= window.right || y < window.top || y >= window.bottom {
        return None;
    }
    let size = scale(SIZE, dpi, 96);
    let x = caret.right + scale(GAP, dpi, 96);
    if x + size <= monitor.right {
        let y = caret.top + scale(OVERLAP, dpi, 96) - size;
        return Some(Spot {
            x,
            y: y.max(monitor.top),
            size,
        });
    }
    // No room to the right: off the cursor's line, so it covers none of it.
    let above = caret.top - size;
    Some(Spot {
        x: monitor.right - size,
        y: if above >= monitor.top {
            above
        } else {
            caret.bottom
        },
        size,
    })
}

fn scale(pixels: i32, dpi: u32, from_dpi: u32) -> i32 {
    (pixels as f64 * dpi as f64 / from_dpi.max(1) as f64).round() as i32
}

/// Windows gives a cursor in its own window's pixels, which for an app that
/// doesn't know about display scaling are bigger than the screen's.
fn on_screen(caret: Rect, origin: (i32, i32), window_dpi: u32, monitor_dpi: u32) -> Rect {
    let scale = |pixels| scale(pixels, monitor_dpi, window_dpi);
    Rect {
        left: origin.0 + scale(caret.left),
        top: origin.1 + scale(caret.top),
        right: origin.0 + scale(caret.right),
        bottom: origin.1 + scale(caret.bottom),
    }
}

/// Whether a window is a password box: a Windows text box ("Edit",
/// "RICHEDIT50W", "WindowsForms10.EDIT...") with the password style.
fn is_password_box(class: &str, style: u32) -> bool {
    const ES_PASSWORD: u32 = 0x20;
    class.to_lowercase().contains("edit") && style & ES_PASSWORD != 0
}

/// The dot as premultiplied BGRA pixels: a filled circle with a white ring and
/// smooth edges.
fn draw(colour: [u8; 3], size: i32) -> Vec<u8> {
    let middle = size as f32 / 2.0;
    let inside = middle * (SIZE - 2 * RING) as f32 / SIZE as f32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let distance = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
            let within = |radius: f32| (radius - distance + 0.5).clamp(0.0, 1.0);
            let (alpha, fill) = (within(middle), within(inside));
            for channel in [colour[2], colour[1], colour[0]] {
                let mixed = channel as f32 * fill + 255.0 * (1.0 - fill);
                pixels.push((mixed * alpha).round() as u8);
            }
            pixels.push((255.0 * alpha).round() as u8);
        }
    }
    pixels
}

/// Decides when an app may be asked through UI Automation: one question at a
/// time, every `ASK_EVERY`, until one takes `TOO_SLOW`.
#[derive(Default)]
struct Asking {
    last: Option<Instant>,
    waiting: bool,
    gave_up: bool,
}

impl Asking {
    /// A new dictation tries again. A question still unanswered from the last
    /// one keeps waiting, so nothing is ever asked behind it.
    fn new_dictation(&mut self) {
        self.gave_up = false;
    }

    fn since_last(&self, now: Instant) -> Option<Duration> {
        self.last.map(|last| now.duration_since(last))
    }

    /// Whether to ask now. Gives up when an answer is overdue.
    fn due(&mut self, now: Instant) -> bool {
        let since = self.since_last(now);
        if self.waiting && since >= Some(TOO_SLOW) {
            self.gave_up = true;
        }
        !self.waiting && !self.gave_up && since.is_none_or(|since| since >= ASK_EVERY)
    }

    fn asked(&mut self, now: Instant) {
        self.last = Some(now);
        self.waiting = true;
    }

    /// Whether the answer that just came is in time to use.
    fn answered(&mut self, now: Instant) -> bool {
        self.waiting = false;
        if self.since_last(now) >= Some(TOO_SLOW) {
            self.gave_up = true;
        }
        !self.gave_up
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use log::debug;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Mutex, MutexGuard};
    use windows::core::{w, Result, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE as PixelSize};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
        GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, SelectObject, AC_SRC_ALPHA,
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HMONITOR,
        MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::HiDpi::{
        GetDpiForMonitor, GetDpiForWindow, SetThreadDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetClassNameW, GetForegroundWindow,
        GetGUIThreadInfo, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, PeekMessageW,
        SetWindowPos, UpdateLayeredWindow, GUITHREADINFO, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
        MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, ULW_ALPHA,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };

    pub(super) const TITLE: PCWSTR = w!("Aesplin Dictation cursor dot");

    pub(super) enum Msg {
        State(Light),
        /// UI Automation's answer: the cursor, if there is one, in the window
        /// that was in front when it was asked.
        Caret(isize, Option<Rect>),
        Off,
    }

    /// The dot's thread, while the switch is on. Locked only to send to it.
    static DOT: Mutex<Option<Sender<Msg>>> = Mutex::new(None);
    /// Set while the UI Automation thread exists. One stuck in a hung app is
    /// left to finish, and no other is started behind it.
    pub(super) static UIA_RUNNING: AtomicBool = AtomicBool::new(false);

    fn dot() -> MutexGuard<'static, Option<Sender<Msg>>> {
        DOT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn show(state: Light) {
        if let Some(dot) = dot().as_ref() {
            let _ = dot.send(Msg::State(state));
        }
    }

    pub fn switch(on: bool) {
        let mut dot = dot();
        if on == dot.is_some() {
            return;
        }
        match dot.take() {
            Some(running) => drop(running.send(Msg::Off)),
            None => *dot = start(),
        }
    }

    pub(super) fn start() -> Option<Sender<Msg>> {
        let (sender, messages) = mpsc::channel();
        let (asks, asked) = mpsc::channel();
        if !UIA_RUNNING.swap(true, Ordering::SeqCst) {
            let answers = sender.clone();
            let spawned = std::thread::Builder::new()
                .name("cursor-dot-uia".into())
                .spawn(move || {
                    if let Err(e) = uia::answer(asked, answers) {
                        debug!("UI Automation isn't available for the cursor dot: {e}");
                    }
                    UIA_RUNNING.store(false, Ordering::SeqCst);
                });
            if spawned.is_err() {
                UIA_RUNNING.store(false, Ordering::SeqCst);
            }
        }
        match std::thread::Builder::new()
            .name("cursor-dot".into())
            .spawn(move || run(messages, asks))
        {
            Ok(_) => Some(sender),
            Err(e) => {
                debug!("Couldn't start the cursor dot: {e}");
                None
            }
        }
    }

    /// The dot's thread. It never waits for another app: UI Automation's
    /// answers arrive as messages.
    pub(super) fn run(messages: Receiver<Msg>, asks: Sender<isize>) {
        // Real screen pixels, whatever the rest of the process uses.
        // SAFETY: changes this thread only.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let mut state = Light::Ready;
        let mut asking = Asking::default();
        let mut answer: Option<(isize, Rect)> = None;
        let mut dot: Option<Dot> = None;
        let mut stopped = Instant::now();
        let mut input_at_stop = 0;
        loop {
            let message = if state == Light::Ready {
                messages.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                messages.recv_timeout(FOLLOW_EVERY)
            };
            match message {
                Ok(Msg::State(new)) => {
                    if new == Light::GettingReady {
                        asking.new_dictation();
                        answer = None;
                    }
                    stopped = Instant::now();
                    state = new;
                }
                Ok(Msg::Caret(window, caret)) => {
                    let in_time = asking.answered(Instant::now());
                    answer = caret.filter(|_| in_time).map(|caret| (window, caret));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Msg::Off) | Err(RecvTimeoutError::Disconnected) => return,
            }
            let Some(colour) = colour(state) else {
                dot = None;
                continue;
            };

            // SAFETY: plain calls about windows, all from this thread.
            let spot = unsafe {
                let front = GetForegroundWindow();
                let now = Instant::now();
                let due = asking.due(now);
                // While writing nothing is asked, so after a click or a key the
                // last answer may be another field.
                if now - stopped < LETTING_GO {
                    input_at_stop = last_input();
                }
                let moved = state == Light::Writing && last_input() != input_at_stop;
                if asking.gave_up || moved {
                    answer = None;
                }
                let caret = match system_caret() {
                    SystemCaret::At(caret) => {
                        answer = None;
                        Some(caret)
                    }
                    SystemCaret::Password => None,
                    SystemCaret::Unknown => {
                        let listening = state != Light::Writing;
                        if listening && due && asks.send(front.0 as isize).is_ok() {
                            asking.asked(now);
                        }
                        answer
                            .filter(|(window, _)| *window == front.0 as isize)
                            .map(|(_, caret)| caret)
                    }
                };
                caret.and_then(|caret| spot_in_front(caret, front))
            };
            match spot {
                None => dot = None,
                Some(spot) => {
                    if dot.is_none() {
                        dot = Dot::new();
                    }
                    if let Some(dot) = dot.as_mut() {
                        dot.show(spot, colour);
                    }
                }
            }
            // Windows sometimes messages every window and expects an answer.
            // SAFETY: handles this thread's own messages.
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        }
    }

    /// When the keyboard or mouse was last used, on Windows' own clock.
    fn last_input() -> u32 {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: it only fills in `info`.
        let _ = unsafe { GetLastInputInfo(&mut info) };
        info.dwTime
    }

    pub(super) enum SystemCaret {
        At(Rect),
        Password,
        Unknown,
    }

    /// The text cursor Windows keeps for the app in front. It answers from its
    /// own records, so a hung app doesn't hold this up.
    pub(super) unsafe fn system_caret() -> SystemCaret {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut info).is_err() || info.hwndCaret.is_invalid() {
            return SystemCaret::Unknown;
        }
        let window = info.hwndCaret;
        let mut class = [0u16; 64];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        if is_password_box(&class, GetWindowLongW(window, GWL_STYLE) as u32) {
            return SystemCaret::Password;
        }
        let caret = Rect::from(info.rcCaret);
        let mut origin = POINT::default();
        if caret.bottom - caret.top < MIN_CARET_HEIGHT
            || !ClientToScreen(window, &mut origin).as_bool()
        {
            return SystemCaret::Unknown;
        }
        let monitor_dpi = dpi(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
        SystemCaret::At(on_screen(
            caret,
            (origin.x, origin.y),
            GetDpiForWindow(window),
            monitor_dpi,
        ))
    }

    /// Where the dot goes, unless the window in front is the floating
    /// microphone: Aesplin's only windows that never take the keyboard are it
    /// and the recording pill.
    unsafe fn spot_in_front(caret: Rect, front: HWND) -> Option<Spot> {
        let mut process = 0;
        GetWindowThreadProcessId(front, Some(&mut process));
        let style = GetWindowLongW(front, GWL_EXSTYLE) as u32;
        if process == GetCurrentProcessId() && style & WS_EX_NOACTIVATE.0 != 0 {
            return None;
        }
        let mut window = RECT::default();
        GetWindowRect(front, &mut window).ok()?;
        let monitor = MonitorFromRect(&caret.into(), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        place(caret, window.into(), info.rcMonitor.into(), dpi(monitor))
    }

    unsafe fn dpi(monitor: HMONITOR) -> u32 {
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        x
    }

    impl From<RECT> for Rect {
        fn from(r: RECT) -> Self {
            Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        }
    }

    impl From<Rect> for RECT {
        fn from(r: Rect) -> Self {
            RECT {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        }
    }

    /// The dot's window: above everything, clicks go through it, and it never
    /// takes the keyboard. Dropping it takes the dot off the screen.
    struct Dot {
        window: HWND,
        shown: Option<(Spot, [u8; 3])>,
    }

    impl Dot {
        fn new() -> Option<Self> {
            // SAFETY: "Static" is a window class every Windows has.
            let window = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    w!("Static"),
                    TITLE,
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
            };
            match window {
                Ok(window) => Some(Self {
                    window,
                    shown: None,
                }),
                Err(e) => {
                    debug!("Couldn't create the cursor dot: {e}");
                    None
                }
            }
        }

        fn show(&mut self, spot: Spot, colour: [u8; 3]) {
            if self.shown == Some((spot, colour)) {
                return;
            }
            // SAFETY: the window belongs to this thread.
            match unsafe { self.paint(spot, colour) } {
                Ok(()) => self.shown = Some((spot, colour)),
                Err(e) => debug!("Couldn't draw the cursor dot: {e}"),
            }
        }

        unsafe fn paint(&self, spot: Spot, colour: [u8; 3]) -> Result<()> {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: spot.size,
                    biHeight: -spot.size, // the first row is the top one
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let pixels = draw(colour, spot.size);
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            let canvas = CreateCompatibleDC(None);
            let previous = SelectObject(canvas, bitmap.into());
            let painted = UpdateLayeredWindow(
                self.window,
                None,
                Some(&POINT {
                    x: spot.x,
                    y: spot.y,
                }),
                Some(&PixelSize {
                    cx: spot.size,
                    cy: spot.size,
                }),
                Some(canvas),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                }),
                ULW_ALPHA,
            );
            SelectObject(canvas, previous);
            let _ = DeleteDC(canvas);
            let _ = DeleteObject(bitmap.into());
            painted?;
            SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }

    impl Drop for Dot {
        fn drop(&mut self) {
            // SAFETY: made on, and dropped by, the dot's thread.
            let _ = unsafe { DestroyWindow(self.window) };
        }
    }

    /// Finds the cursor through Windows UI Automation, the interface screen
    /// readers use, for apps that draw their own cursor.
    pub(super) mod uia {
        use super::*;
        use windows::core::BOOL;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };
        use windows::Win32::System::Ole::SafeArrayDestroy;
        use windows::Win32::UI::Accessibility::{
            CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
            IUIAutomationTextPattern2, IUIAutomationTextRange, IUIAutomationValuePattern,
            TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
            UIA_TextPattern2Id, UIA_TextPatternId, UIA_ValuePatternId,
        };

        /// Answers questions one at a time until the dot's thread ends.
        pub fn answer(asked: Receiver<isize>, answers: Sender<Msg>) -> Result<()> {
            with_reader(|reader| {
                while let Ok(window) = asked.recv() {
                    let _ = answers.send(Msg::Caret(window, reader.caret()));
                }
            })
        }

        /// Runs `work` with COM set up on this thread, which must have none.
        pub fn with_reader(work: impl FnOnce(&Reader)) -> Result<()> {
            // SAFETY: COM is set up and torn down on this thread only, and
            // every interface is released before it is torn down.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                let done = Reader::new().map(|reader| work(&reader));
                CoUninitialize();
                done
            }
        }

        pub struct Reader(IUIAutomation2);

        impl Reader {
            unsafe fn new() -> Result<Self> {
                let automation: IUIAutomation2 =
                    CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
                // Best effort: a call that takes longer is ignored anyway.
                let _ = automation.SetConnectionTimeout(TOO_SLOW.as_millis() as u32);
                let _ = automation.SetTransactionTimeout(TOO_SLOW.as_millis() as u32);
                Ok(Self(automation))
            }

            /// The cursor in the focused text box, on screen.
            pub fn caret(&self) -> Option<Rect> {
                // SAFETY: only made inside `with_reader`, with COM set up.
                unsafe { self.find() }.ok().flatten()
            }

            unsafe fn find(&self) -> Result<Option<Rect>> {
                let element = self.0.GetFocusedElement()?;
                if element.CurrentIsPassword()?.as_bool() {
                    return Ok(None);
                }
                // A web page or document that is only being read.
                if let Ok(value) =
                    element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                {
                    if value.CurrentIsReadOnly()?.as_bool() {
                        return Ok(None);
                    }
                }
                let Some(cursor) = cursor_range(&element)? else {
                    return Ok(None);
                };
                if let Some(cursor) = self.rects(&cursor)?.first() {
                    return Ok(Some(edge(cursor.left, *cursor)));
                }
                // Most apps give an empty range no rectangle, so take the edge
                // of the character after the cursor, or of the one before it.
                let after = cursor.Clone()?;
                let has_after = after.MoveEndpointByUnit(
                    TextPatternRangeEndpoint_End,
                    TextUnit_Character,
                    1,
                )?;
                if has_after != 0 {
                    if let Some(after) = self.rects(&after)?.first() {
                        return Ok(Some(edge(after.left, *after)));
                    }
                }
                let before = cursor.Clone()?;
                let has_before = before.MoveEndpointByUnit(
                    TextPatternRangeEndpoint_Start,
                    TextUnit_Character,
                    -1,
                )?;
                if has_before != 0 {
                    return Ok(self.rects(&before)?.last().map(|r| edge(r.right, *r)));
                }
                if has_after != 0 {
                    return Ok(None);
                }
                // An empty box: the cursor is at its start.
                let empty = Rect::from(element.CurrentBoundingRectangle()?);
                Ok(Some(edge(empty.left, empty)).filter(|r| r.bottom > r.top))
            }

            unsafe fn rects(&self, range: &IUIAutomationTextRange) -> Result<Vec<Rect>> {
                let array = range.GetBoundingRectangles()?;
                if array.is_null() {
                    return Ok(Vec::new());
                }
                let mut list: *mut RECT = std::ptr::null_mut();
                let count = self.0.SafeArrayToRectNativeArray(array, &mut list);
                let _ = SafeArrayDestroy(array);
                if list.is_null() {
                    return Ok(Vec::new());
                }
                let rects = std::slice::from_raw_parts(list, count.unwrap_or(0).max(0) as usize)
                    .iter()
                    .map(|r| Rect::from(*r))
                    .filter(|r| r.bottom > r.top)
                    .collect();
                CoTaskMemFree(Some(list as *const _));
                Ok(rects)
            }
        }

        /// A cursor at `x`, as tall as `r`.
        fn edge(x: i32, r: Rect) -> Rect {
            Rect {
                left: x,
                right: x,
                ..r
            }
        }

        /// The empty range at the cursor, or at the end of the selection.
        unsafe fn cursor_range(
            element: &IUIAutomationElement,
        ) -> Result<Option<IUIAutomationTextRange>> {
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            {
                if let Ok(cursor) = pattern.GetCaretRange(&mut BOOL::default()) {
                    return Ok(Some(cursor));
                }
            }
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            {
                let selection = pattern.GetSelection()?;
                if selection.Length()? > 0 {
                    let cursor = selection.GetElement(0)?;
                    cursor.MoveEndpointByRange(
                        TextPatternRangeEndpoint_Start,
                        &cursor.Clone()?,
                        TextPatternRangeEndpoint_End,
                    )?;
                    return Ok(Some(cursor));
                }
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn goes_above_and_right_of_the_cursor() {
        let screen = rect(0, 0, 1920, 1080);
        let left_screen = rect(-2560, -200, 0, 1240);
        let spot = |x, y, size| Some(Spot { x, y, size });
        // (cursor, window in front, screen, DPI, dot)
        let cases = [
            (
                rect(500, 300, 501, 318),
                screen,
                screen,
                96,
                spot(503, 288, 17),
            ),
            // 150% scaling: everything is half as big again.
            (
                rect(500, 300, 501, 318),
                screen,
                screen,
                144,
                spot(504, 282, 26),
            ),
            // A screen left of and above the main one.
            (
                rect(-900, -100, -899, -80),
                rect(-1200, -150, -400, 500),
                left_screen,
                96,
                spot(-897, -112, 17),
            ),
            // At the top of the screen it stays on it.
            (rect(500, 2, 501, 20), screen, screen, 96, spot(503, 0, 17)),
            // At the right of the screen: the line above, or below at the top.
            (
                rect(1910, 300, 1911, 318),
                screen,
                screen,
                96,
                spot(1903, 283, 17),
            ),
            (
                rect(1910, 2, 1911, 20),
                screen,
                screen,
                96,
                spot(1903, 20, 17),
            ),
            // Outside the window in front.
            (
                rect(500, 300, 501, 318),
                rect(0, 0, 400, 400),
                screen,
                96,
                None,
            ),
            (
                rect(300, 500, 301, 518),
                rect(0, 0, 400, 400),
                screen,
                96,
                None,
            ),
        ];
        for (caret, window, monitor, dpi, expected) in cases {
            assert_eq!(place(caret, window, monitor, dpi), expected, "{caret:?}");
        }
    }

    #[test]
    fn never_covers_the_text_left_of_the_cursor() {
        let screen = rect(-1920, 0, 0, 1080);
        for dpi in [96, 120, 144, 192, 288] {
            for x in (-1920..0).step_by(7) {
                for top in [0, 3, 40, 1050] {
                    let caret = rect(x, top, x + 1, top + 20);
                    let dot = place(caret, screen, screen, dpi).unwrap();
                    let right_of_it = dot.x > caret.right;
                    let off_its_line = dot.y + dot.size <= top || dot.y >= caret.bottom;
                    assert!(right_of_it || off_its_line, "{caret:?} {dot:?}");
                    assert!(dot.x + dot.size <= 0 && dot.y >= 0, "{caret:?} {dot:?}");
                }
            }
        }
    }

    #[test]
    fn scales_the_cursor_of_apps_that_ignore_display_scaling() {
        let caret = rect(10, 20, 11, 36);
        assert_eq!(
            on_screen(caret, (100, 200), 144, 144),
            rect(110, 220, 111, 236)
        );
        assert_eq!(
            on_screen(caret, (-100, 200), 96, 144),
            rect(-85, 230, -83, 254)
        );
    }

    #[test]
    fn knows_a_password_box() {
        for (class, style, expected) in [
            ("Edit", 0x5000_0020, true),
            (
                "WindowsForms10.EDIT.app.0.141b42a_r6_ad1",
                0x5601_0020,
                true,
            ),
            ("RICHEDIT50W", 0x20, true),
            ("Edit", 0x5000_0000, false),
            // The same bit means something else to other windows.
            ("_WwG", 0x5000_0020, false),
        ] {
            assert_eq!(is_password_box(class, style), expected, "{class}");
        }
    }

    #[test]
    fn asks_one_question_at_a_time_until_one_is_slow() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut asking = Asking::default();
        assert!(asking.due(at(0)));
        asking.asked(at(0));
        assert!(!asking.due(at(75)), "waiting for the answer");
        assert!(asking.answered(at(80)));
        assert!(!asking.due(at(225)), "too soon");
        assert!(asking.due(at(300)));

        // The app hangs: overdue, and not asked again.
        asking.asked(at(300));
        assert!(!asking.due(at(450)));
        assert!(asking.gave_up);
        assert!(!asking.due(at(900)));

        // Still hung in the next dictation: nothing is asked behind it.
        asking.new_dictation();
        assert!(!asking.due(at(5000)));
        assert!(asking.gave_up);
        assert!(!asking.answered(at(6000)), "far too late to use");
        assert!(!asking.due(at(6300)));

        // It answered in the end, so the dictation after that tries again.
        asking.new_dictation();
        assert!(asking.due(at(9000)));
    }

    #[test]
    fn a_slow_answer_is_the_last_one_in_that_dictation() {
        let start = Instant::now();
        let mut asking = Asking::default();
        asking.asked(start);
        assert!(!asking.answered(start + TOO_SLOW));
        assert!(!asking.due(start + ASK_EVERY));
    }

    #[test]
    fn draws_a_dot_with_a_white_ring() {
        let red = colour(Light::Listening).unwrap();
        for size in [17, 26, 34] {
            let pixels = draw(red, size);
            assert_eq!(pixels.len(), (size * size * 4) as usize);
            let pixel = |x: i32, y: i32| {
                let at = ((y * size + x) * 4) as usize;
                [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
            };
            assert_eq!(pixel(size / 2, size / 2), [0x26, 0x26, 0xdc, 0xff]);
            assert_eq!(pixel(0, 0), [0; 4], "clear corners");
            assert_eq!(pixel(size / 2, 1), [0xff; 4], "white ring");
            // Windows needs every colour multiplied by its alpha.
            assert!(pixels.chunks(4).all(|p| p[..3].iter().all(|c| *c <= p[3])));
            assert!(pixels.chunks(4).any(|p| p[3] > 0 && p[3] < 255), "smooth");
        }
        assert_eq!(colour(Light::Ready), None);
    }
}

/// The dot on a real Windows desktop. They take the keyboard, so run them with
/// `--test-threads=1`.
#[cfg(all(test, windows))]
mod desktop_tests {
    use super::win::{run, start, system_caret, uia, Msg, SystemCaret, TITLE, UIA_RUNNING};
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Mutex, MutexGuard};
    use std::thread::sleep;
    use windows::core::{w, BOOL, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;

    const EM_SETSEL: u32 = 0xb1;
    const ES_MULTILINE: u32 = 0x4;
    const ES_PASSWORD: u32 = 0x20;

    /// One desktop, one keyboard: one test at a time, seeing real pixels.
    fn desktop() -> MutexGuard<'static, ()> {
        static DESKTOP: Mutex<()> = Mutex::new(());
        let guard = DESKTOP.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        guard
    }

    /// A window with its own thread, closed when dropped.
    struct Window(isize);

    impl Window {
        fn open(class: PCWSTR, style: u32) -> Self {
            let class = HSTRING::from(unsafe { class.to_string() }.unwrap());
            let (sender, opened) = mpsc::channel();
            std::thread::spawn(move || unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    &class,
                    w!("one\r\ntwo\r\nSeen for "),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE | WINDOW_STYLE(style),
                    200,
                    200,
                    500,
                    300,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                sender.send(window.0 as isize).unwrap();
                let mut message = MSG::default();
                while IsWindow(Some(window)).as_bool()
                    && GetMessageW(&mut message, None, 0, 0).0 > 0
                {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            });
            let window = Window(opened.recv().unwrap());
            focus(window.hwnd());
            window
        }

        fn text_box(style: u32) -> Self {
            let window = Self::open(w!("Edit"), style);
            let end = 1000;
            unsafe {
                SendMessageW(
                    window.hwnd(),
                    EM_SETSEL,
                    Some(WPARAM(end)),
                    Some(LPARAM(end as isize)),
                )
            };
            window
        }

        fn hwnd(&self) -> HWND {
            HWND(self.0 as *mut _)
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = unsafe { PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            wait(2000, || {
                (!unsafe { IsWindow(Some(self.hwnd())) }.as_bool()).then_some(())
            });
        }
    }

    /// Brings a window to the front. Windows refuses this to a program in the
    /// background unless it shares its keyboard with the one in front.
    fn focus(window: HWND) {
        let focused = wait(10_000, || unsafe {
            let front = GetForegroundWindow();
            if front == window {
                return Some(());
            }
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
            let _ = AttachThreadInput(me, other, true);
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            let _ = AttachThreadInput(me, other, false);
            sleep(Duration::from_millis(50));
            None
        });
        assert!(focused.is_some(), "the test window never came to the front");
    }

    /// Polls until `check` gives something, and says how long that took.
    fn wait<T>(limit_ms: u64, mut check: impl FnMut() -> Option<T>) -> Option<(T, Duration)> {
        let start = Instant::now();
        loop {
            if let Some(found) = check() {
                return Some((found, start.elapsed()));
            }
            if start.elapsed() > Duration::from_millis(limit_ms) {
                return None;
            }
            sleep(Duration::from_millis(2));
        }
    }

    fn dot_window() -> Option<HWND> {
        unsafe { FindWindowW(w!("Static"), TITLE) }
            .ok()
            .filter(|dot| unsafe { IsWindowVisible(*dot) }.as_bool())
    }

    fn no_dot() -> Option<()> {
        dot_window().is_none().then_some(())
    }

    fn rect_of(window: HWND) -> Rect {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(window, &mut rect) }.unwrap();
        rect.into()
    }

    fn middle(r: Rect) -> POINT {
        POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        }
    }

    fn assert_inside(inner: Rect, outer: Rect) {
        let POINT { x, y } = middle(inner);
        assert!(
            x >= outer.left && x < outer.right && y >= outer.top && y < outer.bottom,
            "{inner:?} is outside {outer:?}"
        );
    }

    fn pixel_becomes(at: POINT, [r, g, b]: [u8; 3]) -> Option<Duration> {
        let expected = u32::from_le_bytes([r, g, b, 0]);
        wait(2000, || unsafe {
            let screen = GetDC(None);
            let pixel = GetPixel(screen, at.x, at.y).0;
            ReleaseDC(None, screen);
            (pixel == expected).then_some(())
        })
        .map(|(_, took)| took)
    }

    /// The dot, running as it does with the switch on.
    struct Running(Sender<Msg>);

    impl Running {
        fn start() -> Self {
            Self(start().unwrap())
        }

        fn state(&self, state: Light) {
            self.0.send(Msg::State(state)).unwrap();
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.send(Msg::Off);
            wait(3000, || (!UIA_RUNNING.load(Ordering::SeqCst)).then_some(()));
        }
    }

    /// The dot's thread with this test answering for UI Automation.
    fn run_with_fake_uia() -> (Running, Receiver<isize>) {
        let (sender, messages) = mpsc::channel();
        let (asks, asked) = mpsc::channel();
        std::thread::spawn(move || run(messages, asks));
        (Running(sender), asked)
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn finds_the_cursor_of_a_windows_text_box() {
        let _desktop = desktop();
        let window = Window::text_box(ES_MULTILINE);
        let bounds = rect_of(window.hwnd());

        let started = Instant::now();
        let mut caret = None;
        for _ in 0..100 {
            if let SystemCaret::At(found) = unsafe { system_caret() } {
                caret = Some(found);
            }
        }
        println!("GetGUIThreadInfo: {:?} a call", started.elapsed() / 100);
        let caret = caret.expect("Windows gave no cursor");
        println!("window {bounds:?}, cursor {caret:?}");
        assert_inside(caret, bounds);

        let (sender, found) = mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            uia::with_reader(|reader| {
                println!("UI Automation set-up: {:?}", started.elapsed());
                for call in 1..=5 {
                    let started = Instant::now();
                    let caret = reader.caret();
                    println!(
                        "UI Automation call {call}: {:?} {caret:?}",
                        started.elapsed()
                    );
                    let _ = sender.send(caret);
                }
            })
            .unwrap();
        });
        let by_uia = found
            .iter()
            .last()
            .flatten()
            .expect("UI Automation found no cursor");
        assert_inside(by_uia, bounds);
        assert!((by_uia.left - caret.left).abs() <= 20, "{by_uia:?}");
        assert!((by_uia.top - caret.top).abs() <= 20, "{by_uia:?}");
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn shows_beside_the_cursor_without_getting_in_the_way() {
        let _desktop = desktop();
        let window = Window::text_box(ES_MULTILINE);
        let SystemCaret::At(caret) = (unsafe { system_caret() }) else {
            panic!("Windows gave no cursor");
        };
        let running = Running::start();
        sleep(Duration::from_millis(300));
        assert_eq!(dot_window(), None, "nothing between dictations");

        running.state(Light::GettingReady);
        let (dot, took) = wait(2000, dot_window).expect("no dot while listening");
        println!("dot shown after {took:?}");
        // The dot is placed just before it is made visible.
        let place = rect_of(dot);
        println!("cursor {caret:?}, dot {place:?}");
        assert!(place.left > caret.right && place.top < caret.top);
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongW(dot, GWL_EXSTYLE) } as u32);
        for expected in [
            WS_EX_LAYERED,
            WS_EX_TRANSPARENT,
            WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST,
        ] {
            assert!(style.contains(expected), "{style:?} lacks {expected:?}");
        }
        let undisturbed = || unsafe {
            assert_eq!(GetForegroundWindow(), window.hwnd());
            let beneath = WindowFromPoint(middle(place));
            assert_eq!(GetAncestor(beneath, GA_ROOT), window.hwnd());
        };
        undisturbed();
        running.state(Light::Listening);
        let red = colour(Light::Listening).unwrap();
        let took = pixel_becomes(middle(place), red).expect("the dot isn't red");
        println!("red on screen after {took:?}");

        running.state(Light::Writing);
        let amber = colour(Light::Writing).unwrap();
        let took = pixel_becomes(middle(place), amber).expect("the dot isn't amber");
        println!("amber on screen after {took:?}");
        undisturbed();

        running.state(Light::Ready);
        let (_, took) = wait(2000, no_dot).expect("the dot stayed");
        println!("dot gone {took:?} after the dictation");
        assert!(took < Duration::from_millis(250), "{took:?}");
        assert_eq!(unsafe { GetForegroundWindow() }, window.hwnd());

        // Into another window: the dot goes along.
        running.state(Light::GettingReady);
        wait(2000, dot_window).expect("no dot in the second dictation");
        let other = Window::text_box(ES_MULTILINE);
        unsafe {
            SetWindowPos(other.hwnd(), None, 500, 400, 400, 200, SWP_NOZORDER).unwrap();
        }
        let bounds = rect_of(other.hwnd());
        wait(2000, || {
            let at = middle(rect_of(dot_window()?));
            (at.x > bounds.left && at.x < bounds.right && at.y > bounds.top).then_some(())
        })
        .expect("the dot didn't follow the cursor into the other window");
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn no_dot_in_a_password_box() {
        let _desktop = desktop();
        let _window = Window::text_box(ES_PASSWORD);
        assert!(matches!(unsafe { system_caret() }, SystemCaret::Password));
        let running = Running::start();
        running.state(Light::GettingReady);
        assert_eq!(wait(1000, dot_window), None);
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn an_app_that_hangs_loses_the_dot_and_is_not_asked_again() {
        let _desktop = desktop();
        // A window without a cursor, so the dot has to ask.
        let window = Window::open(w!("Static"), 0);
        let POINT { x, y } = middle(rect_of(window.hwnd()));
        let caret = Rect {
            left: x,
            top: y,
            right: x,
            bottom: y + 18,
        };
        let (running, asked) = run_with_fake_uia();
        running.state(Light::GettingReady);
        let limit = Duration::from_secs(2);
        let front = asked.recv_timeout(limit).expect("never asked");
        assert_eq!(front, window.0);
        running.0.send(Msg::Caret(front, Some(caret))).unwrap();
        wait(2000, dot_window).expect("no dot at the answer");

        // The next question is never answered.
        asked.recv_timeout(limit).expect("only asked once");
        let (_, took) = wait(2000, no_dot).expect("the dot stayed while the app hung");
        println!("dot gone {took:?} after the app hung");
        assert!(took < Duration::from_millis(400), "{took:?}");
        // Nor in the next dictation, and it still ends at once.
        running.state(Light::Ready);
        running.state(Light::GettingReady);
        assert!(asked.recv_timeout(Duration::from_secs(1)).is_err());
    }

    #[test]
    #[ignore = "needs a Windows desktop"]
    fn asks_nothing_while_writing() {
        let _desktop = desktop();
        let window = Window::open(w!("Static"), 0);
        let POINT { x, y } = middle(rect_of(window.hwnd()));
        let caret = Rect {
            left: x,
            top: y,
            right: x,
            bottom: y + 18,
        };
        let (running, asked) = run_with_fake_uia();
        running.state(Light::GettingReady);
        let front = asked.recv_timeout(Duration::from_secs(2)).unwrap();
        running.0.send(Msg::Caret(front, Some(caret))).unwrap();
        wait(2000, dot_window).expect("no dot at the answer");
        running.state(Light::Writing);
        assert!(asked.recv_timeout(Duration::from_secs(1)).is_err());
        assert!(dot_window().is_some(), "it stays where it was");
        running.state(Light::Ready);
        wait(250, no_dot).expect("the dot stayed");
    }

    /// Browser EMRs: a page in Edge, which draws its own cursor.
    #[test]
    #[ignore = "needs a Windows desktop"]
    fn finds_the_cursor_in_a_web_page() {
        let _desktop = desktop();
        for (title, text) in [
            ("aesplin-dot-filled", "Seen for "),
            ("aesplin-dot-empty", ""),
        ] {
            let page = Page::open(title, text);
            let window = page.window;
            let started = Instant::now();
            let (sender, found) = mpsc::channel();
            let reader = std::thread::spawn(move || {
                uia::with_reader(|reader| {
                    println!("{title}: UI Automation set-up {:?}", started.elapsed());
                    for call in 1..=40 {
                        let started = Instant::now();
                        let caret = reader.caret();
                        println!("{title}: call {call} {:?} {caret:?}", started.elapsed());
                        if call > 5 && caret.is_some() {
                            let _ = sender.send(caret);
                            break;
                        }
                        sleep(ASK_EVERY);
                    }
                })
            });
            reader.join().unwrap().unwrap();
            let caret = found.try_recv().ok().flatten();
            let caret = caret.unwrap_or_else(|| panic!("{title}: no cursor found"));
            assert_inside(caret, rect_of(window));

            // And the dot itself, as in a real dictation. The first may give
            // up while Edge wakes its accessibility support.
            focus(window);
            let running = Running::start();
            let shown = (1..=3).find(|_| {
                running.state(Light::GettingReady);
                let shown = wait(2000, dot_window);
                if let Some((dot, took)) = shown {
                    println!("{title}: dot {:?} after {took:?}", rect_of(dot));
                }
                running.state(Light::Ready);
                wait(250, no_dot).expect("the dot stayed");
                shown.is_some()
            });
            println!("{title}: shown in dictation {shown:?}");
            assert!(shown.is_some());
        }
    }

    /// TEMPORARY: what `caret_context` reads in different kinds of text box.
    #[test]
    #[ignore = "needs a Windows desktop"]
    fn reads_the_text_before_the_cursor_everywhere() {
        use crate::caret_context::{read_before_caret, wake};
        let _desktop = desktop();
        fn report(name: &str, expected: Option<&str>) {
            for _ in 0..4 {
                let started = Instant::now();
                let before = read_before_caret();
                println!("{name}: {before:?} in {:?}", started.elapsed());
                assert_eq!(before.as_deref(), expected, "{name}");
                sleep(Duration::from_millis(200));
            }
        }
        {
            let _window = Window::text_box(ES_PASSWORD);
            report("a password box", None);
        }
        {
            let _window = Window::text_box(ES_MULTILINE);
            report("Windows Edit", Some("\nSeen for "));
        }
        {
            let library = w!("Msftedit.dll");
            unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(library) }.unwrap();
            let window = Window::open(w!("RICHEDIT50W"), ES_MULTILINE);
            let end = 1000;
            unsafe {
                SendMessageW(
                    window.hwnd(),
                    EM_SETSEL,
                    Some(WPARAM(end)),
                    Some(LPARAM(end as isize)),
                )
            };
            report("RichEdit", Some("\rSeen for "));
        }
        {
            let folder = std::env::temp_dir().join("aesplin-forms");
            std::fs::create_dir_all(&folder).unwrap();
            let mut powershell = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
                .arg("../scripts/ci/selftest/box.ps1")
                .arg(&folder)
                .spawn()
                .unwrap();
            let (form, _) = wait(30_000, || window_titled("Self-test text box")).expect("no form");
            focus(form);
            sleep(Duration::from_millis(500));
            let text = HSTRING::from("Seen for");
            unsafe {
                let edit = FindWindowExW(Some(form), None, None, None).unwrap();
                SendMessageW(edit, WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize)));
                SendMessageW(edit, EM_SETSEL, Some(WPARAM(99)), Some(LPARAM(99)));
            }
            report("Windows Forms", Some("Seen for"));
            std::fs::write(folder.join("stop"), "stop").unwrap();
            let _ = powershell.wait();
            let _ = std::fs::remove_dir_all(&folder);
        }
        {
            let _page = Page::open("aesplin-context", "Seen for");
            // As when a dictation starts.
            wake();
            sleep(Duration::from_millis(1500));
            report("Edge", Some("Seen for"));
        }
    }

    /// The visible window whose title contains `title`.
    fn window_titled(title: &str) -> Option<HWND> {
        unsafe extern "system" fn check(window: HWND, search: LPARAM) -> BOOL {
            let search = &mut *(search.0 as *mut (String, Option<HWND>));
            let mut name = [0u16; 256];
            let length = GetWindowTextW(window, &mut name).max(0) as usize;
            if IsWindowVisible(window).as_bool()
                && String::from_utf16_lossy(&name[..length]).contains(&search.0)
            {
                search.1 = Some(window);
            }
            true.into()
        }
        let mut search = (title.to_string(), None);
        let _ = unsafe { EnumWindows(Some(check), LPARAM(&mut search as *mut _ as isize)) };
        search.1
    }

    /// Edge with its own empty profile, showing one text box.
    struct Page {
        edge: std::process::Child,
        folder: std::path::PathBuf,
        window: HWND,
    }

    impl Page {
        fn open(title: &str, text: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("{title}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("page.html");
            let html = format!(
                "<title>{title}</title><textarea id=t rows=8 cols=50>{text}</textarea>\
                 <script>onfocus = () => {{ t.focus(); t.setSelectionRange(99, 99) }}; onfocus()</script>"
            );
            std::fs::write(&file, html).unwrap();
            let edge = ["ProgramFiles(x86)", "ProgramFiles"]
                .iter()
                .filter_map(std::env::var_os)
                .map(|dir| std::path::Path::new(&dir).join("Microsoft/Edge/Application/msedge.exe"))
                .find(|edge| edge.exists())
                .expect("Edge isn't installed");
            let url = format!("file:///{}", file.display().to_string().replace('\\', "/"));
            let edge = std::process::Command::new(edge)
                .arg(format!("--app={url}"))
                .arg(format!("--user-data-dir={}", folder.join("edge").display()))
                // Otherwise Edge restarts itself when run as administrator.
                .args(["--no-first-run", "--do-not-de-elevate"])
                .spawn()
                .unwrap();
            let mut page = Page {
                edge,
                folder,
                window: HWND::default(),
            };
            let (window, took) = wait(30_000, || window_titled(title)).expect("no Edge window");
            println!("{title}: Edge opened in {took:?}");
            page.window = window;
            focus(window);
            page
        }
    }

    impl Drop for Page {
        fn drop(&mut self) {
            let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            sleep(Duration::from_millis(500));
            let _ = self.edge.kill();
            let _ = self.edge.wait();
            // Edge's other processes let go of the files a moment later.
            let folder = &self.folder;
            wait(5000, || std::fs::remove_dir_all(folder).ok());
        }
    }
}
