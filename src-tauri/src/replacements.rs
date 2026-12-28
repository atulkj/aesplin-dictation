//! Aesplin: the doctor's own replacement pairs, from the Auto Text tab.
//!
//! "When it writes" `a pixa ban`, "change it to" `apixaban`. Pairs run after
//! all of Aesplin's formatting, in both Medical and Everyday Dictation, so
//! they see the text as it would be pasted.
//!
//! Rules:
//! - Pairs run top to bottom. A pair that is switched off, or has nothing on
//!   either side, does nothing, so a pair can never delete a dictated word.
//! - Only whole words match. "U" never changes "US", "5U" or "U.S.", because
//!   a letter or digit, or a dot joining letters, may not touch the match.
//! - Capitals don't matter unless the pair says "exact capitals": then "QD"
//!   matches "QD" but not "qd".
//! - Spaces between words in a pair match any number of spaces, never a line
//!   break.
//! - The replacement is typed as written, except that it gets a capital at
//!   the start of a sentence when the matched word had one there and the
//!   replacement starts with a lower-case word ("Afib was" gives "Atrial
//!   fibrillation was", but "cc" to "mL" stays "mL").
//! - Nothing else changes words by their spelling (`taught_words` goes by
//!   sound). Handy's own list (`custom_words`, "Words" in older versions) also
//!   changed words that merely looked alike: with
//!   "dapagliflozin" on it, "empagliflozin 10 mg" was typed as "dapagliflozin
//!   10 mg". `take_over_words` empties it every time settings are read, so no
//!   dictation is matched against it and no model is given it, even if the
//!   settings file is edited by hand. Its words wait here, switched off, until
//!   the doctor says what each one is written as.

use serde::{Deserialize, Serialize};
use specta::Type;

/// One "when it writes" -> "change it to" pair.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Type)]
pub struct Replacement {
    pub from: String,
    pub to: String,
    /// Match capitals exactly ("QD" but not "qd").
    #[serde(default)]
    pub exact_case: bool,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

/// The settings are logged at start; the doctor's words are not.
impl std::fmt::Debug for Replacement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Replacement([REDACTED])")
    }
}

fn enabled_by_default() -> bool {
    true
}

/// Applies every switched-on pair, top to bottom. See the module docs.
pub fn apply(text: &str, pairs: &[Replacement]) -> String {
    let mut text = text.to_string();
    for pair in pairs.iter().filter(|p| p.enabled) {
        let words: Vec<Vec<char>> = pair
            .from
            .split_whitespace()
            .map(|w| w.chars().collect())
            .collect();
        let to = pair.to.trim();
        if !words.is_empty() && !to.is_empty() {
            text = replace_pair(&text, &words, to, pair.exact_case);
        }
    }
    text
}

/// Whether `text` starts with what a switched-on pair writes.
pub fn starts_with_one(text: &str, pairs: &[Replacement]) -> bool {
    pairs.iter().filter(|p| p.enabled).any(|pair| {
        let to = pair.to.trim();
        let rest = text.strip_prefix(to).filter(|_| !to.is_empty());
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    })
}

/// Moves Handy's Words into `pairs`, each switched off with nothing in "when
/// it writes", skipping a word that already waits there. Returns whether there
/// were any, so that settings are saved once.
pub fn take_over_words(words: &mut Vec<String>, pairs: &mut Vec<Replacement>) -> bool {
    let moved = !words.is_empty();
    for word in words.drain(..) {
        let to = word.trim();
        let waiting = |p: &Replacement| p.from.trim().is_empty() && p.to.trim() == to;
        if !to.is_empty() && !pairs.iter().any(waiting) {
            pairs.push(Replacement {
                from: String::new(),
                to: to.to_string(),
                exact_case: false,
                enabled: false,
            });
        }
    }
    moved
}

fn replace_pair(text: &str, words: &[Vec<char>], to: &str, exact_case: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let first = words[0][0];
    let last = *words[words.len() - 1].last().unwrap_or(&first);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let found = match_at(&chars, i, words, exact_case).filter(|&end| {
            (!first.is_alphanumeric() || !touches_word(&chars, i, Side::Before))
                && (!last.is_alphanumeric() || !touches_word(&chars, end, Side::After))
        });
        match found {
            Some(end) => {
                if chars[i].is_uppercase() && sentence_starts_at(&chars, i) {
                    out.push_str(&capitalised(to));
                } else {
                    out.push_str(to);
                }
                i = end;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// Where the pair's words match starting at `start`, the index just past the
/// match.
fn match_at(chars: &[char], start: usize, words: &[Vec<char>], exact_case: bool) -> Option<usize> {
    let mut i = start;
    for (n, word) in words.iter().enumerate() {
        if n > 0 {
            let spaces = chars[i..].iter().take_while(|c| is_space(**c)).count();
            if spaces == 0 {
                return None;
            }
            i += spaces;
        }
        for &want in word {
            let have = *chars.get(i)?;
            let same = have == want || (!exact_case && have.to_lowercase().eq(want.to_lowercase()));
            if !same {
                return None;
            }
            i += 1;
        }
    }
    Some(i)
}

enum Side {
    Before,
    After,
}

/// Whether a letter or digit, or a dot joining letters ("U.S.", "b.i.d."),
/// sits right before `at` (or right from `at` on, for `After`).
fn touches_word(chars: &[char], at: usize, side: Side) -> bool {
    let (next, after_next) = match side {
        Side::Before => (
            at.checked_sub(1).map(|i| chars[i]),
            at.checked_sub(2).map(|i| chars[i]),
        ),
        Side::After => (chars.get(at).copied(), chars.get(at + 1).copied()),
    };
    match next {
        Some(c) if c.is_alphanumeric() => true,
        Some('.') => after_next.is_some_and(|c| c.is_alphanumeric()),
        _ => false,
    }
}

/// At the start of the text, or after a line break, ".", "?", "!" or ":".
pub(crate) fn sentence_starts_at(chars: &[char], at: usize) -> bool {
    match chars[..at].iter().rev().find(|c| !is_space(**c)) {
        None => true,
        Some(c) => matches!(c, '\n' | '.' | '?' | '!' | ':'),
    }
}

/// `to` with a capital first letter, unless its first word already has a
/// capital somewhere ("mL", "TGH").
pub(crate) fn capitalised(to: &str) -> String {
    let first_word = to.split_whitespace().next().unwrap_or("");
    if first_word.chars().any(char::is_uppercase) {
        return to.to_string();
    }
    let mut chars = to.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(from: &str, to: &str, exact_case: bool) -> Replacement {
        Replacement {
            from: from.into(),
            to: to.into(),
            exact_case,
            enabled: true,
        }
    }

    fn run(text: &str, pairs: &[Replacement]) -> String {
        apply(text, pairs)
    }

    #[test]
    fn replaces_words_and_phrases() {
        let pairs = [
            pair("a pixa ban", "apixaban", false),
            pair("QD", "daily", true),
            pair("TGH", "Toronto General Hospital", true),
        ];
        assert_eq!(
            run("Start a pixa ban 5 mg QD, follow up at TGH.", &pairs),
            "Start apixaban 5 mg daily, follow up at Toronto General Hospital."
        );
    }

    #[test]
    fn only_whole_words_match() {
        let units = [pair("U", "units", true)];
        assert_eq!(run("insulin 10 U daily", &units), "insulin 10 units daily");
        assert_eq!(run("insulin 10 U.", &units), "insulin 10 units.");
        // Left alone: part of a word, beside a digit, or dots joining letters.
        assert_eq!(run("seen in the US", &units), "seen in the US");
        assert_eq!(run("10U daily", &units), "10U daily");
        assert_eq!(
            run("moved from the U.S. last year", &units),
            "moved from the U.S. last year"
        );
        let hr = [pair("HR", "heart rate", true)];
        assert_eq!(run("on HRT, HR 72", &hr), "on HRT, heart rate 72");
    }

    #[test]
    fn capitals_match_unless_exact() {
        let afib = [pair("afib", "atrial fibrillation", false)];
        assert_eq!(
            run("known AFIB, now afib", &afib),
            "known atrial fibrillation, now atrial fibrillation"
        );
        let qd = [pair("QD", "daily", true)];
        assert_eq!(run("take QD, not qd", &qd), "take daily, not qd");
    }

    #[test]
    fn sentence_start_keeps_its_capital() {
        let afib = [pair("afib", "atrial fibrillation", false)];
        assert_eq!(
            run("Afib noted. Afib again", &afib),
            "Atrial fibrillation noted. Atrial fibrillation again"
        );
        assert_eq!(run("PLAN:\nAfib", &afib), "PLAN:\nAtrial fibrillation");
        // Mid-sentence, the replacement is typed as written.
        assert_eq!(run("known AFib", &afib), "known atrial fibrillation");
        // A replacement with its own capitals is never changed.
        let cc = [pair("cc", "mL", false)];
        assert_eq!(run("Cc of saline", &cc), "mL of saline");
    }

    #[test]
    fn spaces_match_but_line_breaks_do_not() {
        let pairs = [pair("a  pixa ban", "apixaban", false)];
        assert_eq!(run("a pixa   ban", &pairs), "apixaban");
        assert_eq!(run("a pixa\nban", &pairs), "a pixa\nban");
    }

    #[test]
    fn switched_off_and_empty_pairs_do_nothing() {
        let mut off = pair("afib", "atrial fibrillation", false);
        off.enabled = false;
        let empty = pair("  ", "x", false);
        assert_eq!(run("afib", &[off, empty]), "afib");
        assert_eq!(run("afib", &[]), "afib");
    }

    #[test]
    fn half_filled_pairs_do_nothing_even_switched_on() {
        // A word moved from Words, switched on by hand before it is filled in.
        let text = "No hypotension. Start Entresto\n24/26 mg, then stop";
        assert_eq!(run(text, &[pair("", "hypertension", false)]), text);
        assert_eq!(run(text, &[pair(" \t\n", "hypertension", true)]), text);
        assert_eq!(run(text, &[pair("", "", false)]), text);
        // Nothing to change it to: the dictated word stays.
        assert_eq!(run(text, &[pair("no", "", false)]), text);
        assert_eq!(run(text, &[pair("no", "  ", false)]), text);
    }

    #[test]
    fn a_pair_that_repeats_itself_only_fixes_capitals() {
        let same = [pair("Entresto", "Entresto", false)];
        assert_eq!(
            run("start entresto, not sacubitril", &same),
            "start Entresto, not sacubitril"
        );
        // The replacement holds the words it replaces: changed once, no more.
        let longer = [pair("afib", "afib with RVR", false)];
        assert_eq!(run("known afib", &longer), "known afib with RVR");
    }

    #[test]
    fn words_move_over_once_and_none_is_lost() {
        let filled = pair("a pixa ban", "apixaban", false);
        let mut pairs = vec![filled.clone()];
        let words = || [" Entresto ", "apixaban", "Entresto", "entresto", " "].map(String::from);

        let mut list = words().to_vec();
        assert!(take_over_words(&mut list, &mut pairs));
        assert!(list.is_empty());
        let waiting: Vec<_> = pairs[1..].iter().map(|p| p.to.as_str()).collect();
        assert_eq!(waiting, ["Entresto", "apixaban", "entresto"]);
        assert!(pairs[1..].iter().all(|p| p.from.is_empty() && !p.enabled));
        assert_eq!(pairs[0], filled);

        // Nothing left to move, and the same words again add nothing.
        let after = pairs.clone();
        assert!(!take_over_words(&mut list, &mut pairs));
        assert!(take_over_words(&mut words().to_vec(), &mut pairs));
        assert_eq!(pairs, after);
    }

    #[test]
    fn pairs_run_top_to_bottom() {
        let pairs = [
            pair("SOB", "short of breath", true),
            pair("short of breath", "dyspnea", false),
        ];
        assert_eq!(run("SOB on exertion", &pairs), "Dyspnea on exertion");
    }

    #[test]
    fn settings_saved_before_a_field_existed_still_load() {
        let pair: Replacement = serde_json::from_str(r#"{"from":"afib","to":"AF"}"#).unwrap();
        assert!(pair.enabled);
        assert!(!pair.exact_case);
    }
}
