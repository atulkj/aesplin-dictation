//! Aesplin: the Direct paste method on Windows, typed one key at a time.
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

/// Types `text` by calling `send` for each key, pausing [`KEY_PAUSE`] between
/// keys. Stops at the first key that fails.
pub fn type_text(
    text: &str,
    mut send: impl FnMut(Keystroke) -> Result<(), String>,
) -> Result<(), String> {
    for (i, key) in keystrokes(text).enumerate() {
        if i > 0 {
            std::thread::sleep(KEY_PAUSE);
        }
        send(key)?;
    }
    Ok(())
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
        type_text("", |_| {
            sent += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sent, 0);
    }

    #[test]
    fn stops_at_the_first_failed_key() {
        let mut sent = Vec::new();
        let result = type_text("abc", |key| {
            sent.push(key);
            if key == Char('b') {
                Err("blocked".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err("blocked".to_string()));
        assert_eq!(sent, vec![Char('a'), Char('b')]);
    }
}
