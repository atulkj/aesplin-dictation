//! Aesplin: decides whether a place that sounds like a taught word is one.
//!
//! - It is where it sounds enough like it (`ENOUGH`).
//! - Where the model wrote ordinary words, and those sound right, it has to
//!   sound more like it (`MORE`): "and so on" is seldom "Sellen".
//! - If the second typist wrote something like the taught word there, less
//!   will do (`ENOUGH_FOR_TWO`). It is only asked where the sound alone isn't
//!   enough.

use super::sound_print::Found;
use super::swap::{letters, Kind, Word};

const ENOUGH: f32 = 0.43;
/// How much more that is where such ordinary words take up all of the place.
const MORE: f32 = 0.15;
/// A place that is less alike isn't looked at.
pub const ENOUGH_FOR_TWO: f32 = 0.28;
/// Nor is one below this if the text would have to wait for the second
/// typist's answer, which is seldom yes.
pub const WORTH_THE_WAIT: f32 = 0.32;

/// How much of the spelling the second typist has to get right, when it wrote
/// something garbled ("cardiomeopathy" isn't "CardioMEMS") or words that
/// exist. Those are most often just what was said: "slander me" isn't
/// "Falander", and "Ferrero" isn't "Ferreira".
const SPELLED_ALIKE: f32 = 0.6;
const SPELLED_ALIKE_BY_REAL: f32 = 0.8;

/// Whether the taught word was said at `place`. `ordinary` is how much of it
/// ordinary words take up, and `ask` gives the words that the second typist
/// wrote around it.
pub fn was_said(
    spelling: &str,
    place: &Found,
    ordinary: f32,
    ask: impl FnOnce() -> Option<Vec<Word>>,
) -> bool {
    let asked = || {
        let words = ask()?;
        let words = over(&words, place);
        let exist = words.iter().all(|word| word.kind == Kind::Real);
        let enough = match exist {
            true => SPELLED_ALIKE_BY_REAL,
            false => SPELLED_ALIKE,
        };
        Some(spelled_alike(spelling, &words) >= enough)
    };
    let enough = ENOUGH + MORE * ordinary;
    place.alike >= enough || place.alike >= ENOUGH_FOR_TWO && asked() == Some(true)
}

/// How much of the place is taken up by ordinary words that the model wrote
/// and that `sounds_right`: 1 is all of it.
pub fn ordinary(
    words: &[Word],
    place: &Found,
    sounds_right: impl Fn(&Word, &Found) -> bool,
) -> f32 {
    let there = |word: &Word| word.between(place.start, place.end);
    let words = words
        .iter()
        .filter(|word| word.kind == Kind::Real && there(word) > 0.0 && sounds_right(word, place));
    words.map(there).sum::<f32>() / (place.end - place.start)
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

/// How much like the taught word the words of the second typist are spelled: 1
/// is the same. It never learned the word either, but it guesses better than
/// MedASR: "Widjay Singha" for "Wijesinghe".
fn spelled_alike(spelling: &str, other: &[&Word]) -> f32 {
    let spelling = letters(spelling);
    let alike = |words: &[&Word]| {
        let written: String = words.iter().map(|word| letters(&word.text)).collect();
        strsim::normalized_damerau_levenshtein(&spelling, &written)
    };
    // Any of its words in a row, since one beside the place can be with them.
    let runs = (1..=other.len()).flat_map(|count| other.windows(count));
    runs.map(alike).fold(0.0, f64::max) as f32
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
            // Words that exist have to be more like it.
            ("Aesplin", "_aspirin,", false),
            ("Falander", "_slander _me.", false),
            ("Ferreira", "_Ferrero", false),
            ("Abdelrahman", "_Abdul _Rahman", true),
        ] {
            let end = other.split(' ').count() as f32 * 0.2;
            let said = |alike| {
                let place = found(0.0, end, alike);
                was_said(spelling, &place, 0.0, || Some(written(other)))
            };
            assert_eq!(said(ENOUGH_FOR_TWO), expected, "{other} for {spelling}");
            assert!(!said(ENOUGH_FOR_TWO - 0.01));
            assert!(said(ENOUGH));
        }
        // It is off, or too late.
        assert!(!was_said("Zednik", &found(0.0, 0.4, 0.4), 0.0, || None));
        assert!(was_said("Zednik", &found(0.0, 0.4, ENOUGH), 0.0, || None));
    }

    #[test]
    fn ordinary_words_can_be_what_was_said() {
        let words = written("_and _so _on _zenvoqa _now");
        // Half of it is "so". "On" doesn't sound right, "zenvoqa" is garbled.
        let place = found(0.2, 0.6, ENOUGH);
        let half = ordinary(&words, &place, |word, _| word.text != "on");
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(ordinary(&words, &found(0.6, 0.8, ENOUGH), |_, _| true), 0.0);
        assert!(!was_said("Sellen", &place, half, || None));
        let place = found(0.2, 0.6, ENOUGH + MORE);
        assert!(was_said("Sellen", &place, half, || None));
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
