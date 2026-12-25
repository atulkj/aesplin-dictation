//! Aesplin: asks the app in front of a Mac about the text box being typed in,
//! through Accessibility, the interface screen readers use.
//!
//! - The app is asked itself, never the system as a whole. From macOS 27.3 the
//!   system doesn't answer unless Aesplin may control every app.
//! - A browser describes its pages only once something has asked it to, so the
//!   first question to it goes unanswered (see `caret_context::wake`). Firefox
//!   waits to be asked for its role, and then describes a text box from the next
//!   time a person goes to one. Chrome and the apps built on it say where the
//!   text is only when asked for more.
//! - A busy app can take `ANSWER_WITHIN` for each question, so none of this may
//!   run on the main thread.
//!
//! Nothing read here is logged or kept.

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFRange, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};

/// In seconds. An app that takes longer is treated as saying nothing.
const ANSWER_WITHIN: f32 = 0.1;

/// The error for an app that didn't answer in time.
const NO_ANSWER: i32 = -25204;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: &CFDictionary) -> u8;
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
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> i32;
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

    /// What it says about some of its text: a `range`, or a part it named.
    fn about(&self, name: &'static str, text: &CFType) -> Option<CFRetained<CFType>> {
        let mut value = None;
        // SAFETY: what it hands over is ours to release.
        unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                &self.0,
                &CFString::from_static_str(name),
                text,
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

/// `length` characters of a text from the one at `location`, to ask about.
fn range(location: isize, length: isize) -> Option<CFRetained<CFType>> {
    let range = CFRange { location, length };
    // SAFETY: a range is what its number stands for, and the wrapped one is
    // ours to release.
    unsafe {
        let range = AXValueCreate(CFRange::KIND, (&raw const range).cast())?;
        Some(CFRetained::from_raw(range))
    }
}

/// The process of the app in front, which gets the keys that are typed. It asks
/// macOS, not the app, so it doesn't take long.
pub fn front_process() -> Option<i32> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(app.processIdentifier())
    })
}

/// `None` for Aesplin itself. macOS answers an app that asks about its own windows
/// on the thread that asks, and on macOS 27 that can end the app.
fn app(process: i32) -> Option<Element> {
    if is_aesplin(process) {
        return None;
    }
    // SAFETY: what it returns is ours to release.
    let app = unsafe { CFRetained::from_raw(AXUIElementCreateApplication(process)?) };
    Some(Element::new(app))
}

/// The app in front, and its process.
fn front_app() -> Option<(i32, Element)> {
    let process = front_process()?;
    Some((process, app(process)?))
}

/// Whether macOS lets Aesplin control any app at all.
pub fn is_trusted() -> bool {
    // SAFETY: it only answers.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Has macOS ask for that, with a button that leads to System Settings.
pub fn ask_to_be_trusted() {
    let ask = CFDictionary::from_slices(
        &[&*CFString::from_static_str("AXTrustedCheckOptionPrompt")],
        &[CFBoolean::new(true)],
    );
    // SAFETY: that is the one option it takes.
    unsafe { AXIsProcessTrustedWithOptions(ask.as_opaque()) };
}

fn is_aesplin(process: i32) -> bool {
    process == std::process::id() as i32
}

/// Whether an app that isn't Aesplin is in front.
pub fn another_app_is_in_front() -> bool {
    front_process().is_some_and(|process| !is_aesplin(process))
}

/// Whether Finder is in front, as it is once the Desktop was clicked, and no name
/// or search is being typed there. On macOS 27 it makes a file of text that is
/// pasted, and typed letters and line breaks would choose and rename files.
pub fn finder_has_no_place_for_text() -> bool {
    let finder = autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(app.bundleIdentifier()?.to_string() == "com.apple.finder")
    });
    let typing_in = || text_box(&front_app()?.1)?.text("AXRole");
    finder == Some(true) && !matches!(typing_in().as_deref(), Some("AXTextField" | "AXTextArea"))
}

/// The window in front, to compare with later.
pub struct FrontWindow {
    process: i32,
    window: Option<Element>,
}

pub fn front_window() -> Option<FrontWindow> {
    let process = front_process()?;
    let window = app(process).and_then(|app| app.get("AXFocusedWindow").ok());
    let window = window.map(Element::new);
    Some(FrontWindow { process, window })
}

impl FrontWindow {
    /// Whether it still is, asked for every key that Direct presses. An app too
    /// busy to say which of its windows is in front is taken not to have changed
    /// it. One that didn't say at first isn't asked again.
    pub fn is_still_in_front(&self) -> bool {
        let same = |then: &Element| {
            let now = app(self.process).and_then(|app| app.get("AXFocusedWindow").ok());
            now.is_none_or(|now| *then == Element(now))
        };
        front_process() == Some(self.process) && self.window.as_ref().is_none_or(same)
    }
}

/// The text box that the cursor is in. `None` for a password box.
fn text_box(app: &Element) -> Option<Element> {
    let _ = app.get("AXRole"); // What Firefox waits for.
    let focused = Element::new(app.get("AXFocusedUIElement").ok()?);
    let password = focused.text("AXSubrole").as_deref() == Some("AXSecureTextField");
    (!password).then_some(focused)
}

/// Whether an app says that its cursor is in a text box that can be changed.
pub fn is_in_text_box(process: i32) -> bool {
    app(process)
        .and_then(|app| text_box(&app))
        .is_some_and(|text_box| text_box.can_change("AXValue"))
}

/// Whether an app answers at all. One that is busy doesn't.
pub fn answers(process: i32) -> bool {
    app(process).is_none_or(|app| app.get("AXFocusedUIElement").err() != Some(NO_ANSWER))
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
    let text = text_box.about("AXStringForRange", &*range(cursor - length, length)?)?;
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
    let selected = text_box.plain::<CFRange>("AXSelectedTextRange")?;
    let at = selected.location;
    let place = |location, length| {
        unwrap(&*text_box.about("AXBoundsForRange", &*range(location, length)?)?)
    };
    let marked = || {
        let cursor = text_box.get("AXSelectedTextMarkerRange").ok()?;
        let place: CGRect = unwrap(&*text_box.about("AXBoundsForTextMarkerRange", &cursor)?)?;
        // For a cursor beside a paragraph, Chrome gives the whole paragraph.
        (selected.length > 0 || place.size.width < place.size.height).then_some(place)
    };
    let caret = Places {
        marked: marked(),
        empty: place(at, 0),
        after: place(at, 1),
        before: place(at - 1, 1),
        text_box: text_box.frame()?,
    }
    .caret();
    if caret.is_none() && text_box.text("AXValue").is_none_or(|text| !text.is_empty()) {
        ask_for_places(&app);
        return None;
    }
    Some((caret.unwrap_or(text_box.frame()?), window))
}

/// Chrome and the apps built on it keep to themselves where their text is,
/// until told that someone needs to know. It takes them 2 seconds.
fn ask_for_places(app: &Element) {
    const WANTED: &str = "AXEnhancedUserInterface";
    let wanted = app.get(WANTED).ok().and_then(|on| on.downcast().ok());
    if wanted.is_some_and(|on: CFRetained<CFBoolean>| !on.value()) {
        // SAFETY: it takes a yes or no. An app that doesn't know it says so.
        unsafe {
            AXUIElementSetAttributeValue(
                &app.0,
                &CFString::from_static_str(WANTED),
                CFBoolean::new(true),
            )
        };
    }
}

/// What a text box says about where its cursor is.
struct Places {
    /// The cursor itself. Only web pages have it.
    marked: Option<CGRect>,
    /// No characters, at the cursor.
    empty: Option<CGRect>,
    /// The characters on either side of it.
    after: Option<CGRect>,
    before: Option<CGRect>,
    text_box: CGRect,
}

impl Places {
    /// The cursor, or `None` when the box doesn't say.
    ///
    /// Apple's own text boxes put `empty` in the right place across but one line
    /// too high, so the characters beside it say which line it is on.
    fn caret(self) -> Option<CGRect> {
        let said = |place: Option<CGRect>| place.filter(|place| place.size.height > 0.0);
        if let Some(marked) = said(self.marked) {
            return Some(marked);
        }
        let empty = said(self.empty)?;
        let x = empty.origin.x;
        let (y, height) = match (said(self.after), said(self.before)) {
            (Some(after), _) => (after.origin.y, after.size.height),
            // The end of the text. The end of a line reaches to the right edge
            // of the box, so a cursor on its left is on the line below.
            (None, Some(before)) if x < before.origin.x + before.size.width / 2.0 => {
                (before.origin.y + before.size.height, before.size.height)
            }
            (None, Some(before)) => (before.origin.y, before.size.height),
            (None, None) => (self.text_box.origin.y, empty.size.height),
        };
        Some(CGRect::new(CGPoint::new(x, y), CGSize::new(0.0, height)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aesplin_never_asks_itself() {
        let aesplin = std::process::id() as i32;
        assert!(app(aesplin).is_none());
        assert!(answers(aesplin) && !is_in_text_box(aesplin));
    }

    fn rect([x, y, width, height]: [f64; 4]) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
    }

    /// `[marked, empty, after, before]`, as apps gave them on macOS 15 to 27.
    #[track_caller]
    fn check(places: [Option<[f64; 4]>; 4], text_box: [f64; 4], caret: Option<[f64; 2]>) {
        let [marked, empty, after, before] = places.map(|place| place.map(rect));
        let found = Places {
            marked,
            empty,
            after,
            before,
            text_box: rect(text_box),
        }
        .caret();
        assert_eq!(found.map(|caret| [caret.origin.x, caret.origin.y]), caret);
    }

    /// "FINDINGS: normal.", a blank line and "IMPRESSION: normal.", in TextEdit.
    #[test]
    fn apples_own_text_boxes() {
        let text_edit = [79.0, 88.0, 656.0, 384.0];
        let one = |empty, after, before, caret| {
            check([None, Some(empty), after, before], text_edit, Some(caret))
        };
        let line = |x: f64, y: f64| Some([x, y, 725.0 - x, 13.0]);
        let letter = |x: f64, y: f64| Some([x, y, 7.0, 13.0]);
        // The start, inside a word, and the end of a line.
        one(
            [89.0, 75.0, 0.0, 13.0],
            letter(89.0, 88.0),
            None,
            [89.0, 88.0],
        );
        one(
            [122.0, 75.0, 0.0, 13.0],
            letter(122.0, 88.0),
            letter(115.0, 88.0),
            [122.0, 88.0],
        );
        one(
            [202.0, 75.0, 0.0, 13.0],
            line(202.0, 88.0),
            letter(195.0, 88.0),
            [202.0, 88.0],
        );
        // The blank line, and the end of the text with and without a last line.
        one(
            [89.0, 88.0, 0.0, 13.0],
            line(89.0, 101.0),
            line(202.0, 88.0),
            [89.0, 101.0],
        );
        one(
            [215.0, 101.0, 0.0, 13.0],
            None,
            letter(208.0, 114.0),
            [215.0, 114.0],
        );
        one(
            [89.0, 114.0, 0.0, 13.0],
            None,
            line(215.0, 114.0),
            [89.0, 127.0],
        );
        // Two empty lines at the end, and an empty box.
        one(
            [89.0, 127.0, 0.0, 13.0],
            None,
            line(89.0, 127.0),
            [89.0, 140.0],
        );
        one([89.0, 75.0, 0.0, 13.0], None, None, [89.0, 88.0]);
    }

    #[test]
    fn web_pages() {
        // Safari, after a last line break.
        let nothing = Some([0.0, 121.0, 0.0, 0.0]);
        let safari = [8.0, 129.0, 449.0, 110.0];
        check(
            [Some([14.0, 170.0, 2.0, 13.0]), nothing, nothing, nothing],
            safari,
            Some([14.0, 170.0]),
        );
        // Chrome before it was asked for places, and after.
        let chrome = [30.0, 148.0, 602.0, 202.0];
        let nothing = Some([0.0, 768.0, 0.0, 0.0]);
        check([nothing; 4], chrome, None);
        check(
            [Some([67.0, 149.0, 0.0, 18.0]), nothing, nothing, nothing],
            chrome,
            Some([67.0, 149.0]),
        );
        check([None; 4], chrome, None);
    }
}
