//! Aesplin: the places where the second typist heard something else that
//! matters. Nothing here changes the text: the doctor sees both versions on
//! the card beside the floating microphone. `second_typist` runs it.
//!
//! Most differences between two typists don't matter. Only these count:
//!
//! 1. Only one of them wrote "no" or a word like it, such as "denies" or
//!    "non-ischemic".
//! 2. A word against its opposite, such as "hyper..." and "hypo..."
//!    ([`OPPOSITES`]).
//! 3. One number against another, such as 15 against 50, or 1070 against 107.0.
//! 4. Speech that MedASR left out: at least [`LEFT_OUT`] more words there.
//! 5. MedASR wrote a word that doesn't exist, and what the second typist heard
//!    wasn't good enough to go in (`garbled_words`).
//! 6. The second typist heard a date (`dates`), and it couldn't go in.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::dates::{apart, in_digits};
use crate::garbled_words::RealWords;
use crate::word_diff::{differences, heard_words, plain, typed_words, Place, Word};

const LEFT_OUT: usize = 6;

/// How the words start.
const OPPOSITES: [(&str, &str); 12] = [
    ("hyper", "hypo"),
    ("tachy", "brady"),
    ("increas", "decreas"),
    ("left", "right"),
    ("regular", "irregular"),
    ("normal", "abnormal"),
    ("stable", "unstable"),
    ("controlled", "uncontrolled"),
    ("symptomatic", "asymptomatic"),
    ("compensated", "decompensated"),
    ("positive", "negative"),
    ("mg", "mcg"),
];

/// "Isn't" and the like are written without their apostrophe, as compared.
static SAYS_NO: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        "^(no|not|non.*|nil|never|without|denie[sd]|cannot|(are|ca|could|did|does|do|had|has|have|is|was|were|wo)nt)$",
    )
    .unwrap()
});
static NUMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d+(?:[.,]\d+)*|\.\d+").unwrap());

/// Whether a word is "no" or one like it. It is in lower case.
pub fn says_no(word: &str) -> bool {
    SAYS_NO.is_match(word)
}

/// Compares MedASR's words, as they go in, with the second typist's text for
/// the same speech.
pub fn disagreements(typed: &[String], heard: &str, real: &RealWords) -> Vec<Place> {
    // A place that was filled in holds several words.
    let typed = typed_words(typed.iter().flat_map(|words| words.split_whitespace()));
    let heard = in_digits(heard);
    let heard = heard_words(&heard);
    apart(&typed, &heard, differences(&typed, &heard))
        .into_iter()
        .filter(|part| {
            let (place, other) = &part.place;
            let (typed, heard) = (&typed[place.clone()], &heard[other.clone()]);
            part.date
                || matters(typed, heard)
                || typed
                    .iter()
                    .any(|word| !word.command && real.is_garbled(word.text))
        })
        .map(|part| part.place)
        .map(|(place, other)| Place::new(&typed, &place, &heard[other]))
        .collect()
}

fn matters(typed: &[Word], heard: &[Word]) -> bool {
    let keys = |words: &[Word]| -> Vec<String> {
        let words = words.iter().filter(|word| !word.command);
        words.map(|word| word.key.clone()).collect()
    };
    let (typed_keys, heard_keys) = (keys(typed), keys(heard));
    heard_keys.len() >= typed_keys.len() + LEFT_OUT
        || one_says_no(&typed_keys, &heard_keys)
        || opposites(&typed_keys, &heard_keys)
        || other_number(&numbers(&plain(typed)), &numbers(&plain(heard)))
}

fn one_says_no(typed: &[String], heard: &[String]) -> bool {
    // "Norepinephrine" heard as "no epinephrine".
    if let ([one], [no, rest]) = (typed, heard) {
        if one.starts_with(no.as_str()) && one.ends_with(rest.as_str()) {
            return false;
        }
    }
    let any = |words: &[String]| words.iter().any(|word| says_no(word));
    any(typed) != any(heard)
}

fn opposites(typed: &[String], heard: &[String]) -> bool {
    let has = |words: &[String], prefix: &str| {
        let mut words = words.iter();
        words.any(|word| word.starts_with(prefix))
    };
    OPPOSITES.iter().any(|(one, other)| {
        let typed = (has(typed, one), has(typed, other));
        let heard = (has(heard, one), has(heard, other));
        typed.0 != typed.1 && heard == (typed.1, typed.0)
    })
}

/// Each has a number that the other doesn't.
fn other_number(typed: &[String], heard: &[String]) -> bool {
    let lacks = |one: &[String], other: &[String]| other.iter().any(|n| !one.contains(n));
    lacks(typed, heard) && lacks(heard, typed)
}

/// The numbers in `text`, written one way: "1,200" is 1200, "2.0" is 2 and
/// ".5" is 0.5.
fn numbers(text: &str) -> Vec<String> {
    let found = NUMBER.find_iter(text).map(|number| {
        let number = number.as_str().replace(',', "");
        match number.split_once('.') {
            Some((whole, part)) => {
                let whole = if whole.is_empty() { "0" } else { whole };
                let number = format!("{whole}.{part}");
                number
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            }
            None => number,
        }
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str, heard: &str) -> Vec<(String, String)> {
        let typed: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        let places = disagreements(&typed, heard, &RealWords::with([])).into_iter();
        places.map(|place| (place.typed, place.heard)).collect()
    }

    #[test]
    fn what_matters_is_found() {
        for (typed, heard, expected) in [
            ("he has no angina", "He has new angina.", ("no", "new")),
            (
                "he reports angina",
                "He denies angina.",
                ("reports", "denies"),
            ),
            ("this is stable", "This isn't stable.", ("is", "isn't")),
            (
                "known ischemic disease",
                "Non-ischemic disease.",
                ("known ischemic", "Non-ischemic"),
            ),
            (
                "mild hypokalemia {period}",
                "Mild hyperkalemia, period.",
                ("hypokalemia", "hyperkalemia,"),
            ),
            ("take 15 mg", "Take 50 mg.", ("15", "50")),
            (
                "platelets was up to 1070.",
                "Platelets was up to 107.0.",
                ("1070.", "107.0."),
            ),
            (
                "beats per minute, regular, weight",
                "Beats per minute, irregular. Weight",
                ("regular,", "irregular."),
            ),
            (
                "the blood pressure increased from",
                "The blood pressure decreased from",
                ("increased", "decreased"),
            ),
            // A date that couldn't go in, without the words beside it.
            (
                "an echo from showed no leek",
                "An echo from May 2024 showed no leak.",
                ("", "May 2024"),
            ),
            (
                "since March 2025 he is well",
                "Since May 2025, he is well.",
                ("March", "May"),
            ),
            (
                "attrial fibrillation.",
                "Age of Hibernation.",
                ("attrial fibrillation.", "Age of Hibernation."),
            ),
            (
                "he is well {period}",
                "He is well and walks two miles every day, period.",
                ("", "and walks two miles every day,"),
            ),
        ] {
            let expected = vec![(expected.0.to_string(), expected.1.to_string())];
            assert_eq!(found(typed, heard), expected, "{typed:?}");
        }
    }

    #[test]
    fn what_does_not_matter_is_not() {
        for (typed, heard) in [
            // The same, written another way.
            ("it is not 2.0 or .5 of 1,200", "It isn't 2 or 0.5 of 1200."),
            ("on norepinephrine", "On no epinephrine."),
            ("a noninvasive test", "A non-invasive test."),
            ("a noninvasive test", "A non invasive test."),
            ("no pain {comma} no fever", "No pain, no fever."),
            ("rest {newline} no fever", "Rest. New line. No fever."),
            // Another word, or a few words more.
            ("the aortic valve", "An aortic valve."),
            ("he is well", "He is well and walks every day."),
            ("it has increased", "It increases."),
            ("on March 3 he fell", "On March 3rd, he fell."),
            ("on March third he fell", "On March third, he fell."),
            // Only one of them has a number.
            ("take one tablet", "Take 1 tablet."),
        ] {
            assert_eq!(found(typed, heard), [], "{typed:?}");
        }
    }
}
