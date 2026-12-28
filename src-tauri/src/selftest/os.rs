//! What the self-test asks Windows directly, so that it doesn't take the app's
//! own word for what is on screen. Thin calls only.

use super::Rect;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
    GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    SendMessageTimeoutW, SetCursorPos, SetForegroundWindow, GUITHREADINFO, GUI_INMENUMODE,
    GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, SMTO_ABORTIFHUNG, SM_CXSCREEN, SM_CYSCREEN, WM_GETTEXT,
    WM_SETTEXT,
};

const EM_SETSEL: u32 = 0xb1;

fn hwnd(window: isize) -> HWND {
    HWND(window as *mut _)
}

/// Real screen pixels for this thread.
pub fn use_real_pixels() {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

/// A window's class, title and process, for the results file.
pub fn describe(window: isize) -> String {
    let (mut class, mut title, mut process) = ([0u16; 128], [0u16; 128], 0);
    let (class_len, title_len) = unsafe {
        GetWindowThreadProcessId(hwnd(window), Some(&mut process));
        (
            GetClassNameW(hwnd(window), &mut class).max(0) as usize,
            GetWindowTextW(hwnd(window), &mut title).max(0) as usize,
        )
    };
    format!(
        "{window:#x} class {:?} title {:?} process {process}{}",
        String::from_utf16_lossy(&class[..class_len]),
        String::from_utf16_lossy(&title[..title_len]),
        if process == std::process::id() {
            " (the app itself)"
        } else {
            ""
        }
    )
}

/// Sends a message, giving up if the window hangs.
fn send(window: isize, message: u32, wparam: usize, lparam: isize) -> Option<usize> {
    let mut answer = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd(window),
            message,
            WPARAM(wparam),
            LPARAM(lparam),
            SMTO_ABORTIFHUNG,
            2000,
            Some(&mut answer),
        )
    };
    (sent.0 != 0).then_some(answer)
}

/// The text in another process's text box, read straight from the box.
pub fn text(window: isize) -> Option<String> {
    let mut text = vec![0u16; 32 * 1024];
    let length = send(window, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)?;
    Some(String::from_utf16_lossy(&text[..length.min(text.len())]))
}

pub fn set_text(window: isize, text: &str) -> bool {
    let text = HSTRING::from(text);
    send(window, WM_SETTEXT, 0, text.as_ptr() as isize).is_some()
        && send(window, EM_SETSEL, 100_000, 100_000).is_some()
}

/// Tries once to bring a window to the front. Windows refuses this to a program
/// in the background unless it shares its keyboard with the one in front.
pub fn focus(window: isize) {
    unsafe {
        let front = GetForegroundWindow();
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
        let _ = AttachThreadInput(me, other, true);
        let _ = BringWindowToTop(hwnd(window));
        let _ = SetForegroundWindow(hwnd(window));
        let _ = AttachThreadInput(me, other, false);
    }
}

fn front_thread() -> Option<GUITHREADINFO> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(0, &mut info) }.ok()?;
    Some(info)
}

/// The text cursor of the app in front, on screen.
pub fn caret() -> Option<Rect> {
    let info = front_thread().filter(|info| !info.hwndCaret.is_invalid())?;
    let mut origin = POINT::default();
    unsafe { ClientToScreen(info.hwndCaret, &mut origin) }
        .as_bool()
        .then_some(Rect {
            left: origin.x + info.rcCaret.left,
            top: origin.y + info.rcCaret.top,
            right: origin.x + info.rcCaret.right,
            bottom: origin.y + info.rcCaret.bottom,
        })
}

/// Whether the app in front has a menu open, or is in menu mode after Alt.
pub fn in_menu() -> bool {
    let menu = GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE;
    front_thread().is_some_and(|info| info.flags.0 & menu.0 != 0)
}

/// The visible top-level window with exactly this title.
pub fn visible_window(title: &str) -> Option<isize> {
    let window = unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(title)) }.ok()?;
    unsafe { IsWindowVisible(window) }
        .as_bool()
        .then_some(window.0 as isize)
}

pub fn rect(window: isize) -> Rect {
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd(window), &mut rect) };
    Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

/// The colour on the screen itself.
pub fn pixel(x: i32, y: i32) -> [u8; 3] {
    let colour = unsafe {
        let screen = GetDC(None);
        let colour = GetPixel(screen, x, y).0;
        ReleaseDC(None, screen);
        colour
    };
    let [r, g, b, _] = colour.to_le_bytes();
    [r, g, b]
}

/// Goes up whenever anything changes the clipboard. Reading it doesn't open the
/// clipboard, so watching it can't get in the app's way.
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn with_clipboard<T>(
    mut work: impl FnMut(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, String> {
    let mut last = String::new();
    for _ in 0..20 {
        match arboard::Clipboard::new().and_then(|mut clipboard| work(&mut clipboard)) {
            Ok(done) => return Ok(done),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("the test couldn't use the clipboard: {last}"))
}

pub fn read_clipboard() -> Result<String, String> {
    with_clipboard(|clipboard| clipboard.get_text())
}

pub fn write_clipboard(text: &str) -> Result<(), String> {
    with_clipboard(|clipboard| clipboard.set_text(text))
}

pub const ALT: u16 = 0xa4;
pub const SHIFT: u16 = 0xa0;
pub const V: u16 = 0x56;

/// Presses or releases a key, as a keyboard would. False if Windows refused.
pub fn key(key: u16, down: bool) -> bool {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(key),
                wScan: unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) } as u16,
                dwFlags: if down {
                    KEYBD_EVENT_FLAGS(0)
                } else {
                    KEYEVENTF_KEYUP
                },
                ..Default::default()
            },
        },
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

pub fn is_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}

pub fn move_pointer(x: i32, y: i32) {
    let _ = unsafe { SetCursorPos(x, y) };
}

/// A real left click.
pub fn click(x: i32, y: i32) -> bool {
    move_pointer(x, y);
    std::thread::sleep(std::time::Duration::from_millis(150));
    let button = |flags: MOUSE_EVENT_FLAGS| {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 };
        std::thread::sleep(std::time::Duration::from_millis(60));
        sent
    };
    button(MOUSEEVENTF_LEFTDOWN) & button(MOUSEEVENTF_LEFTUP)
}
