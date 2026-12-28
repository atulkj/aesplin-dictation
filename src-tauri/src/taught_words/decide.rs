//! Aesplin: decides whether a place that sounds like a taught word is one.
//!
//! - It is where it sounds enough like it (`ENOUGH`).
//! - Where the model wrote ordinary words, and those sound right, it has to
//!   sound more like it (`MORE`): "and so on" is seldom "Sellen".
//! - So it does where both typists wrote much the same and that isn't spelled
//!   like the taught word (`BOTH`): "engineer" is seldom "Jeanne".
//! - If the second typist wrote something like the taught word there, less
//!   will do (`ENOUGH_FOR_TWO`). It is only asked where the sound alone
//!   doesn't tell.
//! - A number that the model wrote there stays, unless the second typist wrote
//!   something like the taught word: "in 10 days" isn't "in Tendyne".

use super::sound_print::Found;
use super::swap::{letters, Kind, Word};

const ENOUGH: f32 = 0.43;
/// How much more that is where such ordinary words take up all of the place.
const MORE: f32 = 0.15;
/// How much a word counts of which the ear can't tell whether it sounds right.
const UNSURE: f32 = 0.5;
/// What is enough where both typists wrote the same other word.
const BOTH: f32 = 0.5;
/// A place that is less alike isn't looked at.
pub const ENOUGH_FOR_TWO: f32 = 0.32;

/// How much of the letters two spellings have to share to be alike.
const SPELLED_ALIKE: f64 = 0.6;

/// Whether the taught word was said at `place`. `typed` is what the model
/// wrote, and `ordinary` is how much of the place ordinary words take up in
/// it. `ask` gives the words that the second typist wrote around it.
pub fn was_said(
    spelling: &str,
    place: &Found,
    typed: &[Word],
    ordinary: f32,
    ask: impl FnOnce() -> Option<Vec<Word>>,
) -> bool {
    let alone = ENOUGH + MORE * ordinary;
    let typed = over(typed, place);
    let number = typed.iter().any(|word| is_number(word));
    let sure = place.alike >= alone.max(BOTH) && !number;
    if place.alike < ENOUGH_FOR_TWO || sure {
        return sure;
    }
    let other = ask();
    let answered = other.is_some();
    let other = other.unwrap_or_default();
    let (typed, other) = (all_letters(&typed), over(&other, place));
    let spelling = letters(spelling);
    // It never learned the word either, but it guesses better than MedASR:
    // "Widjay Singha" for "Wijesinghe". Words that exist are most often just
    // what was said, so they have to be the word itself: "the squire" isn't
    // "Esquire".
    let heard_it = |run: &[&Word]| {
        let exist = run.iter().all(|word| word.kind == Kind::Real);
        let run = all_letters(run);
        match exist {
            true => run == spelling || run.strip_suffix('s') == Some(&spelling),
            false => spelled_alike(&spelling, &run),
        }
    };
    let like_it = |run: &[&Word]| spelled_alike(&spelling, &all_letters(run));
    let same = || !typed.is_empty() && spelled_alike(&typed, &all_letters(&other));
    let enough = if runs(&other).any(heard_it) {
        ENOUGH_FOR_TWO
    } else if number && answered {
        return false;
    } else if !runs(&other).any(like_it) && same() {
        alone.max(BOTH)
    } else {
        alone
    };
    place.alike >= enough
}

/// How much of the place is taken up by ordinary words that the model wrote
/// and that `sounds_right`, if the ear can tell: 1 is all of it.
pub fn ordinary(
    words: &[Word],
    place: &Found,
    sounds_right: impl Fn(&Word, &Found) -> Option<bool>,
) -> f32 {
    let counts = |word: &Word| match sounds_right(word, place) {
        Some(right) => f32::from(right),
        // It doesn't know how a number sounds, and that must not go missing.
        None if is_number(word) => 1.0,
        // For a name that it doesn't know, a model often writes one that it
        // does: "Abdul Rahman" for "Abdelrahman".
        None if is_a_name(&word.text) => 0.0,
        None => UNSURE,
    };
    let there = |word: &Word| match word.between(place.start, place.end) {
        there if word.kind != Kind::Real || there <= 0.0 => 0.0,
        there => there * counts(word),
    };
    words.iter().map(there).sum::<f32>() / (place.end - place.start)
}

/// "10" and "10dine", but not "Q8".
pub fn is_number(word: &Word) -> bool {
    word.text.starts_with(|c: char| c.is_ascii_digit())
}

fn is_a_name(word: &str) -> bool {
    let first = word.chars().find(|c| c.is_alphabetic());
    first.is_some_and(char::is_uppercase)
}

/// When the model wrote the taught word itself where it was heard, if it did.
pub fn written_right(words: &[Word], place: &Found, spelling: &str) -> Option<(f32, f32)> {
    let spelling = letters(spelling);
    (0..words.len()).find_map(|first| {
        let mut written = String::new();
        let last = words[first..].iter().find(|word| {
            written += &letters(&word.text);
            written.len() >= spelling.len()
        })?;
        let (start, end) = (words[first].start, last.end);
        let both = end.min(place.end) - start.max(place.start);
        let there = both >= (end - start).min(place.end - place.start) / 2.0;
        (there && written == spelling).then_some((start, end))
    })
}

/// The words at the place, but no dictated punctuation. Of a word beside it,
/// a bit can lie over the place too.
fn over<'a>(words: &'a [Word], place: &Found) -> Vec<&'a Word> {
    let length = place.end - place.start;
    let over = |word: &&Word| {
        let share = word.between(place.start, place.end);
        word.kind != Kind::Command && share >= length.min(word.end - word.start) / 3.0
    };
    words.iter().filter(over).collect()
}

/// Any of the words in a row, since one beside the place can be with them.
fn runs<'a, 'b>(words: &'a [&'b Word]) -> impl Iterator<Item = &'a [&'b Word]> {
    (1..=words.len()).flat_map(|count| words.windows(count))
}

fn all_letters(words: &[&Word]) -> String {
    words.iter().map(|word| letters(&word.text)).collect()
}

fn spelled_alike(one: &str, other: &str) -> bool {
    strsim::normalized_damerau_levenshtein(one, other) >= SPELLED_ALIKE
}

#[cfg(test)]
mod tests {
    use super::super::swap::{self, Piece};
    use super::*;
    use crate::garbled_words::RealWords;

    /// A model's pieces of words, one every 0.2 seconds. An underscore starts
    /// a word.
    fn written(text: &str) -> Vec<Word> {
        let pieces = text.split(' ').enumerate().map(|(i, text)| Piece {
            text: text.trim_start_matches('_').to_string(),
            starts_word: text.starts_with('_'),
            start: i as f32 * 0.2,
            end: i as f32 * 0.2 + 0.2,
        });
        let real = RealWords::with([]);
        swap::words(&pieces.collect::<Vec<_>>(), |word| !real.is_garbled(word))
    }

    fn found(start: f32, end: f32, alike: f32) -> Found {
        Found {
            word: 0,
            start,
            end,
            sound: alike,
            alike,
        }
    }

    /// What the second typist wrote for taught words and for others.
    #[test]
    fn the_second_typist_can_have_heard_it_too() {
        for (spelling, other, expected) in [
            ("Wijesinghe", "_Widjay _Singha", true),
            ("Etobicoke", "_Etobicoke", true),
            ("Mansouri", "_Dr. _Mansowri,", true),
            // Not like it, or nothing.
            ("Farapulse", "_Verapamil", false),
            ("Zednik", "_the", false),
            ("Zednik", "_", false),
            ("CardioMEMS", "_cardiomeopathy", false),
            // Words that exist have to be the word itself.
            ("Aesplin", "_aspirin,", false),
            ("Falander", "_slander _me.", false),
            ("Esquire", "_the _squire", false),
            ("Afore", "_books _for _Yulka", false),
            ("Pierre", "_over _Pierre's", true),
        ] {
            let end = other.split(' ').count() as f32 * 0.2;
            let said = |alike| {
                let place = found(0.0, end, alike);
                was_said(spelling, &place, &[], 0.0, || Some(written(other)))
            };
            assert_eq!(said(ENOUGH_FOR_TWO), expected, "{other} for {spelling}");
            assert!(!said(ENOUGH_FOR_TWO - 0.01));
            assert!(said(ENOUGH));
        }
        // It is off, or too late.
        let place = |alike| found(0.0, 0.4, alike);
        assert!(!was_said("Zednik", &place(0.4), &[], 0.0, || None));
        assert!(was_said("Zednik", &place(ENOUGH), &[], 0.0, || None));
    }

    /// What both typists wrote for words of real people that sounded like a
    /// taught one, and for taught ones.
    #[test]
    fn what_both_typists_wrote_was_said() {
        for (spelling, typed, other, expected) in [
            ("Jeanne", "_engineor", "_Engineer,\"", false),
            ("Pierre", "_speers", "_spears", false),
            ("Bracelets", "_our _pressure", "_our _treasure", false),
            // They heard different things, or something like the word.
            ("Orillia", "_earlier", "_Aurelia", true),
            ("Rezaei", "_tigible", "_Rizai", true),
            ("Mansouri", "_Mensary", "_Mansuri", true),
            ("Zednik", "_", "_", true),
        ] {
            let end = other.split(' ').count() as f32 * 0.2;
            let said = |alike| {
                let place = found(0.0, end, alike);
                was_said(spelling, &place, &written(typed), 0.0, || {
                    Some(written(other))
                })
            };
            assert_eq!(said(ENOUGH), expected, "{typed}, {other} for {spelling}");
            assert!(said(BOTH));
        }
    }

    #[test]
    fn ordinary_words_can_be_what_was_said() {
        let words = written("_and _so _on _zenvoqa _now");
        // Half of it is "so". "On" doesn't sound right, "zenvoqa" is garbled.
        let place = found(0.2, 0.6, ENOUGH);
        let half = ordinary(&words, &place, |word, _| Some(word.text != "on"));
        assert!((half - 0.5).abs() < 0.01);
        let garbled = found(0.6, 0.8, ENOUGH);
        assert_eq!(ordinary(&words, &garbled, |_, _| Some(true)), 0.0);
        // The ear can't tell, and what a model writes for "Abdelrahman".
        assert!((ordinary(&words, &place, |_, _| None) - UNSURE).abs() < 0.01);
        let names = written("_saw _Abdul _Rahman");
        assert_eq!(ordinary(&names, &place, |_, _| None), 0.0);
        assert!(!was_said("Sellen", &place, &words, half, || None));
        let place = found(0.2, 0.6, ENOUGH + MORE);
        assert!(was_said("Sellen", &place, &words, half, || None));
    }

    #[test]
    fn a_word_that_was_written_right_is_found() {
        let words = written("_takes _Eli quis _daily");
        let exactly = written_right(&words, &found(0.3, 0.5, 0.6), "Eliquis");
        assert_eq!(exactly, Some((0.2, 0.6)));
        // Not if it was found in what was said beside that.
        for (start, end) in [(0.6, 0.8), (0.55, 1.0)] {
            let beside = written_right(&words, &found(start, end, 0.6), "Eliquis");
            assert_eq!(beside, None);
        }
    }
}
