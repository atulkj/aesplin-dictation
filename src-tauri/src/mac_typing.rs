//! Aesplin: the Direct paste method on a Mac, which presses the keys that a
//! person would. `direct_typing` decides the order, the pauses and when to stop.
//!
//! Handy's own typing sends text attached to the "a" key, and never lets go of
//! it. Apps on this Mac read the text, but Citrix, Remote Desktop and virtual
//! machines pass on the key, so each character goes on its own key here, with
//! Shift held down for the ones that need it. The character is attached as text
//! too. One that isn't on the keyboard, such as "≥", goes as text only.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::mpsc;

use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
use tauri::AppHandle;

use crate::direct_typing::{type_text, Keystroke};
use crate::mac_ax;

const RETURN: u16 = 36;
const TAB: u16 = 48;
const SPACE: u16 = 49;
const LEFT_SHIFT: u16 = 56;
/// The keys that type characters are numbered up to this.
const LAST_KEY: u16 = 50;
/// What a keyboard reports with every key, and what it adds while its left
/// Shift is down.
const NO_SHIFT: CGEventFlags = CGEventFlags::MaskNonCoalesced;
const SHIFT: CGEventFlags =
    CGEventFlags(CGEventFlags::MaskShift.0 | CGEventFlags::MaskNonCoalesced.0 | 2);

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, name: *const c_void) -> *const c_void;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_key: *mut u32,
        room: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
    fn LMGetKbdType() -> u8;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(value: *const c_void);
}

/// Types `text` into the app in front, and stops if another window comes to the
/// front. Not for the main thread: it waits between keys.
pub fn type_into_front(app: &AppHandle, text: &str) -> Result<(), String> {
    let (sender, layout) = mpsc::channel();
    app.run_on_main_thread(move || drop(sender.send(Layout::in_use())))
        .map_err(|e| e.to_string())?;
    let layout = layout.recv().map_err(|e| e.to_string())?;
    let window = mac_ax::front_window().ok_or("No app is in front")?;
    type_text(text, || window.is_still_in_front(), |key| layout.press(key))
}

/// The keyboard layout: the key for each character, and whether it needs Shift.
struct Layout(HashMap<char, (u16, bool)>);

impl Layout {
    /// Only on the main thread: elsewhere macOS ends an app that asks.
    fn in_use() -> Self {
        let mut keys = HashMap::new();
        // SAFETY: the layout belongs to `source`, which is let go of after its
        // last use, and every other pointer is to a local variable.
        unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return Self(keys);
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            if !data.is_null() {
                let layout = CFDataGetBytePtr(data);
                for (shift, modifiers) in [(false, 0), (true, 2)] {
                    for key in 0..=LAST_KEY {
                        let (mut dead_key, mut length, mut text) = (0, 0, [0; 4]);
                        let error = UCKeyTranslate(
                            layout,
                            key,
                            0,
                            modifiers,
                            LMGetKbdType().into(),
                            0,
                            &mut dead_key,
                            text.len(),
                            &mut length,
                            text.as_mut_ptr(),
                        );
                        // An accent that waits for its letter gives no text.
                        if error == 0 && length == 1 {
                            if let Some(c) = char::from_u32(text[0].into()) {
                                keys.entry(c).or_insert((key, shift));
                            }
                        }
                    }
                }
            }
            CFRelease(source);
        }
        Self(keys)
    }

    /// Presses a key and lets it go.
    fn press(&self, key: Keystroke) -> Result<(), String> {
        let (key, shift, text) = match key {
            Keystroke::Enter => (RETURN, false, None),
            Keystroke::Tab => (TAB, false, None),
            Keystroke::Char(c) => match self.0.get(&c) {
                Some(&(key, shift)) => (key, shift, Some(c)),
                None => (SPACE, false, Some(c)),
            },
        };
        if !shift {
            post(key, true, NO_SHIFT, text)?;
            return post(key, false, NO_SHIFT, text);
        }
        post(LEFT_SHIFT, true, SHIFT, None)?;
        let pressed = post(key, true, SHIFT, text).and_then(|()| post(key, false, SHIFT, text));
        // Whatever happened, Shift doesn't stay down.
        post(LEFT_SHIFT, false, NO_SHIFT, None).and(pressed)
    }
}

fn post(key: u16, down: bool, flags: CGEventFlags, text: Option<char>) -> Result<(), String> {
    let event = CGEvent::new_keyboard_event(None, key, down).ok_or("macOS made no key press")?;
    CGEvent::set_flags(Some(&event), flags);
    if let Some(c) = text {
        let mut room = [0; 2];
        let text = c.encode_utf16(&mut room);
        // SAFETY: `text` is as long as it says.
        unsafe {
            CGEvent::keyboard_set_unicode_string(Some(&event), text.len() as _, text.as_ptr())
        };
    }
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    Ok(())
}
