//! Aesplin: asks the app in front of a Mac about the text box being typed in,
//! through Accessibility, the interface screen readers use.
//!
//! - The app is asked itself, never the system as a whole. From macOS 27.3 the
//!   system doesn't answer unless Aesplin may control every app.
//! - A browser describes its pages only once something has asked it to, so the
//!   first question to it goes unanswered (see `caret_context::wake`).
//! - A busy app can take `ANSWER_WITHIN` for each question, so none of this may
//!   run on the main thread.
//!
//! Nothing read here is logged or kept.

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFRange, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};

/// In seconds. An app that takes longer is treated as saying nothing.
const ANSWER_WITHIN: f32 = 0.1;

/// The error for an app that Aesplin isn't allowed to control.
const NOT_ALLOWED: i32 = -25211;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(process: i32) -> Option<NonNull<CFType>>;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: &CFType,
        name: &CFString,
        value: &mut Option<NonNull<CFType>>,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: &CFType,
        name: &CFString,
        about: &CFType,
        value: &mut Option<NonNull<CFType>>,
    ) -> i32;
    fn AXUIElementIsAttributeSettable(element: &CFType, name: &CFString, answer: &mut u8) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Option<NonNull<CFType>>;
    fn AXValueGetValue(value: &CFType, kind: u32, into: *mut c_void) -> u8;
}

/// The plain values that Accessibility wraps, with its number for each.
trait Plain {
    const KIND: u32;
}
impl Plain for CGPoint {
    const KIND: u32 = 1;
}
impl Plain for CGSize {
    const KIND: u32 = 2;
}
impl Plain for CGRect {
    const KIND: u32 = 3;
}
impl Plain for CFRange {
    const KIND: u32 = 4;
}

fn unwrap<T: Plain>(value: &CFType) -> Option<T> {
    let mut plain = MaybeUninit::<T>::uninit();
    // SAFETY: it says whether `value` holds a `T`, and only then writes one.
    unsafe {
        (AXValueGetValue(value, T::KIND, plain.as_mut_ptr().cast()) != 0)
            .then(|| plain.assume_init())
    }
}

/// An app, or a part of its windows such as a text box.
#[derive(PartialEq)]
struct Element(CFRetained<CFType>);

impl Element {
    /// `element` must be one: Accessibility hands each kind of thing over alike.
    fn new(element: CFRetained<CFType>) -> Self {
        // SAFETY: it only sets how long this one is waited for.
        unsafe { AXUIElementSetMessagingTimeout(&element, ANSWER_WITHIN) };
        Self(element)
    }

    /// What it says about itself, or the number of the error.
    fn get(&self, name: &'static str) -> Result<CFRetained<CFType>, i32> {
        let mut value = None;
        // SAFETY: what it hands over is ours to release.
        unsafe {
            let error = AXUIElementCopyAttributeValue(
                &self.0,
                &CFString::from_static_str(name),
                &mut value,
            );
            value.map(|value| CFRetained::from_raw(value)).ok_or(error)
        }
    }

    fn plain<T: Plain>(&self, name: &'static str) -> Option<T> {
        unwrap(&*self.get(name).ok()?)
    }

    fn text(&self, name: &'static str) -> Option<String> {
        let text = self.get(name).ok()?.downcast::<CFString>().ok()?;
        Some(text.to_string())
    }

    /// What it says about some of its text.
    fn about(&self, name: &'static str, text: CFRange) -> Option<CFRetained<CFType>> {
        let mut value = None;
        // SAFETY: `text` is what a range's number stands for, and what the
        // calls hand over is ours to release.
        unsafe {
            let text = AXValueCreate(CFRange::KIND, (&raw const text).cast())?;
            AXUIElementCopyParameterizedAttributeValue(
                &self.0,
                &CFString::from_static_str(name),
                &CFRetained::from_raw(text),
                &mut value,
            );
            value.map(|value| CFRetained::from_raw(value))
        }
    }

    fn can_change(&self, name: &'static str) -> bool {
        let mut answer = 0;
        // SAFETY: it only fills in `answer`.
        let error = unsafe {
            AXUIElementIsAttributeSettable(&self.0, &CFString::from_static_str(name), &mut answer)
        };
        error == 0 && answer != 0
    }

    /// Where it is on screen, from the top left of the main screen.
    fn frame(&self) -> Option<CGRect> {
        Some(CGRect::new(
            self.plain("AXPosition")?,
            self.plain("AXSize")?,
        ))
    }
}

/// The app in front, which gets the keys that are typed, and its process.
fn front_app() -> Option<(i32, Element)> {
    let process = autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(app.processIdentifier())
    })?;
    // SAFETY: what it returns is ours to release.
    let app = unsafe { CFRetained::from_raw(AXUIElementCreateApplication(process)?) };
    Some((process, Element::new(app)))
}

/// Whether macOS lets Aesplin control any app at all.
pub fn is_trusted() -> bool {
    // SAFETY: it only answers.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Whether an app that isn't Aesplin is in front.
pub fn another_app_is_in_front() -> bool {
    front_app().is_some_and(|(process, _)| process != std::process::id() as i32)
}

/// Whether macOS keeps Aesplin from controlling the app in front.
pub fn front_app_is_off_limits() -> bool {
    front_app().is_some_and(|(_, app)| app.get("AXRole").err() == Some(NOT_ALLOWED))
}

/// The window in front, to compare with later.
pub struct FrontWindow {
    process: i32,
    window: Option<Element>,
}

pub fn front_window() -> Option<FrontWindow> {
    let (process, app) = front_app()?;
    let window = app.get("AXFocusedWindow").ok().map(Element::new);
    Some(FrontWindow { process, window })
}

impl FrontWindow {
    /// Whether it still is. An app too busy to say which of its windows is in
    /// front is taken not to have changed it.
    pub fn is_still_in_front(&self) -> bool {
        front_window().is_some_and(|now| {
            let known = self.window.as_ref().zip(now.window.as_ref());
            self.process == now.process && known.is_none_or(|(then, now)| then == now)
        })
    }
}

/// The text box that the cursor is in. `None` for a password box.
fn text_box(app: &Element) -> Option<Element> {
    let focused = Element::new(app.get("AXFocusedUIElement").ok()?);
    let password = focused.text("AXSubrole").as_deref() == Some("AXSecureTextField");
    (!password).then_some(focused)
}

/// Up to `most` characters before the cursor, or before the selection, which a
/// dictation replaces.
pub fn text_before_cursor(most: isize) -> Option<String> {
    let text_box = text_box(&front_app()?.1)?;
    let cursor = text_box.plain::<CFRange>("AXSelectedTextRange")?.location;
    let length = cursor.min(most);
    if length == 0 {
        return Some(String::new());
    }
    let before = CFRange {
        location: cursor - length,
        length,
    };
    let text = text_box.about("AXStringForRange", before)?;
    let text = text.downcast::<CFString>().ok()?.to_string();
    // An app that says there is text but shows none can't be judged.
    (!text.is_empty()).then_some(text)
}

/// Where the text cursor is on screen, and the window it is in, from the top
/// left of the main screen.
pub fn cursor() -> Option<(CGRect, CGRect)> {
    let app = front_app()?.1;
    let window = Element::new(app.get("AXFocusedWindow").ok()?).frame()?;
    let text_box = text_box(&app)?;
    if !text_box.can_change("AXValue") {
        return None; // A web page or document that is only being read.
    }
    let at = text_box.plain::<CFRange>("AXSelectedTextRange")?.location;
    let bounds = |location, length| {
        let text = CFRange { location, length };
        unwrap::<CGRect>(&*text_box.about("AXBoundsForRange", text)?)
            .filter(|bounds| bounds.size.height > 0.0)
    };
    // Some apps say nothing of an empty range, so take the edge of the character
    // after the cursor, or of the one before it.
    let mut caret = bounds(at, 0).or_else(|| bounds(at, 1)).or_else(|| {
        let before = bounds(at.checked_sub(1).filter(|&at| at >= 0)?, 1)?;
        let right = before.origin.x + before.size.width;
        Some(CGRect::new(
            CGPoint::new(right, before.origin.y),
            before.size,
        ))
    })?;
    caret.size.width = 0.0;
    Some((caret, window))
}
