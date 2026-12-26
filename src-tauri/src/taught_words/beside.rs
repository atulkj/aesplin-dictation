//! Aesplin: what was said right beside a taught word, where MedASR goes wrong
//! most often and the second typist seldom does.
//!
//! - MedASR runs the word before into a name that it can't write: for "adding
//!   Zepbound" it writes "addingunigible". If the second typist heard "adding"
//!   there, that much of it stays.
//! - MedASR loses titles: for "to Dr. Adebayo" it writes "toD[unintelligible]",
//!   for "Mrs. Mwangi" "is his [Medic", or nothing at all. If the second typist
//!   heard one, the name goes in with it, from where MedASR began to write it.
//! - MedASR writes a small word for how a name starts or ends: "His brother and
//!   agaragean carries" for "His brother Nagarajan carries". If the second
//!   typist heard "brother" right before the name, or "carries" right after it,
//!   what lies in between was written for the name, so it goes (`strays`).
//!   It can also have been said and run into the name by the second typist, so
//!   it stays if that lasts longer than the taught word did.
//! - A short name is best taught with its title: "Dr. Borg". The title that was
//!   written before it stays, since it can be another one ("Mrs. Borg"), and
//!   `after` leaves out its own there. If none was written, the word before is
//!   easily taken for it ("daughter" for "Doctor"), so that one stays too.

use std::ops::Range;

use super::decide::is_number;
use super::swap::{bare, joined, letters, Kind, Piece, Word, HYPHENS, MARKS};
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
const APART: f32 = 0.25;

/// How much of a word can lie outside the place if MedASR wrote it for how the
/// taught one starts or ends, in seconds.
const STRAY: f32 = 0.2;
/// How far what the second typist wrote for the taught word can reach out of
/// the place, if there is no other word in it.
const LONGER: f32 = 0.12;
/// How close to where the taught word starts MedASR starts a stray, at most.
const EDGE: f32 = 0.1;
/// MedASR's times are multiples of this.
const FRAME: f32 = 0.04;

/// What was said beside a taught word, and what MedASR wrote for it.
pub struct Beside {
    /// The title that MedASR lost, with a space after it, or nothing.
    pub title: String,
    /// When MedASR began to write that, or else when it was said. Without one,
    /// when the word starts.
    pub start: f32,
    /// The pieces that it can have written for them.
    pub between: Range<usize>,
    /// Those that it wrote for how the word starts or ends, beside the place.
    pub strays: Vec<usize>,
}

/// Some doctors write "Dr" without a full stop.
pub fn is_title(word: &str) -> bool {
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

/// Whether it is worth the wait to ask the second typist what was said beside
/// the taught word at `place`.
///
/// - MedASR may have lost a word before it: there was time for one since the
///   last that is sure, if that is no title. Or it didn't write the title that
///   the word was taught with.
/// - It wrote a word that exists, or a number, where the taught one was said,
///   or an "s" on the word before. That can be a stray, unless it wrote the
///   taught word itself there (`right`).
pub fn worth_asking(
    pieces: &[Piece],
    typed: &[Word],
    place: &Range<f32>,
    spelling: &str,
    right: bool,
) -> bool {
    let last = last_sure(typed, place.start);
    let end = last.map_or(0.0, |word| word.end);
    let room = place.start - end >= ROOM && !last.is_some_and(|word| is_title(&word.text));
    let no_title = with_title(spelling).is_some() && own_title(typed, place).is_none();

    let stray = |word: &Word| {
        let last = &pieces[word.pieces.end - 1];
        let from = place.start - EDGE;
        // The word before the taught one can reach into the place a bit.
        let there = word.start >= from
            || word.end >= place.start + EDGE
            || last.text == "s" && last.start >= from;
        there
            && word.start < place.end - FRAME / 2.0
            && word.kind == Kind::Real
            && !is_title(&word.text)
            && (is_number(word) || !stays(word))
    };
    room || no_title || !right && typed.iter().any(stray)
}

/// Which of the words that the second typist `heard` it wrote for the taught
/// one, which was said at `place`.
fn written_for(heard: &[Word], place: &Range<f32>, spelling: &str) -> Range<usize> {
    // They are spelled most like it. A word that lies mostly beside the place
    // can be one of them, as in "A-esplin", and one in it can be none: "are
    // Zephound" for "Zepbound".
    let wrong = |words: Range<usize>| {
        let there = heard[words].iter().map(|word| letters(&word.text));
        strsim::damerau_levenshtein(&letters(spelling), &there.collect::<String>())
    };
    let partly = |word: &Word| {
        let inside = word.between(place.start, place.end);
        let some = inside > (word.end - word.start) / 3.0;
        (some || word.text.ends_with(HYPHENS)) && !is_title(&word.text)
    };
    let mut first = heard.partition_point(|word| middle(word) < place.start);
    let mut end = heard.partition_point(|word| middle(word) < place.end);
    if first > 0 && partly(&heard[first - 1]) && wrong(first - 1..end) < wrong(first..end) {
        first -= 1;
    }
    while first + 1 < end && wrong(first + 1..end) < wrong(first..end) {
        first += 1;
    }
    if heard.get(end).is_some_and(partly) && wrong(first..end + 1) < wrong(first..end) {
        end += 1;
    }
    while first + 1 < end && wrong(first..end - 1) < wrong(first..end) {
        end -= 1;
    }
    first..end
}

/// The pieces that MedASR wrote for a word that the second typist heard, if it
/// wrote that by itself or as the start of another, which can exist too: "nob"
/// for "no" and the start of a name. Of a word that was said twice, the nearer.
fn written_by_both(word: &Word, pieces: &[Piece], typed: &[Word]) -> Option<Range<usize>> {
    let apart = |typed: &Word| (typed.start - word.start).abs();
    let part = |typed: &Word| {
        let start = typed.pieces.start;
        let mut parts = typed.pieces.clone().map(|i| start..i + 1);
        parts.find(|part| letters(&joined(&pieces[part.clone()])) == letters(&word.text))
    };
    let near = typed.iter().filter(|typed| apart(typed) <= APART);
    let same = near.filter_map(|typed| Some((apart(typed), part(typed)?)));
    let nearest = same.min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map(|(_, part)| part)
}

/// What is never taken for a part of a name's sound: dictated punctuation,
/// headings, and words that can turn the meaning round.
fn stays(word: &Word) -> bool {
    match word.kind {
        Kind::Command => true,
        Kind::Real => word.text.contains('[') || turns_meaning(&letters(&word.text)),
        Kind::Tag | Kind::Garbled => false,
    }
}

/// What was said beside the taught word at `place`. The second typist's words
/// are in `heard`, if there are any.
pub fn beside(
    pieces: &[Piece],
    typed: &[Word],
    heard: &[Word],
    place: Range<f32>,
    spelling: &str,
) -> Beside {
    let taught = with_title(spelling);
    let name = taught.map_or(spelling, |(_, name)| name);
    let own = own_title(typed, &place).filter(|_| taught.is_some());
    // Without the second typist's words, the model's own tell what was said
    // before a name that was taught with a title and written without one.
    let heard = match heard {
        [] if taught.is_some() && own.is_none() => typed,
        heard => heard,
    };
    let heard_name = written_for(heard, &place, name);
    let mut words = heard[..heard_name.start].iter().rev().peekable();
    // A word that was taught with its title starts with that.
    let name_starts = |title: &Word| place.start.max(title.end);
    let lost = |title: &&Word| {
        let last = last_sure(typed, name_starts(title));
        let written = last.is_some_and(|word| is_title(&word.text));
        TITLES.contains(&&*title.text) && place.start - title.end <= CLOSE && !written
    };
    let title = words.next_if(lost);

    let both = |word: &Word| written_by_both(word, pieces, typed);
    let word_before = words.next().and_then(both).map(|word| word.end);
    let later = |word: &Range<usize>| pieces[word.start].start > (place.start + place.end) / 2.0;
    let word_after = heard.get(heard_name.end).and_then(both).filter(later);
    let to = word_after.map_or(pieces.len(), |word| word.start);

    let (from, start, title) = match title {
        // The title that was written before such a word stays.
        None => {
            let from = word_before.max(own.map(|word| word.pieces.end));
            (from.unwrap_or(0), place.start, String::new())
        }
        // MedASR's pieces from a bit before the title on were written for that,
        // but not a word that it surely heard before, or one that stays.
        Some(title) => {
            let stays = |word: &&Word| stays(word) && word.start < place.start;
            let stays = [typed.iter().rfind(stays), last_sure(typed, title.start)];
            let stays = stays.into_iter().flatten().map(|word| word.pieces.end);
            let from = stays.chain(word_before).max().unwrap_or(0);
            let mut starts = pieces[from..].iter().map(|piece| piece.start);
            let for_title = title.start - EARLY..name_starts(title);
            let written = starts.find(|start| for_title.contains(start));
            let start = written.unwrap_or(title.start);
            (from, start, format!("{} ", title.text))
        }
    };
    let written = &heard[heard_name];
    let all: String = written.iter().map(|word| letters(&word.text)).collect();
    // A word that the second typist ran into the name was said: "trichlithe
    // leak" for "TriClip the leak".
    let ran_in = |word: &Word| {
        let (word, name) = (letters(&word.text), letters(name));
        let more = |has: fn(&str, &str) -> bool| has(&all, &word) && !has(&name, &word);
        word.len() > 2
            && (more(|text, word| text.starts_with(word))
                || more(|text, word| text.ends_with(word)))
    };
    // MedASR's number is none if the second typist wrote only a name there:
    // "tendine" for "10dine".
    let is_name = |word: &Word| word.kind == Kind::Garbled || letters(&word.text) == letters(name);
    let no_number = !written.is_empty() && written.iter().all(is_name);
    let stays = |word: &Word| match is_number(word) {
        true => !no_number,
        false => stays(word) || is_title(&word.text) || word.kind == Kind::Real && ran_in(word),
    };
    // So was one that makes its word for the name last longer than that did:
    // "Avarin place" for "Aveir in place".
    let (first, last) = (written.first(), written.last());
    let early = first.map_or(0.0, |word| place.start - word.start);
    let late = last.map_or(0.0, |word| word.end - place.end);
    let known = (
        word_before.is_some() && early <= LONGER,
        to < pieces.len() && late <= LONGER,
    );
    Beside {
        title,
        start,
        between: from..to,
        strays: strays(pieces, typed, start..place.end, from..to, known, stays),
    }
}

/// The pieces that MedASR wrote for how the taught word at `place` starts or
/// ends. They are `between` the words that were said right before and after it,
/// where those are `known`.
fn strays(
    pieces: &[Piece],
    typed: &[Word],
    place: Range<f32>,
    between: Range<usize>,
    known: (bool, bool),
    stays: impl Fn(&Word) -> bool,
) -> Vec<usize> {
    let of_word = |word: &Word| {
        // "Brother's" for "brother Zgurski", but "Hester's" is just that.
        let (all, known) = match middle(word) < (place.start + place.end) / 2.0 {
            true => (word.pieces.clone(), known.0),
            false => (bare(pieces, word), known.1),
        };
        let own = all.start.max(between.start)..all.end.min(between.end);
        // `swap` cuts garbled words and tags, which a word can be stuck to.
        if !known || own.is_empty() || word.kind != Kind::Real || stays(word) {
            return 0..0;
        }
        let before = (place.start - pieces[own.start].start).max(0.0);
        let after = (word.end - place.end).max(0.0);
        if before + after <= STRAY {
            own
        } else {
            0..0
        }
    };
    // The hyphen of "10-" goes with it.
    let mark = |c: char| MARKS.contains(c) && !HYPHENS.contains(&c);
    let all = typed.iter().flat_map(of_word);
    all.filter(|&i| !pieces[i].text.chars().all(mark)).collect()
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
        worth_asking(&pieces, &typed, &(start..start + 0.6), spelling, false)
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
        assert!(!worth_it("follow up Dr. Borgh", 0.6, "Dr. Borg"));
    }

    #[test]
    fn a_word_that_exists_can_be_a_stray() {
        for (typed, expected) in [
            ("his brother and agaragean", true),
            ("his brother agaragean and", true),
            ("his brother 10dine", true),
            // Nothing beside it is, or it stays anyway.
            ("his brother agaragean", false),
            ("his brother not agaragean", false),
        ] {
            assert_eq!(worth_it(typed, 0.6, "Nagarajan"), expected, "{typed}");
        }
    }
}
