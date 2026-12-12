//! Aesplin: keeps only the punctuation a doctor dictates in Medical
//! Dictation, unless the Auto Punctuation setting is on.
//!
//! MedASR marks dictated punctuation as commands ("{period}"), but it also
//! types a plain "." or "," on its own now and then, as in "lungs are
//! clear. {period}". This pass runs on MedASR's raw text, before
//! `medical_format`, and removes that unmarked punctuation.
//!
//! Rules:
//! - A ".", ",", ";", ":", "?" or "!" at the end of a word (before a space,
//!   a command, a heading or the end) is removed.
//! - Punctuation inside a word or number is kept: "10:30", "2.5", "1,000".
//! - Letter-dot abbreviations keep their dots: "b.i.d.", "e.g.", "p.r.n.".
//! - Everything else, including hyphens, slashes and brackets, is kept.

use once_cell::sync::Lazy;
use regex::{Captures, Regex};

/// A word, the sentence punctuation that ends it, and what follows.
static ENDING_PUNCT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\S*?)([.,;:?!]+)(\s|[{\[<]|$)").unwrap());
/// "b.i.d", "e.g", "p.r.n": single letters joined by dots.
static ABBREVIATION: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?:[A-Za-z]\.)+[A-Za-z]$").unwrap());

/// Removes the punctuation MedASR typed without it being dictated. See the
/// module docs for the rules.
pub fn strip(raw: &str) -> String {
    ENDING_PUNCT
        .replace_all(raw, |caps: &Captures| {
            if ABBREVIATION.is_match(&caps[1]) {
                caps[0].to_string()
            } else {
                format!("{}{}", &caps[1], &caps[3])
            }
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undictated_punctuation_is_removed() {
        assert_eq!(
            strip("lungs are clear. {period}"),
            "lungs are clear {period}"
        );
        assert_eq!(
            strip("heart normal, lungs clear."),
            "heart normal lungs clear"
        );
        assert_eq!(strip("is it stable? yes!</s>"), "is it stable yes</s>");
        assert_eq!(
            strip("[PLAN]: rest.[IMPRESSION]"),
            "[PLAN] rest[IMPRESSION]"
        );
    }

    #[test]
    fn dictated_commands_are_kept() {
        let raw = "[IMPRESSION] {colon} no acute findings {period} {new paragraph}";
        assert_eq!(strip(raw), raw);
    }

    #[test]
    fn punctuation_inside_words_and_numbers_is_kept() {
        assert_eq!(strip("at 10:30 give 2.5 mg"), "at 10:30 give 2.5 mg");
        assert_eq!(strip("1,000 units"), "1,000 units");
        assert_eq!(strip("at 10:30."), "at 10:30");
    }

    #[test]
    fn abbreviations_keep_their_dots() {
        assert_eq!(
            strip("metoprolol b.i.d. and e.g. nitrates p.r.n."),
            "metoprolol b.i.d. and e.g. nitrates p.r.n."
        );
        // Other abbreviations lose a final dot, as any word does.
        assert_eq!(strip("seen by Dr. Smith"), "seen by Dr Smith");
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(strip("no acute findings"), "no acute findings");
        assert_eq!(strip(""), "");
    }
}
