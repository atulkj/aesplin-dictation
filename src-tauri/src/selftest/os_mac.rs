//! What the self-test asks macOS directly, so that it doesn't take the app's
//! own word for what is on screen. Thin calls only. An app stands for its
//! window here, by its process; Aesplin's own windows go by their number.

use super::Rect;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_core_foundation::{CFRange, CFRetained, CFRunLoop, CFString, CFType, CGPoint};
use objc2_core_graphics::*;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(process: i32) -> Option<NonNull<CFType>>;
    fn AXUIElementCreateSystemWide() -> Option<NonNull<CFType>>;
    fn AXUIElementGetPid(element: &CFType, process: &mut i32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: &CFType,
        name: &CFString,
        value: &mut Option<NonNull<CFType>>,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Option<NonNull<CFType>>;
}

fn get(element: &CFType, name: &'static str) -> Option<CFRetained<CFType>> {
    let mut value = None;
    unsafe {
        AXUIElementCopyAttributeValue(element, &CFString::from_static_str(name), &mut value);
        value.map(|value| CFRetained::from_raw(value))
    }
}

fn set(element: &CFType, name: &'static str, value: &CFType) -> bool {
    unsafe { AXUIElementSetAttributeValue(element, &CFString::from_static_str(name), value) == 0 }
}

fn app(process: isize) -> Option<CFRetained<CFType>> {
    unsafe {
        Some(CFRetained::from_raw(AXUIElementCreateApplication(
            process as i32,
        )?))
    }
}

pub fn use_real_pixels() {}

pub fn screen_size() -> (i32, i32) {
    let size = CGDisplayBounds(CGMainDisplayID()).size;
    (size.width as i32, size.height as i32)
}

pub fn foreground() -> isize {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map_or(0, |app| app.processIdentifier() as isize)
    })
}

pub fn describe(process: isize) -> String {
    let name = NSRunningApplication::runningApplicationWithProcessIdentifier(process as i32)
        .and_then(|app| app.localizedName())
        .map_or("nothing".into(), |name| name.to_string());
    let me = process as u32 == std::process::id();
    format!(
        "{name}, process {process}{}",
        if me { " (the app itself)" } else { "" }
    )
}

/// The text in the box that the app has its cursor in.
pub fn text(process: isize) -> Option<String> {
    let focused = get(&*app(process)?, "AXFocusedUIElement")?;
    let text = get(&*focused, "AXValue")?.downcast::<CFString>().ok()?;
    Some(text.to_string())
}

pub fn set_text(process: isize, text: &str) -> bool {
    let Some(focused) = app(process).and_then(|app| get(&*app, "AXFocusedUIElement")) else {
        return false;
    };
    let end = CFRange {
        location: text.encode_utf16().count() as isize,
        length: 0,
    };
    let done = set(&*focused, "AXValue", CFString::from_str(text).as_ref());
    let Some(end) = (unsafe { AXValueCreate(4, (&raw const end).cast()) }) else {
        return false;
    };
    let end = unsafe { CFRetained::from_raw(end) };
    done && set(&*focused, "AXSelectedTextRange", &end)
}

/// Tries once to bring an app to the front.
pub fn focus(process: isize) {
    if let Some(app) = app(process) {
        set(
            &app,
            "AXFrontmost",
            objc2_core_foundation::CFBoolean::new(true).as_ref(),
        );
    }
}

type Window = NSDictionary<NSString, AnyObject>;

fn windows(which: CGWindowListOption, window: u32) -> Retained<NSArray<Window>> {
    CGWindowListCopyWindowInfo(which, window)
        .and_then(|list| unsafe { Retained::from_raw(CFRetained::into_raw(list).as_ptr().cast()) })
        .unwrap_or_else(NSArray::new)
}

fn number(window: &Window, key: &str) -> Option<f64> {
    let number = window
        .objectForKey(&NSString::from_str(key))?
        .downcast::<NSNumber>()
        .ok()?;
    Some(number.as_f64())
}

fn title_of(window: &Window) -> Option<String> {
    let title = window
        .objectForKey(&NSString::from_str("kCGWindowName"))?
        .downcast::<NSString>()
        .ok()?;
    Some(title.to_string())
}

/// The app's visible window with exactly this title.
pub fn visible_window(title: &str) -> Option<isize> {
    let me = std::process::id() as f64;
    autoreleasepool(|_| {
        windows(CGWindowListOption::OptionOnScreenOnly, 0)
            .iter()
            .filter(|window| number(window, "kCGWindowOwnerPID") == Some(me))
            .filter(|window| number(window, "kCGWindowAlpha") > Some(0.0))
            .find(|window| title_of(window).as_deref() == Some(title))
            .and_then(|window| number(&window, "kCGWindowNumber"))
            .map(|number| number as isize)
    })
}

/// All of the app's visible windows, for the results file.
pub fn own_windows() -> String {
    let me = std::process::id() as f64;
    autoreleasepool(|_| {
        windows(CGWindowListOption::OptionOnScreenOnly, 0)
            .iter()
            .filter(|window| number(window, "kCGWindowOwnerPID") == Some(me))
            .map(|window| {
                format!(
                    "{:?} number {:?} layer {:?} {:?}",
                    title_of(&window),
                    number(&window, "kCGWindowNumber").map(|n| n as i64),
                    number(&window, "kCGWindowLayer").map(|n| n as i64),
                    bounds(&window)
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    })
}

/// The menu that the app has open, by the level that menus are drawn at.
pub fn open_menu() -> Option<Rect> {
    let me = std::process::id() as f64;
    autoreleasepool(|_| {
        windows(CGWindowListOption::OptionOnScreenOnly, 0)
            .iter()
            .filter(|window| number(window, "kCGWindowOwnerPID") == Some(me))
            .find(|window| number(window, "kCGWindowLayer") == Some(101.0))
            .and_then(|window| bounds(&window))
    })
}

/// The process that the keyboard belongs to, as Accessibility tells it.
pub fn keyboard_process() -> Option<i32> {
    let system = unsafe { CFRetained::from_raw(AXUIElementCreateSystemWide()?) };
    let app = get(&*system, "AXFocusedApplication")?;
    let mut process = 0;
    (unsafe { AXUIElementGetPid(&*app, &mut process) } == 0).then_some(process)
}

/// What the app's main thread is waiting for: a menu makes it wait for that alone.
pub fn main_thread_mode() -> String {
    CFRunLoop::main()
        .and_then(|main| main.current_mode())
        .map_or("busy".into(), |mode| mode.to_string())
}

/// Everything in the menu bar's right half: whose it is, its title and place.
pub fn menu_bar_icons() -> Vec<(String, String, Rect)> {
    autoreleasepool(|_| {
        windows(CGWindowListOption::OptionOnScreenOnly, 0)
            .iter()
            .filter(|window| number(window, "kCGWindowLayer") == Some(25.0))
            .filter_map(|window| {
                let owner = window
                    .objectForKey(&NSString::from_str("kCGWindowOwnerName"))?
                    .downcast::<NSString>()
                    .ok()?;
                let title = title_of(&window).unwrap_or_default();
                Some((owner.to_string(), title, bounds(&window)?))
            })
            .collect()
    })
}

fn bounds(window: &Window) -> Option<Rect> {
    let bounds = window
        .objectForKey(&NSString::from_str("kCGWindowBounds"))?
        .downcast::<NSDictionary>()
        .ok()?;
    let side = |key: &str| {
        let side = bounds
            .objectForKey(&*NSString::from_str(key))?
            .downcast::<NSNumber>()
            .ok()?;
        Some(side.as_f64().round() as i32)
    };
    let (x, y) = (side("X")?, side("Y")?);
    Some(Rect {
        left: x,
        top: y,
        right: x + side("Width")?,
        bottom: y + side("Height")?,
    })
}

pub fn rect(window: isize) -> Rect {
    autoreleasepool(|_| {
        windows(
            CGWindowListOption::OptionIncludingWindow,
            window as CGWindowID,
        )
        .iter()
        .next()
        .and_then(|window| bounds(&window))
    })
    .unwrap_or(Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    })
}

/// The colour on the screen itself, read by the text box's process: macOS 27
/// asks a person about an app that looks at the screen by itself.
pub fn pixel(x: i32, y: i32) -> [u8; 3] {
    let folder = std::path::PathBuf::from(std::env::var("AESPLIN_SELFTEST").unwrap_or_default());
    let (asking, request) = (folder.join("pixel.tmp"), folder.join("pixel.req"));
    let answer = folder.join("pixel.txt");
    let _ = std::fs::remove_file(&answer);
    let asked = std::fs::write(&asking, format!("{x} {y}"))
        .and_then(|()| std::fs::rename(&asking, &request));
    let from = std::time::Instant::now();
    while asked.is_ok() && from.elapsed() < std::time::Duration::from_secs(3) {
        if let Ok(text) = std::fs::read_to_string(&answer) {
            let parts: Vec<u8> = text.split(' ').filter_map(|n| n.parse().ok()).collect();
            if let [red, green, blue] = parts[..] {
                return [red, green, blue];
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    [0, 0, 0]
}

/// The clipboard, through `clip.swift`: in this process it is for the main
/// thread only, and reading it from the test's threads as well once ended the app.
fn clip(name: &str) -> std::path::PathBuf {
    std::path::Path::new(&std::env::var_os(super::FOLDER).unwrap_or_default()).join(name)
}

fn ask_clip(request: &str, text: &str) -> Result<(), String> {
    let (file, unfinished) = (clip(request), clip("clip.tmp"));
    std::fs::write(&unfinished, text)
        .and_then(|()| std::fs::rename(&unfinished, &file))
        .map_err(|e| e.to_string())?;
    for _ in 0..5000 {
        if !file.exists() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Err("the clipboard's program doesn't answer".into())
}

/// Goes up whenever anything changes the clipboard.
pub fn clipboard_sequence() -> isize {
    std::fs::read_to_string(clip("clip.txt"))
        .ok()
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(-1)
}

pub fn read_clipboard() -> Result<String, String> {
    ask_clip("clip.read", "")?;
    std::fs::read_to_string(clip("clip.out")).map_err(|_| "the clipboard has no text".into())
}

pub fn write_clipboard(text: &str) -> Result<(), String> {
    ask_clip("clip.write", text)
}

pub const ALT: u16 = 58;
pub const SHIFT: u16 = 56;
pub const CONTROL: u16 = 59;
pub const COMMAND: u16 = 55;
pub const V: u16 = 9;
pub const ESCAPE: u16 = 53;

/// The modifier keys held down by `key`, as a keyboard reports them.
static HELD: AtomicU64 = AtomicU64::new(0x100);

fn flags_of(key: u16) -> u64 {
    match key {
        ALT => CGEventFlags::MaskAlternate.0 | 0x20,
        SHIFT => CGEventFlags::MaskShift.0 | 0x2,
        CONTROL => CGEventFlags::MaskControl.0 | 0x1,
        COMMAND => CGEventFlags::MaskCommand.0 | 0x8,
        _ => 0,
    }
}

/// Presses or releases a key, as a keyboard would.
pub fn key(key: u16, down: bool) -> bool {
    let flag = flags_of(key);
    let held = if down {
        HELD.fetch_or(flag, Ordering::SeqCst) | flag
    } else {
        HELD.fetch_and(!flag, Ordering::SeqCst) & !flag
    };
    let Some(event) = CGEvent::new_keyboard_event(None, key, down) else {
        return false;
    };
    CGEvent::set_flags(Some(&event), CGEventFlags(held));
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    true
}

pub fn is_down(key: u16) -> bool {
    CGEventSource::key_state(CGEventSourceStateID::CombinedSessionState, key)
}

fn mouse(kind: CGEventType, x: i32, y: i32, button: CGMouseButton) {
    let at = CGPoint::new(x.into(), y.into());
    let event = CGEvent::new_mouse_event(None, kind, at, button);
    CGEvent::post(CGEventTapLocation::HIDEventTap, event.as_deref());
    std::thread::sleep(std::time::Duration::from_millis(60));
}

pub fn move_pointer(x: i32, y: i32) {
    mouse(CGEventType::MouseMoved, x, y, CGMouseButton::Left);
}

/// A real left click.
pub fn click(x: i32, y: i32) -> bool {
    move_pointer(x, y);
    std::thread::sleep(std::time::Duration::from_millis(150));
    mouse(CGEventType::LeftMouseDown, x, y, CGMouseButton::Left);
    mouse(CGEventType::LeftMouseUp, x, y, CGMouseButton::Left);
    true
}

pub fn right_click(x: i32, y: i32) {
    move_pointer(x, y);
    std::thread::sleep(std::time::Duration::from_millis(150));
    mouse(CGEventType::RightMouseDown, x, y, CGMouseButton::Right);
    mouse(CGEventType::RightMouseUp, x, y, CGMouseButton::Right);
}
