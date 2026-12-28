//! Aesplin: sets MedASR's text beside the second typist's, word by word, to
//! find where they differ. `garbled_words` and `second_opinion` decide what
//! to do about it.

use std::ops::Range;

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::dates::compare_in_digits;
use crate::taught_words::is_stand_in;

/// A word, and how it is compared.
#[derive(Clone, Debug)]
pub struct Word<'a> {
    pub text: &'a str,
    /// Its letters and digits in lower case: all that counts, besides the point
    /// in "107.0" and the like (`INSIDE_NUMBER`). What MedASR shortens and the
    /// second typist spells out has the same key.
    pub key: String,
    /// Part of dictated punctuation, such as both words of "new paragraph",
    /// or a taught word: the second typist's words never take its place.
    pub command: bool,
}

/// "107.0" is not 1070, and "20/26" is not 2026.
static INSIDE_NUMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"[./:]\d").unwrap());
/// "3rd" is 3.
static ORDINAL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(\d+)(st|nd|rd|th)$").unwrap());

impl<'a> Word<'a> {
    fn new(text: &'a str) -> Self {
        let inside: Vec<usize> = INSIDE_NUMBER.find_iter(text).map(|m| m.start()).collect();
        let key = text.char_indices();
        let key = key.filter(|(at, c)| c.is_alphanumeric() || inside.contains(at));
        let key: String = key.flat_map(|(_, c)| c.to_lowercase()).collect();
        let key = ORDINAL.replace(&key, "$1").into_owned();
        let key = match key.as_str() {
            "milliliters" => "ml".to_string(),
            "millimeters" => "mm".to_string(),
            "doctor" => "dr".to_string(),
            _ => key,
        };
        Self {
            text,
            key,
            command: false,
        }
    }
}

/// MedASR writes dictated punctuation in braces: "{new paragraph}".
pub fn typed_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<Word<'a>> {
    let mut open = false;
    let words = words.into_iter().map(|text| {
        let command = open || text.starts_with('{');
        open = command && !text.contains('}');
        let command = command || is_stand_in(text);
        let mut word = Word::new(text);
        if word.key == "newline" {
            word.key = "line".to_string(); // The second typist writes two words.
        }
        Word { command, ..word }
    });
    let mut words: Vec<Word> = words.collect();
    compare_in_digits(&mut words);
    words
}

/// The second typist writes it out: "period", "new paragraph".
pub fn heard_words(text: &str) -> Vec<Word<'_>> {
    let mut words: Vec<Word> = text.split_whitespace().map(Word::new).collect();
    for i in 0..words.len() {
        let before = i.checked_sub(1).map(|i| words[i].key.clone());
        match words[i].key.as_str() {
            // "Coma" and "karma" are "comma", misheard.
            "period" | "comma" | "coma" | "karma" | "colon" | "semicolon" | "hyphen" | "slash"
            | "parenthesis" => {
                words[i].command = true;
            }
            "paragraph" | "line" if matches!(before.as_deref(), Some("new" | "next")) => {
                words[i - 1].command = true;
                words[i].command = true;
            }
            _ => {}
        }
    }
    words
}

/// The words without dictated punctuation.
pub fn plain(words: &[Word]) -> String {
    let words = words
        .iter()
        .filter(|word| !word.command || is_stand_in(word.text));
    words.map(|word| word.text).collect::<Vec<_>>().join(" ")
}

/// A stretch where two texts differ: its place in the first, and in the
/// second. Either can be empty, when only the other has words there.
pub type Difference = (Range<usize>, Range<usize>);

/// The stretches where `a` and `b` differ, in order. Between them the words
/// are the same: as many as can be lined up.
pub fn differences(a: &[Word], b: &[Word]) -> Vec<Difference> {
    // alike[at(i, j)] is how many words a[i..] and b[j..] can share.
    let at = |i: usize, j: usize| i * (b.len() + 1) + j;
    let same = |i: usize, j: usize| i < a.len() && j < b.len() && a[i].key == b[j].key;
    let mut alike = vec![0; at(a.len(), b.len()) + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            alike[at(i, j)] = if same(i, j) {
                1 + alike[at(i + 1, j + 1)]
            } else {
                alike[at(i + 1, j)].max(alike[at(i, j + 1)])
            };
        }
    }

    let mut found = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if same(i, j) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let start = (i, j);
        while !same(i, j) && (i < a.len() || j < b.len()) {
            if i < a.len() && alike[at(i + 1, j)] == alike[at(i, j)] {
                i += 1;
            } else {
                j += 1;
            }
        }
        found.push((start.0..i, start.1..j));
    }
    found
}

/// One place in the dictation, in two versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Place {
    /// A few of the words before and after it, to find it by.
    pub before: String,
    pub after: String,
    /// What MedASR wrote there, and what the second typist did.
    pub typed: String,
    pub heard: String,
}

impl Place {
    pub fn new(typed: &[Word], place: &Range<usize>, heard: &[Word]) -> Self {
        let plain_words = |words: &[Word]| -> Vec<String> {
            let text = plain(words).replace(['[', ']'], "");
            text.split_whitespace().map(str::to_string).collect()
        };
        let before = plain_words(&typed[..place.start]);
        let after = plain_words(&typed[place.end..]);
        Self {
            before: before[before.len().saturating_sub(3)..].join(" "),
            after: after[..after.len().min(3)].join(" "),
            typed: plain(&typed[place.clone()]),
            heard: plain(heard),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(a: &str, b: &str) -> Vec<(String, String)> {
        let (a, b) = (typed_words(a.split_whitespace()), heard_words(b));
        let text = |words: &[Word]| words.iter().map(|w| w.text).collect::<Vec<_>>().join(" ");
        differences(&a, &b)
            .into_iter()
            .map(|(x, y)| (text(&a[x]), text(&b[y])))
            .collect()
    }

    #[test]
    fn only_what_differs_is_found() {
        for (a, b, expected) in [
            ("no chest pain", "No chest pain.", vec![]),
            ("", "", vec![]),
            ("no chest pain", "new chest pain", vec![("no", "new")]),
            // Words only one of them has, at each end and between.
            ("chest pain", "no chest pain", vec![("", "no")]),
            ("chest pain", "chest pain today", vec![("", "today")]),
            ("the left and right", "the right", vec![("left and", "")]),
            ("", "all of it", vec![("", "all of it")]),
            // Two places in one text, and words split another way.
            (
                "metopro lol for no angina",
                "metoprolol for new angina",
                vec![("metopro lol", "metoprolol"), ("no", "new")],
            ),
            // Dictated punctuation is the same in braces and written out.
            (
                "[PLAN] {colon} rest {period} {new paragraph}",
                "Plan colon rest, period, new paragraph.",
                vec![],
            ),
            // So is what MedASR shortens.
            (
                "Dr. {comma} 10 mL and 5 mm",
                "Doctor, comma, 10 milliliters and 5 millimeters.",
                vec![],
            ),
            // A lost decimal point counts, but not a comma or a full stop.
            (
                "250,000 up to 1070. Then 24/26 on the 3rd",
                "2,50,000 up to 107.0. Then 24/26 on the 3.",
                vec![("1070.", "107.0.")],
            ),
        ] {
            let expected: Vec<_> = expected
                .into_iter()
                .map(|(x, y)| (x.to_string(), y.to_string()))
                .collect();
            assert_eq!(found(a, b), expected, "{a:?} and {b:?}");
        }
    }

    #[test]
    fn dictated_punctuation_is_known_in_both() {
        let commands = |words: Vec<Word>| {
            let words = words.into_iter().filter(|word| word.command);
            words.map(|word| word.key).collect::<Vec<_>>()
        };
        let typed = "new pain {comma} rest {new paragraph} new line";
        assert_eq!(
            commands(typed_words(typed.split_whitespace())),
            ["comma", "new", "paragraph"]
        );
        let heard = "New pain, comma, rest, new paragraph. In line with this, period.";
        assert_eq!(
            commands(heard_words(heard)),
            ["comma", "new", "paragraph", "period"]
        );
    }

    #[test]
    fn a_place_has_a_few_plain_words_around_it() {
        let typed = "[PLAN] {colon} he has no chest pain {comma} and is well";
        let typed = typed_words(typed.split_whitespace());
        let heard = heard_words("new");
        assert_eq!(
            Place::new(&typed, &(4..5), &heard),
            Place {
                before: "PLAN he has".into(),
                after: "chest pain and".into(),
                typed: "no".into(),
                heard: "new".into(),
            }
        );
    }
}
