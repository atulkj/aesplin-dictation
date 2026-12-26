//! Aesplin: what was said right before a taught word, where MedASR goes wrong
//! most often and the second typist seldom does.
//!
//! - MedASR runs the word before into a name that it can't write: for "adding
//!   Zepbound" it writes "addingunigible". If the second typist heard "adding"
//!   there, that much of it stays.
//! - MedASR loses titles: for "to Dr. Adebayo" it writes "toD[unintelligible]",
//!   for "Mrs. Mwangi" "is his [Medic", or nothing at all. If the second typist
//!   heard one, the name goes in with it, from where MedASR began to write it.
//! - A short name is best taught with its title: "Dr. Borg". The title that was
//!   written before it stays, since it can be another one ("Mrs. Borg"), and
//!   `after` leaves out its own there. If none was written, the word before is
//!   easily taken for it ("daughter" for "Doctor"), so that one stays too.

use std::ops::Range;

use super::swap::{joined, letters, Kind, Piece, Word};
use crate::garbled_words::turns_meaning;

/// As both models write them.
pub const TITLES: [&str; 4] = ["Dr.", "Mr.", "Mrs.", "Ms."];

/// Words that MedASR writes for "Mrs." and "Dr.".
const FOR_TITLES: [&str; 5] = ["mr", "is", "his", "this", "do"];

/// Nobody says a word in less time, in seconds.
const ROOM: f32 = 0.2;
/// The second typist hears a name start this long after its title, at most.
const CLOSE: f32 = 0.4;
/// MedASR writes a title up to this long before the second typist hears it.
const EARLY: f32 = 0.2;
/// The two hear the same word start this far apart, at most.
const APART: f32 = 0.2;

/// What was said before a taught word, and what MedASR wrote from there on.
pub struct Before {
    /// The title that MedASR lost, with a space after it, or nothing.
    pub title: String,
    /// When MedASR began to write that, or else when it was said. Without one,
    /// when the word starts.
    pub start: f32,
    /// The first of its pieces that it can have written for them.
    pub from: usize,
}

/// Some doctors write "Dr" without a full stop.
fn is_title(word: &str) -> bool {
    let title = |title: &&str| word == *title || word == title.trim_end_matches('.');
    TITLES.iter().any(title) || word.eq_ignore_ascii_case("doctor")
}

/// The title that a word was taught with, and the name: "Dr. Borg".
fn with_title(spelling: &str) -> Option<(&str, &str)> {
    let title = spelling.split_once(' ');
    title.filter(|(title, _)| is_title(title))
}

/// How a word is typed after the word `last`: without its title if that is
/// one, also in "(Dr." and "Smith/Dr.".
pub fn after<'a>(last: &str, spelling: &'a str) -> &'a str {
    let last = last.rsplit(['(', '/', '-']).next().unwrap_or(last);
    let name = with_title(spelling).filter(|_| is_title(last));
    name.map_or(spelling, |(_, name)| name)
}

/// The title that was written where a word was said that was taught with one.
fn own_title<'a>(typed: &'a [Word], place: &Range<f32>) -> Option<&'a Word> {
    let there = |word: &&Word| word.between(place.start, place.end) > 0.0;
    typed.iter().filter(there).find(|word| is_title(&word.text))
}

fn middle(word: &Word) -> f32 {
    (word.start + word.end) / 2.0
}

/// The last word before `start` that MedASR surely heard.
fn last_sure(typed: &[Word], start: f32) -> Option<&Word> {
    let sure = |word: &&Word| match word.kind {
        Kind::Command => true,
        // A letter alone can be the start of a title: "with D.".
        Kind::Real => {
            let word = letters(&word.text);
            word.len() > 1 && !FOR_TITLES.contains(&&*word)
        }
        Kind::Tag | Kind::Garbled => false,
    };
    let before = typed.partition_point(|word| middle(word) < start);
    typed[..before].iter().rfind(sure)
}

/// Whether MedASR may have lost a word before the taught one at `place`: there
/// was time for one since the last that is sure, if that is no title. Or it
/// didn't write the title that the word was taught with.
pub fn may_be_lost(typed: &[Word], place: &Range<f32>, spelling: &str) -> bool {
    let last = last_sure(typed, place.start);
    let end = last.map_or(0.0, |word| word.end);
    let room = place.start - end >= ROOM && !last.is_some_and(|word| is_title(&word.text));
    room || with_title(spelling).is_some() && own_title(typed, place).is_none()
}

/// The words that the second typist `heard` before the taught one, which was
/// said at `place`.
fn words_before<'a>(heard: &'a [Word], place: &Range<f32>, spelling: &str) -> &'a [Word] {
    // What it wrote for the taught one starts where it is spelled most like it.
    // That can be a word before the place, as in "A-esplin", or the second in
    // it: "are Zephound" for "Zepbound".
    let alike = |first: usize| {
        let there = heard.get(first..).unwrap_or_default().iter();
        let there = there.take_while(|word| middle(word) < place.end);
        let there: String = there.map(|word| letters(&word.text)).collect();
        strsim::normalized_damerau_levenshtein(&letters(spelling), &there)
    };
    let before = heard.partition_point(|word| middle(word) < place.start);
    let mut first = match heard[..before].last() {
        Some(last) if !is_title(&last.text) => before - 1,
        _ => before,
    };
    while alike(first + 1) > alike(first) {
        first += 1;
    }
    &heard[..first]
}

/// How many of MedASR's `pieces` there are up to the end of a word that the
/// second typist heard, if MedASR wrote that by itself or as the start of
/// another, which can exist too: "nob" for "no" and the start of a name.
fn up_to(word: &Word, pieces: &[Piece], typed: &[Word]) -> Option<usize> {
    let near = |typed: &&Word| (typed.start - word.start).abs() <= APART;
    let ends = |typed: &Word| {
        let start = typed.pieces.start;
        typed.pieces.clone().map(move |i| start..i + 1)
    };
    let mut ends = typed.iter().filter(near).flat_map(ends);
    let same = |part: &Range<usize>| letters(&joined(&pieces[part.clone()])) == letters(&word.text);
    ends.find(same).map(|part| part.end)
}

/// What was said before the taught word at `place`. The second typist's words
/// are in `heard`, if there are any.
pub fn before(
    pieces: &[Piece],
    typed: &[Word],
    heard: &[Word],
    place: Range<f32>,
    spelling: &str,
) -> Before {
    let taught = with_title(spelling);
    let name = taught.map_or(spelling, |(_, name)| name);
    let own = own_title(typed, &place).filter(|_| taught.is_some());
    // Without the second typist's words, the model's own tell what was said
    // before a name that was taught with a title and written without one.
    let heard = match heard {
        [] if taught.is_some() && own.is_none() => typed,
        heard => heard,
    };
    let mut words = words_before(heard, &place, name).iter().rev().peekable();
    // A word that was taught with its title starts with that.
    let name_starts = |title: &Word| place.start.max(title.end);
    let lost = |title: &&Word| {
        let last = last_sure(typed, name_starts(title));
        let written = last.is_some_and(|word| is_title(&word.text));
        TITLES.contains(&&*title.text) && place.start - title.end <= CLOSE && !written
    };
    let title = words.next_if(lost);

    let word_before = words.next().and_then(|word| up_to(word, pieces, typed));
    let Some(title) = title else {
        // The title that was written before such a word stays.
        let from = word_before.max(own.map(|word| word.pieces.end));
        return Before {
            title: String::new(),
            start: place.start,
            from: from.unwrap_or(0),
        };
    };
    // MedASR's pieces from a bit before the title on were written for that, but
    // not a word that it surely heard before, dictated punctuation, or a word
    // that can turn the meaning round.
    let stays = |word: &&Word| {
        let turns = word.kind == Kind::Real && turns_meaning(&letters(&word.text));
        (turns || word.kind == Kind::Command) && word.start < place.start
    };
    let stays = [typed.iter().rfind(stays), last_sure(typed, title.start)];
    let stays = stays.into_iter().flatten().map(|word| word.pieces.end);
    let from = stays.chain(word_before).max().unwrap_or(0);
    let mut starts = pieces[from..].iter().map(|piece| piece.start);
    let for_title = title.start - EARLY..name_starts(title);
    let written = starts.find(|start| for_title.contains(start));
    Before {
        title: format!("{} ", title.text),
        start: written.unwrap_or(title.start),
        from,
    }
}

#[cfg(test)]
mod tests {
    use super::super::swap::words;
    use super::*;
    use crate::garbled_words::RealWords;

    /// Whether it is worth waiting for the second typist before a word that was
    /// said at `start`, after these of MedASR's. Each lasts 0.3 seconds.
    fn worth_it(typed: &str, start: f32, spelling: &str) -> bool {
        let piece = |(i, text): (usize, &str)| Piece {
            text: text.to_string(),
            starts_word: true,
            start: i as f32 * 0.3,
            end: i as f32 * 0.3 + 0.3,
        };
        let pieces: Vec<Piece> = typed.split(' ').enumerate().map(piece).collect();
        let real = RealWords::with([]);
        let typed = words(&pieces, |word| !real.is_garbled(word));
        may_be_lost(&typed, &(start..start + 0.6), spelling)
    }

    #[test]
    fn a_word_can_be_lost_only_where_there_was_time_for_it() {
        for (typed, start, expected) in [
            ("was sent to", 1.2, true),
            ("follow up with D.", 1.2, true),
            ("agree withDr", 0.6, true),
            ("rest {period} This is", 1.2, true),
            ("rest {period} Mr", 0.9, true),
            // There was none, or MedASR wrote a title.
            ("was started on", 0.9, false),
            ("was sent to Dr. [Medic", 1.6, false),
            ("agree with doctor", 1.3, false),
        ] {
            assert_eq!(worth_it(typed, start, "Adebayo"), expected, "{typed}");
        }
        // One that was taught with its title starts with that.
        assert!(worth_it("follow up withD r.", 0.7, "Dr. Borg"));
        assert!(!worth_it("follow up Dr. Bork", 0.6, "Dr. Borg"));
    }
}
