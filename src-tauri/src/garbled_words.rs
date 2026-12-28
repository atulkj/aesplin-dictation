//! Aesplin: puts the second typist's words where MedASR wrote one that
//! doesn't exist, such as "metopralal". `second_typist` decides when.
//!
//! - A word is garbled when it is neither in the list of real words
//!   (`real_words.txt`) nor one of the doctor's own. A word with a digit in
//!   it is left alone.
//! - Where the two texts differ around a garbled word, the second typist's
//!   words go in, if all of them are real.
//! - With hardly another word to go by, it often hears nonsense: "Age of
//!   Hibernation" for "Atrial fibrillation" on its own. More words than MedASR
//!   wrote only go in if the two agree on a few others (`TO_GO_BY`), or if the
//!   letters are about the same.
//! - Nothing goes in where that would touch a number, or a word that can turn
//!   the meaning round, such as "no", "new", "left" or "hypotension"
//!   (`TURNS_MEANING`).
//! - But for one mistake that MedASR makes again and again: it writes "no" for
//!   "now" and "new", as in "There is now evidence of", or "nonew" for "new".
//!   Where the second typist heard "now" or "new", it goes in.
//! - MedASR also runs words together, as in "isnew" and "newonset". Where the
//!   second typist wrote the same letters as separate words, those go in, even
//!   "no" and "new".
//! - Dates have rules of their own (`dates`).
//! - Nothing goes in where MedASR wrote nothing, and MedASR's words are never
//!   dropped without others in their place.
//! - Dictated punctuation, and MedASR's own capitals and brackets, stay.

use std::collections::HashSet;
use std::ops::Range;

use once_cell::sync::Lazy;
use regex::Regex;
use strsim::normalized_levenshtein;

use crate::dates;
use crate::second_opinion::says_no;
use crate::word_diff::{differences, heard_words, typed_words, Difference, Place, Word};

/// One word a line, in lower case and in order.
static LIST: Lazy<Vec<&str>> = Lazy::new(|| include_str!("real_words.txt").lines().collect());

/// Words that are never put in or taken out, besides those that say no.
static TURNS_MEANING: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\d|^(nor|neither|with|deny|negative|positive|new|now|left|right|bilateral|normal|abnormal|increased?|decreased?|hold|stop|stopped|start|started|daily|once|twice|bid|tid|qid|qd|qhs|qam|qpm|prn|hyper.*|hypo.*|brady.*|tachy.*|stable|unstable|controlled|uncontrolled|a?symptomatic|(de)?compensated)$",
    )
    .unwrap()
});

/// With fewer words to go by than these, more words than MedASR wrote are
/// mostly nonsense.
const TO_GO_BY: usize = 3;

/// Whether a word can turn the meaning round, as "no" and "5" can. It is in
/// lower case, without an apostrophe.
pub fn turns_meaning(word: &str) -> bool {
    TURNS_MEANING.is_match(word) || says_no(word)
}

/// The words that exist: the list, and the doctor's own.
pub struct RealWords {
    own: HashSet<String>,
}

impl RealWords {
    /// `own` is any text whose words all count as real.
    pub fn with<'a>(own: impl IntoIterator<Item = &'a str>) -> Self {
        let words = own.into_iter().flat_map(str::split_whitespace);
        Self {
            own: words.map(letters).collect(),
        }
    }

    fn has(&self, letters: &str) -> bool {
        LIST.binary_search(&letters).is_ok() || self.own.contains(letters)
    }

    /// "Stents" and "heart's" are real because "stent" and "heart" are.
    pub fn is_real(&self, word: &str) -> bool {
        let letters = letters(word);
        letters.is_empty()
            || word.contains(|c: char| c.is_ascii_digit())
            || self.has(&letters)
            || self.has(letters.trim_end_matches(['s', '\'']))
    }

    /// "Heart-related" and "mg/dL" are real because each part is. So are the
    /// words that went in together (see `fill_in`).
    pub fn is_garbled(&self, word: &str) -> bool {
        let mut parts = word.split(['-', '/', ' ']);
        !self.is_real(word) && parts.any(|part| !self.is_real(part))
    }
}

/// Lower case letters and apostrophes only.
fn letters(word: &str) -> String {
    let word = word.to_lowercase();
    word.chars()
        .filter(|c| c.is_ascii_lowercase() || *c == '\'')
        .collect()
}

/// Which words MedASR garbled.
pub fn garbled(typed: &[String], real: &RealWords) -> Vec<usize> {
    let words = typed_words(typed.iter().map(String::as_str));
    let garbled = |word: &Word| !word.command && real.is_garbled(word.text);
    (0..words.len()).filter(|&i| garbled(&words[i])).collect()
}

/// Where else to listen: what may have been a date, then each "no", which may
/// have been "now" or "new".
pub fn maybe_wrong(typed: &[String]) -> [Vec<usize>; 2] {
    let words = typed_words(typed.iter().map(String::as_str));
    let noes = (0..words.len()).filter(|&i| words[i].key == "no");
    [dates::maybe_dates(&words), noes.collect()]
}

/// Puts words from `heard`, the second typist's text for the same few
/// seconds, in the place of garbled ones in `typed` that it heard `in_full`,
/// a date where it heard one, and "now" or "new" in the place of "no". Returns each place, with what
/// MedASR wrote and what went in. In `typed`, the first word there then holds
/// all of what went in, and the others are empty.
pub fn fill_in(
    typed: &mut [String],
    heard: &str,
    real: &RealWords,
    in_full: impl Fn(usize) -> bool,
) -> Vec<Place> {
    let words = typed_words(typed.iter().map(String::as_str));
    let heard = dates::in_digits(heard);
    let heard = heard_words(&heard);
    let differ = differences(&words, &heard);
    let agreed = in_common(&words, &differ);
    let mut filled = Vec::new();
    for dates::Part { place, date } in dates::apart(&words, &heard, differ) {
        if date {
            // It listened to the year for its month, or the other way round.
            let near = place.0.start.saturating_sub(2)..(place.0.end + 2).min(words.len());
            if dates::goes_in(&words, &heard, &place) && near.into_iter().any(&in_full) {
                let new = &heard[place.1];
                let mut spot = Place::new(&words, &place.0, new);
                spot.heard = dates::dressed_as(&spot.typed, new);
                filled.push((place.0, spot));
            }
            continue;
        }
        let (place, other) = place;
        let whole = place.len();
        let (Some(place), Some(other)) = (
            without_commands(&words, place),
            without_commands(&heard, other),
        ) else {
            continue;
        };
        let (old, new) = (&words[place.clone()], &heard[other]);
        let garbled = |i: usize| real.is_garbled(words[i].text) && in_full(i);
        // Extra words may be the punctuation, misheard: "call on" for "colon".
        let more = new.len() > old.len();
        let misheard = more && old.len() < whole;
        let nonsense = more && agreed < TO_GO_BY && !alike(old, new);
        let better = place.clone().any(garbled)
            && !misheard
            && !nonsense
            && !new.iter().any(|word| real.is_garbled(word.text))
            && (only_spaces_differ(old, new)
                || !old.iter().chain(new).any(|word| turns_meaning(&word.key)));
        if !better && !(was_now(old, new) && in_full(place.start)) {
            continue;
        }
        let mut spot = Place::new(&words, &place, new);
        spot.heard = dressed_as(&spot.typed, new);
        filled.push((place, spot));
    }
    for (place, spot) in &filled {
        typed[place.clone()].fill(String::new());
        typed[place.start] = spot.heard.clone();
    }
    filled.into_iter().map(|(_, spot)| spot).collect()
}

/// How many words the two texts share, without dictated punctuation.
fn in_common(words: &[Word], differ: &[Difference]) -> usize {
    let differs = |i| differ.iter().any(|(place, _)| place.contains(&i));
    let shared = |&i: &usize| !words[i].command && !differs(i);
    (0..words.len()).filter(shared).count()
}

/// Whether they have about the same letters.
fn alike(old: &[Word], new: &[Word]) -> bool {
    normalized_levenshtein(&letters_in(old), &letters_in(new)) >= 0.8
}

/// Whether they are the same words, as "is new" and "isnew" are. Not with a
/// number, since this doesn't see its decimal point.
fn only_spaces_differ(old: &[Word], new: &[Word]) -> bool {
    let letters = letters_in(old);
    letters == letters_in(new) && !letters.contains(|c: char| c.is_ascii_digit())
}

fn letters_in(words: &[Word]) -> String {
    words.iter().map(|word| &*word.key).collect()
}

/// "Now" or "new", where MedASR wrote "no" or "nonew".
fn was_now(old: &[Word], new: &[Word]) -> bool {
    let is = |words: &[Word], either: [&str; 2]| {
        words.len() == 1 && either.contains(&words[0].key.as_str())
    };
    is(old, ["no", "nonew"]) && is(new, ["now", "new"])
}

/// `place` without the dictated punctuation at its ends. `None` when that
/// leaves nothing, or there is more of it between the words.
fn without_commands(words: &[Word], place: Range<usize>) -> Option<Range<usize>> {
    let start = place.clone().find(|&i| !words[i].command)?;
    let end = place.rev().find(|&i| !words[i].command)? + 1;
    let any = words[start..end].iter().any(|word| word.command);
    (!any).then_some(start..end)
}

/// `new` with the capitals and the outer punctuation of `old`, whose place it
/// takes. Punctuation the second typist added is left out, since nobody
/// dictated it.
fn dressed_as(old: &str, new: &[Word]) -> String {
    let outer = |c: char| !c.is_alphanumeric();
    let core = old.trim_matches(outer);
    let words: Vec<&str> = new
        .iter()
        .map(|word| word.text.trim_matches(outer))
        .collect();
    let mut text = words.join(" ");
    let capitals = core.chars().filter(|c| c.is_uppercase()).count();
    if capitals > 1 && !core.contains(char::is_lowercase) {
        text = text.to_uppercase();
    } else if core.starts_with(char::is_uppercase) {
        let mut chars = text.chars();
        let first = chars.next().into_iter().flat_map(char::to_uppercase);
        text = first.chain(chars.clone()).collect();
    }
    let (before, after) = old.split_once(core).unwrap_or_default();
    format!("{before}{text}{after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(typed: &str, heard: &str, own: &[&str]) -> (String, usize) {
        let mut words: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        let real = RealWords::with(own.iter().copied());
        let filled = fill_in(&mut words, heard, &real, |_| true);
        words.retain(|word| !word.is_empty());
        (words.join(" "), filled.len())
    }

    #[test]
    fn only_a_word_that_does_not_exist_is_replaced() {
        for (typed, heard, expected) in [
            (
                "takes metopralal, 25 mg {period}",
                "Takes metoprolol 25 mg, period.",
                "takes metoprolol, 25 mg {period}",
            ),
            // One word for two, and three for one.
            (
                "the myo cardiam {comma} mildtomoderate stenosis",
                "The myocardium, comma, mild to moderate stenosis.",
                "the myocardium {comma} mild to moderate stenosis",
            ),
            // "mL" exists, so it stays, though the other spells it out.
            (
                "less than 10 mL. EstTIimated contrast",
                "Less than 10 milliliters. Estimated contrast.",
                "less than 10 mL. Estimated contrast",
            ),
            // Headings and dictated punctuation stay.
            (
                "[IMPRESION] {colon} Anjina {new paragraph} rest",
                "Impression colon angina, new paragraph, rest",
                "[IMPRESSION] {colon} Angina {new paragraph} rest",
            ),
            (
                "rest {newline} Anjina {comma} and fatige {period}",
                "Rest. New line. Angina, coma, and fatigue.",
                "rest {newline} Angina {comma} and fatigue {period}",
            ),
        ] {
            assert_eq!(filled(typed, heard, &[]).0, expected);
        }
    }

    #[test]
    fn the_rest_is_left_alone() {
        for (typed, heard) in [
            // Both exist.
            ("chess pain today", "chest pain today"),
            // Neither does.
            ("takes metopralal daily", "takes metoprawlol daily"),
            // A number, or a word that turns the meaning round, is touched.
            ("metopralal 25 mg", "metoprolol 50 mg"),
            ("per50 mgper tablet", "Per 50 mg per tablet."),
            ("He has newonset diabetes", "He has new aunts at diabetes."),
            ("hypotensoin at rest", "hypertension at rest"),
            ("a known intoolerance", "a non-intolerance"),
            // Only one of them has a word there.
            ("chest today", "chest pain today"),
            ("chest paim today", "chest today"),
            // Dictated punctuation is in the way, or was misheard.
            ("anjina {comma} fatige", "angina with fatigue"),
            ("[MEDIKATIONS] {colon} rest", "Medications call on rest"),
            // More words, and nothing to go by.
            ("attrial fibrillation.", "Age of Hibernation."),
        ] {
            assert_eq!(filled(typed, heard, &[]), (typed.to_string(), 0));
        }
    }

    #[test]
    fn no_gives_way_to_now_and_new() {
        for (typed, heard, expected) in [
            (
                "There is no evidence of pneumonia {period} There are no signs",
                "There is now evidence of pneumonia, period. There are now signs.",
                "There is now evidence of pneumonia {period} There are now signs",
            ),
            (
                "{comma} No chest pain",
                "New chest pain.",
                "{comma} New chest pain",
            ),
            (
                "There is nonew atrial flutter",
                "There is new atrial flutter.",
                "There is new atrial flutter",
            ),
            // Both words were said.
            (
                "There are nonew signs of infection",
                "There are now no signs of infection.",
                "There are nonew signs of infection",
            ),
            // Not the other way round, nor any other word that says no.
            (
                "there is now pain",
                "There is no pain.",
                "there is now pain",
            ),
            ("is not tender", "Is now tender.", "is not tender"),
            // Another word is in the way.
            ("no murmur", "Now the murmur.", "no murmur"),
            // Before a taught word.
            (
                "on no \u{a000} today",
                "On no Leqvio today.",
                "on no \u{a000} today",
            ),
        ] {
            assert_eq!(filled(typed, heard, &[]).0, expected);
        }
    }

    #[test]
    fn words_run_together_are_taken_apart() {
        for (typed, heard, expected) in [
            (
                "There isnew weakness of the left arm.",
                "There is new weakness of the left arm.",
                "There is new weakness of the left arm.",
            ),
            (
                "He has newonset diabetes.",
                "He has new onset diabetes.",
                "He has new onset diabetes.",
            ),
            (
                "There are nonew lesions.",
                "There are no new lesions.",
                "There are no new lesions.",
            ),
        ] {
            assert_eq!(filled(typed, heard, &[]).0, expected);
        }
    }

    #[test]
    fn what_went_in_is_not_garbled() {
        let mut words = ["the", "mildtomoderate", "stenosis"].map(String::from);
        let heard = "The mild to moderate stenosis.";
        let real = RealWords::with([]);
        assert_eq!(fill_in(&mut words, heard, &real, |_| true).len(), 1);
        assert_eq!(words, ["the", "mild to moderate", "stenosis"]);
        assert_eq!(fill_in(&mut words, heard, &real, |_| true), []);
    }

    #[test]
    fn the_doctors_own_words_are_never_garbled() {
        let (typed, heard) = ("start Zorvexil today", "start several today");
        assert_eq!(filled(typed, heard, &[]).0, "start Several today");
        assert_eq!(filled(typed, heard, &["Zorvexil plus"]).0, typed);
    }

    #[test]
    fn garbled_words_are_found() {
        let typed = "{newline} heart-related STEMIs {comma} the patient's 5mg mg/dL anjina";
        let typed: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        assert_eq!(garbled(&typed, &RealWords::with([])), [8]);
    }

    #[test]
    fn the_list_is_in_order() {
        assert!(LIST.is_sorted());
    }
}
