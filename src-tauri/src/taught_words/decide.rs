//! Aesplin: decides whether a place that sounds like a taught word is one.
//!
//! How alike it has to be depends on what the model wrote there:
//!
//! - A garbled word, a tag or nothing: that is what the models write for a
//!   word they don't know (`ENOUGH`).
//! - Words that exist, such as "aspirin" for "Aesplin": more
//!   (`ENOUGH_FOR_REAL`). A long word that is one letter off counts as one.
//! - A longer word that exists, such as "cardiomyopathy" for "CardioMEMS":
//!   more still, since a part of it does sound the same (`ENOUGH_FOR_PART`).
//! - If the second typist wrote something like the taught word there, less
//!   (`ENOUGH_FOR_TWO`). It is only asked where the sound alone isn't enough.

use super::sound_print::Found;
use super::swap::{bare, Kind, Piece, Word};
use crate::garbled_words::RealWords;

const ENOUGH: f32 = 0.65;
const ENOUGH_FOR_REAL: f32 = 0.8;
const ENOUGH_FOR_PART: f32 = 0.85;
/// A place that is less alike isn't looked at.
pub const ENOUGH_FOR_TWO: f32 = 0.55;

/// How much of the spelling the second typist has to get right: when it wrote
/// something garbled, words that exist ("Yeah La Ran" for "Oyelaran"), or
/// words that exist and that the model wrote too ("Abdul Rahman" for
/// "Abdelrahman").
const SPELLED_ALIKE: f64 = 0.5;
const SPELLED_ALIKE_BY_REAL: f64 = 0.6;
const SPELLED_ALIKE_BY_BOTH: f64 = 0.8;

/// Whether the taught word was said at `place`, where the model wrote `words`.
/// `ask` gives the words that the second typist wrote around it.
pub fn was_said(
    spelling: &str,
    pieces: &[Piece],
    words: &[Word],
    place: &Found,
    real: &RealWords,
    ask: impl FnOnce() -> Option<Vec<Word>>,
) -> bool {
    let written = over(words, place);
    let all_exist = |words: &[&Word]| {
        words.iter().all(|word| match word.kind {
            Kind::Garbled => real.is_misspelled(&word.text),
            kind => kind == Kind::Real,
        })
    };
    let enough = enough(pieces, &written, all_exist(&written), place);
    let asked = || {
        let other = ask()?;
        let other = over(&other, place);
        let enough = match all_exist(&other) {
            true if text(&written) == text(&other) => SPELLED_ALIKE_BY_BOTH,
            true => SPELLED_ALIKE_BY_REAL,
            false => SPELLED_ALIKE,
        };
        Some(spelled_alike(spelling, &other) >= enough)
    };
    place.alike >= enough
        || enough < ENOUGH_FOR_PART && place.alike >= ENOUGH_FOR_TWO && asked() == Some(true)
}

/// When the model wrote the taught word itself where it was heard, if it did.
pub fn written_right(words: &[Word], place: &Found, spelling: &str) -> Option<(f32, f32)> {
    let spelling = letters(spelling);
    (0..words.len())
        .filter(|&first| words[first].between(place.start, place.end) > 0.0)
        .find_map(|first| {
            let mut written = String::new();
            let last = words[first..].iter().find(|word| {
                written += &letters(&word.text);
                written.len() >= spelling.len()
            })?;
            (written == spelling).then_some((words[first].start, last.end))
        })
}

/// Letters and digits only, in lower case.
fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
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

/// How alike the place has to be, going by what the model wrote there and
/// whether those words `exist`.
fn enough(pieces: &[Piece], written: &[&Word], exist: bool, place: &Found) -> f32 {
    let half = (place.end - place.start) / 2.0;
    let share = |word: &&Word| word.between(place.start, place.end);
    let part = |word: &&Word| share(word) >= half && goes_on(&pieces[bare(pieces, word)], place);
    if !exist || written.iter().map(share).sum::<f32>() < half {
        ENOUGH
    } else if written.iter().any(part) {
        ENOUGH_FOR_PART
    } else {
        ENOUGH_FOR_REAL
    }
}

/// Whether a word that was said at the place started before it, or went on
/// after it.
fn goes_on(word: &[Piece], place: &Found) -> bool {
    let (Some(first), Some(last)) = (word.first(), word.last()) else {
        return false;
    };
    let there = |piece: &Piece| piece.end.min(place.end) - piece.start.max(place.start) > 0.05;
    let longer = first.start < place.start - 0.1 || last.end > place.end + 0.25;
    longer && word.iter().any(there)
}

/// How much like the taught word the words of the second typist are spelled: 1
/// is the same. It never learned the word either, but it guesses better than
/// MedASR: "Widjay Singha" for "Wijesinghe".
fn spelled_alike(spelling: &str, other: &[&Word]) -> f64 {
    let spelling = letters(spelling);
    let alike = |words: &[&Word]| strsim::normalized_levenshtein(&text(words), &spelling);
    // Any of its words in a row, since one beside the place can be with them.
    let runs = (1..=other.len()).flat_map(|count| other.windows(count));
    runs.map(alike).fold(0.0, f64::max)
}

fn text(words: &[&Word]) -> String {
    words.iter().map(|word| letters(&word.text)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::swap;
    use super::*;
    use crate::garbled_words::RealWords;

    /// The model's pieces of words, one every 0.2 seconds. An underscore
    /// starts a word.
    fn written(text: &str) -> (Vec<Piece>, Vec<Word>) {
        let pieces = text.split(' ').enumerate().map(|(i, text)| Piece {
            text: text.trim_start_matches('_').to_string(),
            starts_word: text.starts_with('_'),
            start: i as f32 * 0.2,
            end: i as f32 * 0.2 + 0.2,
        });
        let pieces: Vec<Piece> = pieces.collect();
        let real = RealWords::with([]);
        let words = swap::words(&pieces, |word| !real.is_garbled(word));
        (pieces, words)
    }

    fn found(start: f32, end: f32, alike: f32) -> Found {
        Found {
            word: 0,
            start,
            end,
            alike,
        }
    }

    /// The least alike that is enough, without the second typist.
    fn least(text: &str, start: f32, end: f32) -> f32 {
        let (pieces, words) = written(text);
        let real = RealWords::with([]);
        let said = |alike: &f32| {
            let place = found(start, end, *alike);
            was_said("", &pieces, &words, &place, &real, || None)
        };
        let levels = (0..=100).map(|level| level as f32 / 100.0);
        levels.rev().take_while(said).last().unwrap()
    }

    #[test]
    fn how_alike_depends_on_what_was_written() {
        // The times are where the taught word was heard.
        for (text, start, end, expected) in [
            // A garbled word, a tag, and nothing.
            ("_takes _asplen _daily", 0.2, 0.4, ENOUGH),
            ("_see _[Medical] _today", 0.2, 0.4, ENOUGH),
            ("_takes", 0.6, 1.0, ENOUGH),
            // Words that exist.
            ("_takes _aspirin _daily", 0.2, 0.4, ENOUGH_FOR_REAL),
            ("_i _saw _a _plan {period}", 0.2, 0.8, ENOUGH_FOR_REAL),
            ("_a _low - sod ium", 0.2, 1.0, ENOUGH_FOR_REAL),
            // Only a part of one.
            ("_echo car dio gram", 0.2, 0.8, ENOUGH_FOR_PART),
            ("_car dio my op athy", 0.0, 0.5, ENOUGH_FOR_PART),
            ("_car dio me op athy", 0.0, 0.5, ENOUGH_FOR_PART),
        ] {
            assert_eq!(least(text, start, end), expected, "{text}");
        }
    }

    /// What the two wrote for taught words and for others.
    #[test]
    fn the_second_typist_can_have_heard_it_too() {
        for (spelling, medasr, other, expected) in [
            ("Wijesinghe", "_[Medic", "_Widjay _Singha", true),
            ("Etobicoke", "_a _tobacco", "_Etobicoke", true),
            ("Mansouri", "_me _sorry", "_Dr. _Mansowri,", true),
            ("Oyelaran", "_[unin", "_yeah, _La _Ran", true),
            // Not like it, or nothing.
            ("Farapulse", "_verapamel", "_Verapamil", false),
            ("Zednik", "_zedni", "_the", false),
            ("Zednik", "_zedni", "_", false),
            ("Aesplin", "_jest", "_chest _pain", false),
            // Both wrote it, and it exists.
            ("Aesplin", "_aspirin", "_aspirin,", false),
            ("Ferreira", "_Pereira", "_Pereira", false),
            ("Abdelrahman", "_Abdul _Rahman", "_Abdul _Rahman", true),
        ] {
            let (pieces, words) = written(medasr);
            let end = medasr.split(' ').count().max(other.split(' ').count()) as f32 * 0.2;
            let real = RealWords::with([]);
            let said = |alike| {
                let asked = || Some(written(other).1);
                let place = found(0.0, end, alike);
                was_said(spelling, &pieces, &words, &place, &real, asked)
            };
            assert_eq!(said(ENOUGH_FOR_TWO), expected, "{other} for {spelling}");
            assert!(!said(ENOUGH_FOR_TWO - 0.01));
        }
        // A part of a longer word stays out all the same.
        let (pieces, words) = written("_car dio my op athy");
        let asked = || Some(written("_cardio _myops").1);
        let (place, real) = (found(0.0, 0.5, 0.8), RealWords::with([]));
        assert!(!was_said(
            "CardioMEMS",
            &pieces,
            &words,
            &place,
            &real,
            asked
        ));
    }

    #[test]
    fn a_word_that_was_written_right_is_found() {
        let (_, words) = written("_takes _Eli quis _daily");
        let exactly = written_right(&words, &found(0.3, 0.5, 0.6), "Eliquis");
        assert_eq!(exactly, Some((0.2, 0.6)));
        assert_eq!(
            written_right(&words, &found(0.6, 0.8, 0.6), "Eliquis"),
            None
        );
    }
}
