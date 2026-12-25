//! Aesplin: the Direct paste method on Windows and Macs, typed one key at a
//! time (`mac_typing` presses the keys on a Mac).
//!
//! Handy types the whole dictation as one burst of input. Apps reached through
//! Citrix or Remote Desktop can drop or reorder keys that arrive that fast, so
//! Aesplin sends one key, waits [`KEY_PAUSE`], and sends the next. Dragon does
//! the same, with a configurable keystroke delay.
//!
//! Line breaks are sent as the Enter key and tabs as the Tab key, and nothing
//! else: Handy's typing would also send each one as a character, which some
//! apps turn into a second line break. A carriage return is dropped, so a
//! Windows line ending (CRLF) is one Enter. Every other character is typed as
//! it is.
//!
//! Typing stops if another window comes to the front, so the rest of a
//! dictation never lands in a different app or a different patient's chart.
//! The doctor is told with the "Typing Stopped" notice.

use std::time::Duration;

/// The pause between two keys. 5 ms is about 200 characters a second, so a
/// 500-character report takes under 3 seconds.
pub const KEY_PAUSE: Duration = Duration::from_millis(5);

/// One key to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keystroke {
    Char(char),
    Enter,
    Tab,
}

/// The keys that type `text`, in order.
pub fn keystrokes(text: &str) -> impl Iterator<Item = Keystroke> + '_ {
    text.chars().filter_map(|c| match c {
        '\r' => None,
        '\n' => Some(Keystroke::Enter),
        '\t' => Some(Keystroke::Tab),
        c => Some(Keystroke::Char(c)),
    })
}

/// How `type_text`'s error starts when part of the text may have gone in.
pub const STOPPED: &str = "Stopped typing";

/// The error `type_text` returns when another window came to the front.
pub const WINDOW_CHANGED: &str = "Stopped typing: another window came to the front";

/// Types `text` by calling `send` for each key, pausing [`KEY_PAUSE`] between
/// keys. Before each key it asks `same_window` whether the window it started
/// typing into is still in front, and stops with [`WINDOW_CHANGED`] if not.
/// Stops at the first key that fails, with [`STOPPED`] if any went in before.
pub fn type_text(
    text: &str,
    mut same_window: impl FnMut() -> bool,
    mut send: impl FnMut(Keystroke) -> Result<(), String>,
) -> Result<(), String> {
    for (i, key) in keystrokes(text).enumerate() {
        if i > 0 {
            std::thread::sleep(KEY_PAUSE);
        }
        if !same_window() {
            return Err(WINDOW_CHANGED.to_string());
        }
        send(key).map_err(|e| if i > 0 { format!("{STOPPED}: {e}") } else { e })?;
    }
    Ok(())
}

/// The window in front, as a number to compare. None when there is none.
#[cfg(target_os = "windows")]
pub fn foreground_window() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: GetForegroundWindow takes no arguments; the handle is only
    // compared, never used.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then_some(window.0 as isize)
}

#[cfg(test)]
mod tests {
    use super::Keystroke::{Char, Enter, Tab};
    use super::*;

    fn keys(text: &str) -> Vec<Keystroke> {
        keystrokes(text).collect()
    }

    #[test]
    fn plain_text_is_one_key_per_character() {
        assert_eq!(keys("Hi."), vec![Char('H'), Char('i'), Char('.')]);
    }

    #[test]
    fn accents_and_symbols_are_typed_as_they_are() {
        assert_eq!(
            keys("37°é"),
            vec![Char('3'), Char('7'), Char('°'), Char('é')]
        );
    }

    #[test]
    fn line_breaks_are_one_enter_each() {
        assert_eq!(keys("a\nb"), vec![Char('a'), Enter, Char('b')]);
        assert_eq!(keys("a\r\nb"), vec![Char('a'), Enter, Char('b')]);
        assert_eq!(keys("a\n\nb"), vec![Char('a'), Enter, Enter, Char('b')]);
    }

    #[test]
    fn tab_is_the_tab_key() {
        assert_eq!(keys("a\tb"), vec![Char('a'), Tab, Char('b')]);
    }

    #[test]
    fn empty_text_sends_nothing() {
        let mut sent = 0;
        type_text(
            "",
            || true,
            |_| {
                sent += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(sent, 0);
    }

    #[test]
    fn stops_at_the_first_failed_key() {
        let mut sent = Vec::new();
        let result = type_text(
            "abc",
            || true,
            |key| {
                sent.push(key);
                if key == Char('b') {
                    Err("blocked".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err("Stopped typing: blocked".to_string()));
        assert_eq!(sent, vec![Char('a'), Char('b')]);
    }

    #[test]
    fn stops_when_another_window_comes_to_the_front() {
        // The doctor clicks another window after two keys.
        let mut checks = 0;
        let mut sent = Vec::new();
        let result = type_text(
            "abcd",
            || {
                checks += 1;
                checks <= 2
            },
            |key| {
                sent.push(key);
                Ok(())
            },
        );
        assert_eq!(result, Err(WINDOW_CHANGED.to_string()));
        assert_eq!(sent, vec![Char('a'), Char('b')]);
    }

    #[test]
    fn types_everything_while_the_window_stays() {
        let mut sent = Vec::new();
        let result = type_text(
            "ab\nc",
            || true,
            |key| {
                sent.push(key);
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(sent, vec![Char('a'), Char('b'), Enter, Char('c')]);
    }
}
