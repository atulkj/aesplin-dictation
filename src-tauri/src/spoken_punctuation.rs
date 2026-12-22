//! Aesplin: spoken punctuation for Everyday Dictation.
//!
//! MedASR marks a spoken "period" as a command (see `medical_format`).
//! Cohere Transcribe, Everyday Dictation's model, writes it as a word, and
//! usually adds its own punctuation at the pause around it. From a real
//! dictation: "in everyday models. Period. Do you know how they do that?
//! Question mark? Is that". This pass turns those words into the punctuation
//! they name: "in everyday models. Do you know how they do that? Is that".
//!
//! Rules:
//! - "Comma", "semicolon", "question mark", "exclamation mark" and "new
//!   paragraph" are always commands. People rarely say them as words.
//! - "Period", "full stop", "colon" and "new line" are also ordinary words,
//!   so they are commands only between two pauses. Before: the model's
//!   punctuation, a line break or the start of the dictation. After: the
//!   model's punctuation, a line break or the end, unless another command
//!   comes just before ("comma new line thanks"). "A period of two weeks",
//!   "after a waiting period.", "the sigmoid colon" and "Colon cancer
//!   screening" are left alone.
//! - "Colon" is also a word as the item before the last in a list: a comma
//!   before it and ", and" or ", or" after it ("breast, colon, and ovarian
//!   cancer"). Other lists look the same as a dictated colon ("Plan, colon,
//!   start aspirin"), so there it stays a command.
//! - Spoken punctuation replaces the model's punctuation on either side of
//!   it, so nothing doubles. A spoken line break keeps the punctuation before
//!   it ("Dear Sam, new paragraph" gives "Dear Sam," and a blank line).
//! - After a spoken ".", "?", "!" or line break, the next word is capitalised,
//!   unless it already has a capital after its first letter ("pH", "mL",
//!   "eGFR" stay as written).
//! - A period just before a digit is a decimal point, never the model's
//!   punctuation: "Give comma .5 mg" keeps ".5".
//! - Everything else, including punctuation the model wrote on its own, is
//!   left as it was.
//!
//! The symbols come from MedASR's `TOKEN_MAP`, so both dictations agree.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::medical_format::{token_value, SENTENCE_END};

/// The spoken punctuation Everyday Dictation understands, and whether the
/// word is also an ordinary word (then it needs a pause before it).
const COMMANDS: &[(&str, bool)] = &[
    ("comma", false),
    ("semicolon", false),
    ("semi colon", false),
    ("question mark", false),
    ("exclamation mark", false),
    ("exclamation point", false),
    ("new paragraph", false),
    ("period", true),
    ("full stop", true),
    ("colon", true),
    ("new line", true),
];

/// Punctuation the model writes at a pause.
const MODEL_PUNCT: &[char] = &['.', ',', ';', ':', '!', '?'];
const SPACES: &[char] = &[' ', '\t'];

/// Any command, as a whole word or words ("question mark", "Question-mark").
static COMMAND: Lazy<Regex> = Lazy::new(|| {
    let words: Vec<String> = COMMANDS
        .iter()
        .map(|(words, _)| words.replace(' ', "[ -]"))
        .collect();
    Regex::new(&format!(r"(?i)\b(?:{})\b", words.join("|"))).unwrap()
});

/// Whether a spoken command needs a pause before it to count.
fn needs_pause(spoken: &str) -> bool {
    let key = spoken.to_lowercase().replace('-', " ");
    COMMANDS
        .iter()
        .any(|(words, ordinary)| *ordinary && *words == key)
}

/// What follows the item before the last in a list: ", and" or ", or".
static LAST_ITEM: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^[ \t]*,[ \t]*(?:and|or)\b").unwrap());

/// Whether a spoken "colon" is the organ in a list ("breast, colon, and
/// ovarian cancer"), not the punctuation mark.
fn is_listed_colon(spoken: &str, before: &str, after: &str) -> bool {
    spoken.eq_ignore_ascii_case("colon")
        && before.trim_end_matches(SPACES).ends_with(',')
        && LAST_ITEM.is_match(after)
}

/// Whether `after` starts at a pause: nothing, a line break or punctuation.
fn starts_at_pause(after: &str) -> bool {
    after
        .trim_start_matches(SPACES)
        .chars()
        .next()
        .is_none_or(|c| c == '\n' || MODEL_PUNCT.contains(&c))
}

/// Whether `before` ends at a pause: nothing, a line break or punctuation.
fn ends_at_pause(before: &str) -> bool {
    before
        .trim_end_matches(SPACES)
        .chars()
        .last()
        .is_none_or(|c| c == '\n' || MODEL_PUNCT.contains(&c))
}

/// Skips the model's punctuation at the start of `text`. A period before a
/// digit is a decimal point (".5 mg"), so it stays.
fn skip_model_punct(text: &str) -> &str {
    let mut rest = text;
    while let Some(c) = rest.chars().next().filter(|c| MODEL_PUNCT.contains(c)) {
        let after = &rest[c.len_utf8()..];
        if c == '.' && after.starts_with(|d: char| d.is_ascii_digit()) {
            break;
        }
        rest = after;
    }
    rest
}

/// Appends `segment`, capitalising its first word if `capitalise` is set.
/// The flag is cleared once anything but white space has been appended.
fn push_segment(out: &mut String, segment: &str, capitalise: &mut bool) {
    if !*capitalise {
        out.push_str(segment);
        return;
    }
    match segment.find(|c: char| !c.is_whitespace()) {
        Some(i) => {
            out.push_str(&segment[..i]);
            out.push_str(&crate::medical_format::capitalise(&segment[i..]));
            *capitalise = false;
        }
        None => out.push_str(segment),
    }
}

/// Turns spoken punctuation in Everyday Dictation's text into symbols. See
/// the module docs for the rules.
pub fn format(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Text before this has been appended or consumed by a command.
    let mut copied_to = 0;
    let mut capitalise = false;
    for found in COMMAND.find_iter(text) {
        let spoken = found.as_str();
        let pending = &text[copied_to..found.start()];
        // A command just before counts as a pause ("comma new line").
        let after_command = pending.trim_matches(SPACES).is_empty() && !out.is_empty();
        let paused = if after_command {
            ends_at_pause(&out)
        } else {
            ends_at_pause(pending)
        };
        let paused_after = after_command || starts_at_pause(&text[found.end()..]);
        if needs_pause(spoken) && !(paused && paused_after) {
            continue;
        }
        if is_listed_colon(spoken, pending, &text[found.end()..]) {
            continue;
        }
        let Some(value) = token_value(spoken) else {
            continue;
        };
        push_segment(&mut out, pending, &mut capitalise);

        let line_break = value.starts_with('\n');
        // The model's own punctuation gives way to the spoken one.
        let kept = if line_break {
            out.trim_end_matches(SPACES).len()
        } else {
            out.trim_end_matches(|c| SPACES.contains(&c) || MODEL_PUNCT.contains(&c))
                .len()
        };
        out.truncate(kept);
        out.push_str(value);

        let after = &text[found.end()..];
        let mut rest = skip_model_punct(after.trim_start_matches(SPACES));
        if line_break {
            rest = rest.trim_start_matches(SPACES);
        } else if rest.starts_with(|c: char| c.is_alphanumeric() || c == '.') {
            // A word, or a decimal point that `skip_model_punct` kept.
            out.push(' ');
        }
        copied_to = text.len() - rest.len();
        capitalise = SENTENCE_END.contains(&value);
    }
    push_segment(&mut out, &text[copied_to..], &mut capitalise);
    out.trim_end_matches(SPACES).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_everyday_dictation() {
        // AJ's dictation, as Cohere Transcribe wrote it.
        assert_eq!(
            format("You can dictate the punctuation in everyday models. Period. Do you know how they do that? Question mark? Is that something that we can add?"),
            "You can dictate the punctuation in everyday models. Do you know how they do that? Is that something that we can add?"
        );
    }

    #[test]
    fn always_commands_need_no_pause() {
        assert_eq!(
            format("Dear Sam comma thanks for your letter"),
            "Dear Sam, thanks for your letter"
        );
        assert_eq!(
            format("Is it ready question mark great exclamation mark"),
            "Is it ready? Great!"
        );
        assert_eq!(
            format("Bring the forms semicolon the rest can wait"),
            "Bring the forms; the rest can wait"
        );
    }

    #[test]
    fn spoken_punctuation_replaces_the_models() {
        assert_eq!(format("See you then, period."), "See you then.");
        assert_eq!(
            format("Is it ready, question mark? Great, exclamation point."),
            "Is it ready? Great!"
        );
        assert_eq!(
            format("It works, period, and then it stops"),
            "It works. And then it stops"
        );
        assert_eq!(
            format("Bring these. Colon. Forms, comma, letters."),
            "Bring these: Forms, letters."
        );
    }

    #[test]
    fn ordinary_words_are_left_alone() {
        for text in [
            "Rest for a period of two weeks.",
            "It ends after a waiting period.",
            "The sigmoid colon is normal.",
            "We will draw a new line under it.",
            "It came to a full stop.",
            // A pause before but none after: the word starts a sentence.
            "Colon cancer screening is due.",
            "Bowel prep. Colon was clean.",
            "End of first trimester. Period was regular.",
            "Period pain is worse.",
            "Seen today. New line of therapy started.",
            "Stable. Full stop of anticoagulation advised.",
        ] {
            assert_eq!(format(text), text);
        }
    }

    #[test]
    fn colon_in_a_list_is_a_word() {
        for text in [
            "Family history of breast, colon, and ovarian cancer.",
            "He had lung, colon, and prostate cancer.",
            "Polyps in the cecum, colon, or rectum.",
        ] {
            assert_eq!(format(text), text);
        }
    }

    #[test]
    fn a_dictated_colon_is_still_a_symbol() {
        let cases = [
            ("Plan, colon, start aspirin.", "Plan: start aspirin."),
            ("Plan. Colon. Start aspirin.", "Plan: Start aspirin."),
            (
                "Medications, colon, aspirin, statin and ramipril.",
                "Medications: aspirin, statin and ramipril.",
            ),
            ("Plan, colon.", "Plan:"),
            // Only "colon" is an organ: "period" keeps its rule.
            (
                "It works, period, and then it stops",
                "It works. And then it stops",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(format(text), expected, "{text}");
        }
    }

    #[test]
    fn line_breaks_keep_the_punctuation_before_them() {
        assert_eq!(
            format("Dear Sam, new paragraph. Thanks for your letter."),
            "Dear Sam,\n\nThanks for your letter."
        );
        assert_eq!(
            format("Kind regards, comma, new line, Sam."),
            "Kind regards,\nSam."
        );
        assert_eq!(format("Hi Sam comma new line thanks"), "Hi Sam,\nThanks");
        assert_eq!(format("New paragraph. thanks again."), "\n\nThanks again.");
    }

    #[test]
    fn a_trailing_new_paragraph_is_kept() {
        assert_eq!(format("See you soon. New paragraph."), "See you soon.\n\n");
        assert_eq!(format("New paragraph."), "\n\n");
    }

    #[test]
    fn commands_in_a_row() {
        assert_eq!(
            format("That's all. Period. New paragraph. Best wishes."),
            "That's all.\n\nBest wishes."
        );
    }

    #[test]
    fn any_case_and_hyphens() {
        assert_eq!(format("Really QUESTION-MARK"), "Really?");
        assert_eq!(format("Wait, semi-colon, then go"), "Wait; then go");
    }

    #[test]
    fn a_decimal_point_after_a_command_stays() {
        let cases = [
            ("Give comma .5 mg daily", "Give, .5 mg daily"),
            ("Dose comma .25 mg", "Dose, .25 mg"),
            ("Give comma 0.5 mg daily", "Give, 0.5 mg daily"),
            ("Dose. New line. .5 mg", "Dose.\n.5 mg"),
            ("Dose semicolon .5 mg", "Dose; .5 mg"),
            // The model's own punctuation still gives way to the spoken one.
            ("See you then, comma. thanks", "See you then, thanks"),
        ];
        for (text, expected) in cases {
            assert_eq!(format(text), expected, "{text}");
        }
    }

    #[test]
    fn mixed_case_units_keep_their_case() {
        let cases = [
            ("Results new paragraph pH 7.32", "Results\n\npH 7.32"),
            ("Units new paragraph mL", "Units\n\nmL"),
            (
                "Renal function new paragraph eGFR 45",
                "Renal function\n\neGFR 45",
            ),
            ("Is it low question mark pH 7.2", "Is it low? pH 7.2"),
            // Ordinary words are still capitalised.
            ("Hello new paragraph thanks", "Hello\n\nThanks"),
        ];
        for (text, expected) in cases {
            assert_eq!(format(text), expected, "{text}");
        }
    }

    #[test]
    fn plain_text_passes_through() {
        let text = "Thanks for the referral. I saw Mrs Jones today, and she is well!";
        assert_eq!(format(text), text);
        assert_eq!(format(""), "");
    }

    #[test]
    fn every_command_has_a_symbol() {
        for (words, _) in COMMANDS {
            assert!(token_value(words).is_some(), "{words} is not in TOKEN_MAP");
        }
    }
}
