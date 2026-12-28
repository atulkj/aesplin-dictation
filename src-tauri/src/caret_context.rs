//! Fits the start of a dictation to the text just before the cursor, so a
//! dictation inserted mid-sentence isn't capitalised.
//!
//! Rules, looking at the text before the cursor and skipping spaces and tabs:
//! - Nothing, a line break, or `.` `?` `!` `:` (also when a closing quote or
//!   bracket follows it): a new sentence, so a lower-case first word is
//!   capitalised ("the" -> "The").
//! - Anything else: mid-sentence, so a first word from `lower_case_words.txt`
//!   is lower-cased ("Mild" -> "mild"). The models start most dictations with a
//!   capital, so theirs doesn't say what is a name. A word that isn't in the
//!   list keeps its capital ("Doppler", "Lasix", "Smith"): a stray capital is
//!   easier to spot than a name that lost its own.
//! - These keep it too: a word after a title ("Dr. White"), "May" before a
//!   number, and what one of the doctor's own replacements starts with.
//! - A period after an abbreviation ("b.i.d.", "e.g.", "Dr.") doesn't end a
//!   sentence.
//! - A space goes before the dictation when the text before the cursor doesn't
//!   already end in one, except after an opening bracket or quote, and except
//!   when the dictation itself starts with punctuation or a line break.
//!
//! Classic Windows text boxes, in many desktop EMRs, don't offer their text to
//! UI Automation, so they are asked themselves (`edit_box`). Everything else is
//! read through UI Automation, and on a Mac through Accessibility (`mac_ax`). A
//! browser needs longer than `READ_TIMEOUT` for its first answer, so `wake` asks
//! once when a dictation starts.
//!
//! When the text can't be read (Citrix, Remote Desktop, many Java programs,
//! password boxes, apps run as administrator, or no answer within
//! `READ_TIMEOUT`), the dictation is pasted exactly as before this existed.
//!
//! Privacy: at most `MAX_CHARS` characters are used (a classic text box can only
//! hand over everything before the cursor; the rest is dropped at once). They
//! are turned into the decisions in `Context`, or the one of `is_in`,
//! straight away and are never logged or kept.

use once_cell::sync::Lazy;
use tauri::AppHandle;

use crate::replacements::{self, Replacement};
use crate::settings::get_settings;

/// How many characters before the cursor are read: enough to skip a couple of
/// spaces and still see an abbreviation such as "b.i.d.".
#[cfg_attr(target_os = "linux", allow(dead_code))]
const MAX_CHARS: i32 = 10;

/// Spaces that don't count as text before the cursor.
const SPACES: &[char] = &[' ', '\t', '\u{a0}'];
/// Characters after which the next word starts a sentence.
const SENTENCE_END: &[char] = &['.', '?', '!', ':'];
/// Characters that may follow a sentence end without changing it: `."`, `.)`.
const CLOSERS: &[char] = &[')', ']', '"', '\'', '\u{201d}', '\u{2019}'];
/// Opening brackets and quotes: no space after them.
const OPENERS: &[char] = &['(', '[', '\u{201c}', '\u{2018}'];
/// Straight quotes open a quotation when nothing but a space comes before them.
const STRAIGHT_QUOTES: &[char] = &['"', '\''];
/// Abbreviations without an inner dot that a period doesn't end a sentence
/// after. Ones with an inner dot ("b.i.d.", "e.g.") are recognised by shape.
/// `auto_punctuation` keeps their period too.
pub(crate) const ABBREVIATIONS: &[&str] = &["dr", "mr", "mrs", "ms", "st", "vs"];
/// The titles among them, as they are written: "ST" and "MS" aren't.
const TITLES: &[&str] = &["Dr", "Mr", "Mrs", "Ms", "St"];
/// The words that are written in lower case mid-sentence, one a line and in
/// order. Made by `scripts/lower_case_words.py`.
static LOWER_CASE_WORDS: Lazy<Vec<&str>> =
    Lazy::new(|| include_str!("lower_case_words.txt").lines().collect());
/// A dictation starting with one of these needs no space before it.
const NO_SPACE_BEFORE: &[char] = &['.', ',', ';', ':', '?', '!', ')', ']', ' ', '\n', '\r'];

/// What the text before the cursor means for the dictation about to be pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub starts_sentence: bool,
    pub space_before: bool,
    /// A name comes next: "seen by Dr. ".
    pub after_title: bool,
}

/// Whether a window of this class answers a classic text box's messages: `Edit`
/// itself and what Windows Forms, Visual Basic and Delphi make of it. Rich text
/// boxes count characters differently, and UI Automation reads those.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_edit_box(class: &str) -> bool {
    let class = class.to_lowercase();
    ["edit", "textbox", "memo"]
        .iter()
        .any(|c| class.contains(c))
        && !class.contains("rich")
}

/// Reads the text before the cursor. `None` means it couldn't be read, or
/// ends in something that can't be judged, such as an embedded table.
pub fn context(before: &str) -> Option<Context> {
    let text = before.trim_end_matches(SPACES);
    let space_before = text.len() == before.len();
    let Some(last) = text.chars().last() else {
        // The start of the field.
        return Some(Context {
            starts_sentence: true,
            space_before: false,
            after_title: false,
        });
    };
    let rest = &text[..text.len() - last.len_utf8()];
    let opens = OPENERS.contains(&last)
        || (STRAIGHT_QUOTES.contains(&last)
            && rest.chars().last().is_none_or(|c| c.is_whitespace()));
    match last {
        '\n' | '\r' => Some(Context {
            starts_sentence: true,
            space_before: false,
            after_title: false,
        }),
        // Windows' stand-in for an embedded object, such as a table or image.
        '\u{fffc}' => None,
        // After "(" the sentence is whatever it was before the bracket.
        _ if opens => context(rest).map(|context| Context {
            space_before: false,
            ..context
        }),
        _ => Some(Context {
            starts_sentence: ends_sentence(text),
            space_before,
            after_title: TITLES.contains(&last_word(text)),
        }),
    }
}

/// Whether `text` (with no trailing spaces) ends a sentence.
fn ends_sentence(text: &str) -> bool {
    let text = text.trim_end_matches(CLOSERS);
    match text.chars().last() {
        Some('.') => !ends_in_abbreviation(text),
        Some(c) => SENTENCE_END.contains(&c),
        None => true,
    }
}

/// Whether the period at the end of `text` belongs to an abbreviation.
pub fn ends_in_abbreviation(text: &str) -> bool {
    let word = last_word(text);
    let dotted = word.contains('.') && word.chars().all(|c| c.is_alphabetic() || c == '.');
    dotted || ABBREVIATIONS.contains(&word.to_lowercase().as_str())
}

/// The word that `text` ends with, without its period.
fn last_word(text: &str) -> &str {
    text.rsplit(|c: char| c.is_whitespace() || OPENERS.contains(&c))
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
}

/// Whether the first word, written with a capital, has none mid-sentence.
/// `rest` is what follows it.
fn is_lower_case_word(word: &str, rest: &str) -> bool {
    let is_date = word == "May" && rest.trim_start().starts_with(|c: char| c.is_ascii_digit());
    let word = word.to_lowercase();
    !is_date && LOWER_CASE_WORDS.binary_search(&word.as_str()).is_ok()
}

/// Capitalises or lower-cases the first word and adds a space before it, as
/// `context` says. With no context the text is returned unchanged. What starts
/// with one of the doctor's `replacements` keeps the capital they gave it.
pub fn fit(text: &str, context: Option<Context>, replacements: &[Replacement]) -> String {
    let Some(context) = context else {
        return text.to_string();
    };
    // A dictation starting with a line break or punctuation already fits.
    match text.chars().next() {
        Some(first) if !NO_SPACE_BEFORE.contains(&first) => {}
        _ => return text.to_string(),
    }
    let word_len = text
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(text.len());
    let (word, rest) = text.split_at(word_len);
    let mut letters = word.chars();
    let first = letters.next();
    let tail = letters.as_str();
    let plain_tail = tail.chars().all(char::is_lowercase);
    let word = match first {
        // "the" -> "The"
        Some(f) if context.starts_sentence && f.is_lowercase() && plain_tail => {
            format!("{}{tail}", f.to_uppercase())
        }
        // "Mild" -> "mild", but never "Smith", "MRI" or "B12"
        Some(f)
            if !context.starts_sentence
                && f.is_uppercase()
                && plain_tail
                && !context.after_title
                && is_lower_case_word(word, rest)
                && !replacements::starts_with_one(text, replacements) =>
        {
            format!("{}{tail}", f.to_lowercase())
        }
        _ => word.to_string(),
    };
    let space = if context.space_before { " " } else { "" };
    format!("{space}{word}{rest}")
}

/// Fits a dictation to the text before the cursor in the focused app. Pastes
/// it unchanged when that text can't be read.
pub fn fit_to_caret(app: &AppHandle, text: String) -> String {
    let context = read_before_caret().and_then(|before| context(&before));
    // The decision only: the text itself is never logged.
    log::debug!("Text before the cursor gives {context:?}");
    match context {
        Some(_) => fit(&text, context, &get_settings(app).replacements),
        None => text,
    }
}

/// Asks the app in front for the text before the cursor and ignores the answer,
/// so that a browser is ready to give it when the dictation is pasted.
pub fn wake() {
    #[cfg(not(target_os = "linux"))]
    let _ = start_reading();
}

/// Whether `text` went into the app in front: it stands before the cursor there.
/// `None` when that can't be read. An app that doesn't answer is still busy, so it
/// isn't in yet.
#[cfg(target_os = "windows")]
pub fn is_in(text: &str) -> Option<bool> {
    // SAFETY: it only asks the window for an answer.
    if !unsafe { edit_box::front_window_answers() } {
        return Some(false);
    }
    read_before_caret().map(|before| ends_alike(&before, text))
}

/// Whether one of the two is the end of the other. Spaces and line breaks don't
/// count, since some text boxes change them.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn ends_alike(before: &str, text: &str) -> bool {
    let [before, text] = [before, text].map(|text| text.split_whitespace().collect::<String>());
    before.ends_with(&text) || (!before.is_empty() && text.ends_with(&before))
}

/// The text just before the cursor, or `None` when it can't be read in time.
#[cfg(not(target_os = "linux"))]
fn read_before_caret() -> Option<String> {
    /// Long enough for a busy app, short enough not to delay the paste. On a Mac,
    /// an app that was never asked before may miss the first question.
    const READ_TIMEOUT: std::time::Duration =
        std::time::Duration::from_millis(if cfg!(target_os = "macos") { 300 } else { 150 });
    start_reading()?.recv_timeout(READ_TIMEOUT).ok().flatten()
}

/// Reads on a thread of its own, which sends what it found.
#[cfg(not(target_os = "linux"))]
fn start_reading() -> Option<std::sync::mpsc::Receiver<Option<String>>> {
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Set while a read runs. A read stuck in a hung app is left to finish on
    /// its own, and no other read starts behind it.
    static READING: AtomicBool = AtomicBool::new(false);

    if READING.swap(true, Ordering::SeqCst) {
        return None;
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("caret-context".into())
        .spawn(move || {
            // SAFETY: COM is set up and torn down on this thread only, and
            // every interface is released before it is torn down.
            #[cfg(target_os = "windows")]
            let before = unsafe {
                edit_box::text_before_caret().or_else(|| uia::text_before_caret().ok().flatten())
            };
            #[cfg(target_os = "macos")]
            let before = crate::mac_ax::text_before_cursor(MAX_CHARS as isize);
            READING.store(false, Ordering::SeqCst);
            let _ = sender.send(before);
        });
    if spawned.is_err() {
        READING.store(false, Ordering::SeqCst);
        return None;
    }
    Some(receiver)
}

#[cfg(target_os = "linux")]
fn read_before_caret() -> Option<String> {
    None
}

/// Reads the text before the cursor from a classic Windows text box, with the
/// messages it has always answered.
#[cfg(target_os = "windows")]
mod edit_box {
    use super::{is_edit_box, MAX_CHARS};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, SendMessageTimeoutW,
        GUITHREADINFO, GWL_STYLE, SMTO_ABORTIFHUNG, WM_GETTEXT, WM_NULL,
    };

    const EM_GETSEL: u32 = 0xb0;
    const ES_PASSWORD: u32 = 0x20;
    const ANSWER_MS: u32 = 100;

    /// `None` when the focus isn't in such a box, or it doesn't answer.
    pub(super) unsafe fn text_before_caret() -> Option<String> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(0, &mut info).ok()?;
        let window = info.hwndFocus;
        let mut class = [0u16; 128];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        if !is_edit_box(&String::from_utf16_lossy(&class[..length]))
            || GetWindowLongW(window, GWL_STYLE) as u32 & ES_PASSWORD != 0
        {
            return None;
        }
        // Where the selection starts: dictating over a selection replaces it.
        let mut cursor = u32::MAX;
        let cursor_at = WPARAM(&mut cursor as *mut u32 as usize);
        ask(window, EM_GETSEL, cursor_at, LPARAM(0))?;
        if cursor == u32::MAX {
            return None; // Not a text box after all.
        }
        let cursor = cursor as usize;
        // One more for the zero at the end.
        let mut text = vec![0u16; cursor + 1];
        let into = LPARAM(text.as_mut_ptr() as isize);
        let copied = ask(window, WM_GETTEXT, WPARAM(text.len()), into)?;
        if copied != cursor {
            return None;
        }
        let from = cursor.saturating_sub(MAX_CHARS as usize);
        Some(String::from_utf16_lossy(&text[from..cursor]))
    }

    pub(super) unsafe fn front_window_answers() -> bool {
        ask(GetForegroundWindow(), WM_NULL, WPARAM(0), LPARAM(0)).is_some()
    }

    /// The box's answer, or `None` from one that hangs or can't be asked.
    unsafe fn ask(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<usize> {
        let mut answer = 0;
        let flags = SMTO_ABORTIFHUNG;
        let sent = SendMessageTimeoutW(window, message, w, l, flags, ANSWER_MS, Some(&mut answer));
        (sent.0 != 0).then_some(answer)
    }
}

/// Reads the text before the cursor through Windows UI Automation, the
/// interface screen readers use.
#[cfg(target_os = "windows")]
mod uia {
    use super::MAX_CHARS;
    use windows::core::{Result, BOOL};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
        IUIAutomationTextPattern2, IUIAutomationTextRange, TextPatternRangeEndpoint_End,
        TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPattern2Id, UIA_TextPatternId,
    };

    /// Must run on a thread with no COM set up yet.
    pub(super) unsafe fn text_before_caret() -> Result<Option<String>> {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let before = read();
        CoUninitialize();
        before
    }

    unsafe fn read() -> Result<Option<String>> {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let element = automation.GetFocusedElement()?;
        if element.CurrentIsPassword()?.as_bool() {
            return Ok(None);
        }
        let Some(cursor) = cursor_range(&element)? else {
            return Ok(None);
        };
        // An empty range at the start of the selection (dictating over a
        // selection replaces it), stretched back MAX_CHARS characters.
        let before = cursor.Clone()?;
        before.MoveEndpointByRange(
            TextPatternRangeEndpoint_End,
            &cursor,
            TextPatternRangeEndpoint_Start,
        )?;
        let moved = before.MoveEndpointByUnit(
            TextPatternRangeEndpoint_Start,
            TextUnit_Character,
            -MAX_CHARS,
        )?;
        let text = before.GetText(MAX_CHARS * 2)?.to_string();
        // An app that says there is text but shows none can't be judged.
        if moved != 0 && text.is_empty() {
            return Ok(None);
        }
        Ok(Some(text))
    }

    /// The selection, or the empty range at the cursor.
    unsafe fn cursor_range(
        element: &IUIAutomationElement,
    ) -> Result<Option<IUIAutomationTextRange>> {
        if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            let selection = pattern.GetSelection()?;
            if selection.Length()? > 0 {
                return Ok(Some(selection.GetElement(0)?));
            }
        }
        if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        {
            let mut active = BOOL::default();
            return Ok(Some(pattern.GetCaretRange(&mut active)?));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(space_before: bool) -> Option<Context> {
        Some(Context {
            starts_sentence: true,
            space_before,
            after_title: false,
        })
    }

    fn mid(space_before: bool) -> Option<Context> {
        Some(Context {
            starts_sentence: false,
            space_before,
            after_title: false,
        })
    }

    fn title() -> Option<Context> {
        Some(Context {
            starts_sentence: false,
            space_before: false,
            after_title: true,
        })
    }

    #[test]
    fn asks_only_classic_text_boxes() {
        let cases = [
            ("Edit", true),
            ("WindowsForms10.EDIT.app.0.28f8107_r8_ad1", true),
            ("ThunderRT6TextBox", true),
            ("TMemo", true),
            ("RICHEDIT50W", false),
            ("RichEditD2DPT", false),
            ("Chrome_RenderWidgetHostHWND", false),
            ("SunAwtFrame", false),
            ("", false),
        ];
        for (class, expected) in cases {
            assert_eq!(is_edit_box(class), expected, "{class}");
        }
    }

    #[test]
    fn reads_the_text_before_the_cursor() {
        let cases = [
            ("", start(false)),
            ("   ", start(false)),
            ("findings\r\n", start(false)),
            ("findings\r", start(false)),
            ("is normal. ", start(false)),
            ("is normal.", start(true)),
            ("is normal?", start(true)),
            ("PLAN: ", start(false)),
            ("\"Yes.\" ", start(false)),
            ("(see above.) ", start(false)),
            ("the patient ", mid(false)),
            ("the patient", mid(true)),
            ("patient, ", mid(false)),
            ("25 mg ", mid(false)),
            ("mg b.i.d. ", mid(false)),
            ("seen by Dr. ", title()),
            ("seen by Dr ", title()),
            ("at St. ", title()),
            ("there is ST ", mid(false)),
            ("aspirin vs. ", mid(false)),
            ("patient (", mid(false)),
            ("patient \"", mid(false)),
            ("is normal. (", start(false)),
            ("table\u{fffc}", None),
        ];
        for (before, expected) in cases {
            assert_eq!(context(before), expected, "before: {before:?}");
        }
    }

    #[test]
    fn sees_whether_a_dictation_went_in() {
        let cases = [
            ("is normal. ", "The heart is normal. ", true),
            ("d\nPLAN:\n", "as needed\r\nPLAN:\r\n ", true),
            ("Pain? No. ", "No. ", true),
            ("PLAN:\n\n", "\r\n\r\n", true),
            ("", "The heart is normal. ", false),
            ("Seen for ", "The heart is normal. ", false),
            ("is normal, ", "The heart is normal. ", false),
        ];
        for (before, text, expected) in cases {
            assert_eq!(ends_alike(before, text), expected, "before: {before:?}");
        }
    }

    #[test]
    fn fits_the_first_word() {
        let pairs = [Replacement {
            from: "the general".into(),
            to: "General Hospital".into(),
            exact_case: false,
            enabled: true,
        }];
        let cases = [
            ("The heart is normal.", mid(true), " the heart is normal."),
            ("The heart is normal.", mid(false), "the heart is normal."),
            ("the heart is normal.", start(false), "The heart is normal."),
            ("the heart", start(true), " The heart"),
            ("I think so.", mid(false), "I think so."),
            ("I'm sure.", mid(false), "I'm sure."),
            ("MRI was normal.", mid(false), "MRI was normal."),
            ("B12 is low.", mid(false), "B12 is low."),
            ("McDonald", mid(false), "McDonald"),
            ("With aspirin", mid(false), "with aspirin"),
            // What MedASR and Cohere wrote for the end of a sentence.
            ("Clear lungs.", mid(false), "clear lungs."),
            ("Metoprolol 25 mg.", mid(false), "metoprolol 25 mg."),
            ("Hospital course.", mid(false), "hospital course."),
            ("Follow-up in May.", mid(false), "follow-up in May."),
            // Names keep their capital, also where they are words too.
            ("Doppler was done.", mid(false), "Doppler was done."),
            ("Holter monitor.", mid(false), "Holter monitor."),
            ("Crohn's disease.", mid(false), "Crohn's disease."),
            ("Lasix 40 mg daily.", mid(false), "Lasix 40 mg daily."),
            ("Swan-Ganz catheter.", mid(false), "Swan-Ganz catheter."),
            ("Graves disease.", mid(false), "Graves disease."),
            ("Smith was consulted.", mid(false), "Smith was consulted."),
            ("White was consulted.", title(), "White was consulted."),
            ("White blood cells.", mid(false), "white blood cells."),
            ("May 5, 2026.", mid(false), "May 5, 2026."),
            ("May need surgery.", mid(false), "may need surgery."),
            // As the doctor's replacement has it.
            ("General Hospital", mid(false), "General Hospital"),
            ("Generally well.", mid(false), "generally well."),
            ("iPhone", start(false), "iPhone"),
            (", and more", mid(true), ", and more"),
            ("\nNew line", mid(true), "\nNew line"),
            ("The heart", None, "The heart"),
        ];
        for (text, context, expected) in cases {
            assert_eq!(fit(text, context, &pairs), expected, "text: {text:?}");
        }
    }

    #[test]
    fn the_lower_case_words_can_be_looked_up() {
        assert!(LOWER_CASE_WORDS.is_sorted());
    }
}
