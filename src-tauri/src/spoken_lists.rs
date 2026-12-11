//! Spoken numbered lists: "Number one, do this. Number two, do that."
//! becomes
//!
//! ```text
//! 1. Do this.
//! 2. Do that.
//! ```
//!
//! Runs on text that `medical_format` has already formatted, so spoken
//! punctuation is real punctuation by now.
//!
//! Rules, chosen so ordinary uses of "number" are left alone:
//! - "number" must be followed by a number from one to twenty, as a word or
//!   digits ("number one", "number 2"). "Number of vessels" never matches.
//! - The marker must start a sentence: the start of the dictation, or after
//!   a line break, ".", "?", "!" or ":" ("PLAN: number one ..."). So "room
//!   number two" or "a number 2 pencil" mid-sentence is untouched.
//! - Exception: once a list has started in this dictation, the exact next
//!   number also starts an item mid-sentence, because people often forget
//!   to say "period" ("number one aspirin number two statin").
//! - A comma, colon, period or semicolon said right after the marker is
//!   dropped, and the item's first letter is capitalised.
//! - Each item goes on its own line. A dictation that opens with item two or
//!   later starts with a line break, since it continues a list from an
//!   earlier dictation. A dictation that opens with item one does not, so a
//!   list can start at the top of an empty field.

use once_cell::sync::Lazy;
use regex::Regex;

static LIST_MARKER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\bnumber[ \t]+(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|\d{1,2})\b[ \t]*[,.:;]?[ \t]*",
    )
    .unwrap()
});

const NUMBER_WORDS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// The item number for a word or digits, if it is 1 to 20.
fn item_number(spoken: &str) -> Option<u32> {
    let lower = spoken.to_lowercase();
    let n = match NUMBER_WORDS.iter().position(|w| *w == lower) {
        Some(index) => index as u32 + 1,
        None => lower.parse().ok()?,
    };
    (1..=20).contains(&n).then_some(n)
}

/// Whether the words after a marker carry on the number itself.
fn continues_the_number(after: &str) -> bool {
    let next = after
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("")
        .to_lowercase();
    next.starts_with(|c: char| c.is_ascii_digit())
        || NUMBER_WORDS[..9].contains(&next.as_str())
        || matches!(next.as_str(), "hundred" | "thousand")
}

/// Whether text written so far ends where a sentence (or line) starts.
fn at_sentence_start(before: &str) -> bool {
    match before.trim_end_matches([' ', '\t']).chars().last() {
        None => true,
        Some(c) => matches!(c, '\n' | '.' | '?' | '!' | ':'),
    }
}

/// Turns spoken "number one", "number two", ... into a numbered list.
pub fn format_numbered_lists(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut last_item: Option<u32> = None;
    let mut rest_start = 0;
    let mut capitalise_next = false;

    for caps in LIST_MARKER.captures_iter(text) {
        let whole = caps.get(0).expect("match");
        let Some(n) = item_number(&caps[1]) else {
            continue;
        };
        // "number twenty five", "number one hundred": not a list item.
        if continues_the_number(&text[whole.end()..]) {
            continue;
        }
        let before = &text[rest_start..whole.start()];
        push_text(&mut out, before, &mut capitalise_next);

        let next_in_list = last_item.is_some_and(|last| n == last + 1);
        if !at_sentence_start(&out) && !next_in_list {
            // Not a list marker: keep the words as they were.
            push_text(&mut out, whole.as_str(), &mut capitalise_next);
            rest_start = whole.end();
            continue;
        }

        // Mid-sentence "... do this number two" leaves a dangling comma.
        let trimmed = out.trim_end_matches([' ', '\t', ',', ';']).len();
        out.truncate(trimmed);
        if out.is_empty() {
            if n > 1 {
                out.push('\n');
            }
        } else if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("{n}. "));
        last_item = Some(n);
        capitalise_next = true;
        rest_start = whole.end();
    }

    if rest_start == 0 {
        return text.to_string();
    }
    push_text(&mut out, &text[rest_start..], &mut capitalise_next);
    out.truncate(out.trim_end_matches([' ', '\t']).len());
    out
}

/// Appends text, upper-casing its first letter if an item just started.
fn push_text(out: &mut String, text: &str, capitalise_next: &mut bool) {
    if !*capitalise_next {
        out.push_str(text);
        return;
    }
    let mut chars = text.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
        out.push_str(chars.as_str());
        *capitalise_next = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(text: &str) -> String {
        format_numbered_lists(text)
    }

    #[test]
    fn plan_with_two_items() {
        assert_eq!(
            f("PLAN: Number one, do this. Number two, do that."),
            "PLAN:\n1. Do this.\n2. Do that."
        );
    }

    #[test]
    fn list_at_start_of_dictation() {
        assert_eq!(
            f("Number one, aspirin 81 mg daily. Number two, repeat echo in 6 months."),
            "1. Aspirin 81 mg daily.\n2. Repeat echo in 6 months."
        );
    }

    #[test]
    fn digits_from_the_model() {
        assert_eq!(
            f("Number 1 start metoprolol. Number 2 follow up."),
            "1. Start metoprolol.\n2. Follow up."
        );
    }

    #[test]
    fn next_item_without_a_spoken_period() {
        assert_eq!(
            f("Number one aspirin, number two statin, number three follow up"),
            "1. Aspirin\n2. Statin\n3. Follow up"
        );
    }

    #[test]
    fn continuing_a_list_from_an_earlier_dictation() {
        assert_eq!(f("Number two, do that."), "\n2. Do that.");
    }

    #[test]
    fn item_on_a_new_line_already() {
        assert_eq!(f("PLAN:\n\nNumber one do this."), "PLAN:\n\n1. Do this.");
    }

    #[test]
    fn ordinary_uses_of_number_are_untouched() {
        for text in [
            "Number of vessels involved: three.",
            "The patient is in room number two.",
            "She uses a number 2 pencil.",
            "A number of issues were discussed.",
            "Number twenty five is not a list item.",
            "Number 25 is out of range.",
            "Numbered items stay as they are.",
        ] {
            assert_eq!(f(text), text, "{text}");
        }
    }

    #[test]
    fn mid_sentence_number_after_a_list_must_be_the_next_one() {
        // "number two" here is not item 2 because 1 never started a list.
        assert_eq!(f("Stable. Room number two."), "Stable. Room number two.");
        // After item 1, a mid-sentence "number three" is not the next item.
        assert_eq!(
            f("Number one check room number three."),
            "1. Check room number three."
        );
    }

    #[test]
    fn marker_after_question_or_exclamation() {
        assert_eq!(f("Why? Number one, cost."), "Why?\n1. Cost.");
    }

    #[test]
    fn marker_alone() {
        assert_eq!(f("Number one"), "1.");
        assert_eq!(f("Number one."), "1.");
    }

    #[test]
    fn text_without_markers_is_unchanged() {
        assert_eq!(f(""), "");
        assert_eq!(f("No acute findings. "), "No acute findings. ");
    }
}
