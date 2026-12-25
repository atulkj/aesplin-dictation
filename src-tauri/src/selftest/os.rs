//! What the self-test asks Windows directly, so that it doesn't take the app's
//! own word for what is on screen. Thin calls only.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use super::Rect;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_DIBV5, CF_UNICODETEXT};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    BlockInput, GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    EnumWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
    GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostQuitMessage, RegisterClassW, SendMessageTimeoutW, SetCursorPos, SetForegroundWindow,
    GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, HWND_MESSAGE, MSG,
    SMTO_ABORTIFHUNG, SM_CXSCREEN, SM_CYSCREEN, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DESTROYCLIPBOARD,
    WM_GETTEXT, WM_RENDERFORMAT, WM_SETTEXT, WNDCLASSW,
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

/// The visible top-level window whose title contains `title`.
pub fn window_titled(title: &str) -> Option<isize> {
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        let (title, found) = &mut *(search.0 as *mut (&str, Option<isize>));
        let mut text = [0u16; 256];
        let length = GetWindowTextW(window, &mut text).max(0) as usize;
        if IsWindowVisible(window).as_bool()
            && String::from_utf16_lossy(&text[..length]).contains(*title)
        {
            *found = Some(window.0 as isize);
        }
        found.is_none().into()
    }
    let mut search = (title, None);
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&mut search as *mut _ as isize)) };
    search.1
}

/// Keeps everyone else from opening the clipboard for `time`.
pub fn hold_clipboard_open(time: Duration) -> Result<(), String> {
    unsafe {
        for _ in 0..200 {
            if OpenClipboard(None).is_ok() {
                std::thread::sleep(time);
                let _ = CloseClipboard();
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    Err("the test couldn't open the clipboard".into())
}

/// What is on the clipboard, by name, with the value of each marker. Asks for no
/// text, so it doesn't count as reading it.
pub fn clipboard_formats() -> Result<Vec<String>, String> {
    unsafe {
        let opened = (0..200).any(|_| {
            OpenClipboard(None).is_ok() || {
                std::thread::sleep(Duration::from_millis(1));
                false
            }
        });
        if !opened {
            return Err("the test couldn't open the clipboard".into());
        }
        let (mut formats, mut format) = (Vec::new(), 0);
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            let mut name = [0u16; 128];
            let length = GetClipboardFormatNameW(format, &mut name).max(0) as usize;
            let name = String::from_utf16_lossy(&name[..length]);
            formats.push(if name.starts_with("Can") || name.starts_with("Exclude") {
                let value = GetClipboardData(format).ok().and_then(|data| {
                    let data = HGLOBAL(data.0);
                    let at = GlobalLock(data) as *const u32;
                    let value = (!at.is_null()).then(|| *at);
                    let _ = GlobalUnlock(data);
                    value
                });
                format!("{name}={value:?}")
            } else if name.is_empty() {
                format!("#{format}")
            } else {
                name
            });
        }
        let _ = CloseClipboard();
        Ok(formats)
    }
}

pub fn clear_clipboard() -> Result<(), String> {
    with_clipboard(|clipboard| clipboard.clear())
}

pub fn write_formatted(text: &str, html: &str) -> Result<(), String> {
    with_clipboard(|clipboard| clipboard.set().html(html, Some(text)))
}

/// A picture of 40 by 30, all in one colour.
const COLOUR: [u8; 4] = [200, 30, 90, 255];

pub fn write_picture() -> Result<(), String> {
    with_clipboard(|clipboard| {
        clipboard.set_image(arboard::ImageData {
            width: 40,
            height: 30,
            bytes: COLOUR.repeat(40 * 30).into(),
        })
    })
}

/// The forms of the picture on the clipboard, each with its size and a checksum.
pub fn picture_forms() -> Result<Vec<String>, String> {
    unsafe {
        let opened = (0..200).any(|_| {
            OpenClipboard(None).is_ok() || {
                std::thread::sleep(Duration::from_millis(1));
                false
            }
        });
        if !opened {
            return Err("the test couldn't open the clipboard".into());
        }
        let png = RegisterClipboardFormatW(w!("PNG"));
        let mut forms = Vec::new();
        for (name, format) in [
            ("PNG", png),
            ("DIB", CF_DIB.0 as u32),
            ("DIBV5", CF_DIBV5.0 as u32),
        ] {
            let Ok(data) = GetClipboardData(format) else {
                continue;
            };
            let data = HGLOBAL(data.0);
            let at = GlobalLock(data) as *const u8;
            if !at.is_null() {
                let bytes = std::slice::from_raw_parts(at, GlobalSize(data));
                let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
                    (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
                });
                forms.push(format!("{name} {} bytes {sum:x}", bytes.len()));
                let _ = GlobalUnlock(data);
            }
        }
        if IsClipboardFormatAvailable(CF_BITMAP.0 as u32).is_ok() {
            forms.push("a bitmap".into());
        }
        let _ = CloseClipboard();
        Ok(forms)
    }
}

/// Stops every other thread's keys and clicks, as Windows does for some screens.
pub fn refuse_input(refuse: bool) -> bool {
    unsafe { BlockInput(refuse) }.is_ok()
}

static SLOW_TEXT: Mutex<String> = Mutex::new(String::new());
static SLOW_BY: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// How many forms of the slow text were asked for.
pub fn asked() -> usize {
    ASKED.load(Ordering::SeqCst)
}

/// Offers `text` as a remote session does: in ten forms, and each takes `by` to
/// come once it is asked for.
pub fn offer_slowly(text: &str, by: Duration) -> Result<(), String> {
    unsafe extern "system" fn answer(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_RENDERFORMAT => {
                ASKED.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(SLOW_BY.load(Ordering::SeqCst)));
                let text = SLOW_TEXT.lock().unwrap_or_else(|e| e.into_inner());
                let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
                if let Ok(data) = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2) {
                    let to = GlobalLock(data) as *mut u16;
                    std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
                    let _ = GlobalUnlock(data);
                    let _ = SetClipboardData(wparam.0 as u32, Some(HANDLE(data.0)));
                }
                LRESULT(0)
            }
            WM_DESTROYCLIPBOARD => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
    *SLOW_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = text.to_string();
    SLOW_BY.store(by.as_millis() as u64, Ordering::SeqCst);
    ASKED.store(0, Ordering::SeqCst);
    let (sender, ready) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(answer),
            lpszClassName: w!("SelfTestSlowClipboard"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("SelfTestSlowClipboard"),
            w!(""),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        );
        let Ok(window) = window else {
            let _ = sender.send(Err("no window for the slow clipboard".to_string()));
            return;
        };
        let opened = (0..200).any(|_| {
            OpenClipboard(Some(window)).is_ok() || {
                std::thread::sleep(Duration::from_millis(5));
                false
            }
        });
        if !opened {
            let _ = sender.send(Err("the test couldn't open the clipboard".to_string()));
            return;
        }
        let _ = EmptyClipboard();
        let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, None);
        for form in 1..10 {
            let name = HSTRING::from(format!("Slow form {form}"));
            let _ = SetClipboardData(RegisterClipboardFormatW(&name), None);
        }
        let _ = CloseClipboard();
        let _ = sender.send(Ok(()));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
        let _ = DestroyWindow(window);
    });
    ready
        .recv()
        .unwrap_or_else(|_| Err("the slow clipboard's thread died".into()))
}
