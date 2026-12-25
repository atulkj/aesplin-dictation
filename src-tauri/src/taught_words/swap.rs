//! Aesplin: puts a taught word in the place of whatever the model wrote for
//! it.
//!
//! MedASR never learned names. Where one is said it writes a word that is
//! close ("zedni"), a broken tag ("[Medic"), or nothing. Its pieces of words
//! carry the time they were said, so what it wrote for the taught word can be
//! told from the words beside it:
//!
//! - A word that exists goes or stays as a whole, by whether at least half of
//!   it lies in the place.
//! - A garbled word is cut at its pieces, since MedASR runs a name into its
//!   neighbours: "affectedhiter" gives "affected Hester".
//! - A tag goes as a whole. MedASR starts it early, while "Dr." is still
//!   being said.
//! - Dictated punctuation always stays, also when a garbled word ran into it:
//!   "[unintelligibleperiod}" gives "Zednik {period}".
//! - A full stop or comma after the word stays on it, and so does an "'s"
//!   that was said after it.

use std::ops::Range;

use crate::medical_format::token_value;

/// A piece of a word, as the model wrote it. Times are in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub starts_word: bool,
    pub start: f32,
    pub end: f32,
}

/// How far a garbled word's pieces may lie outside the place and still go.
const SLACK: f32 = 0.06;
/// How long before the place MedASR's tag for it may end.
const TAG_REACH: f32 = 0.5;
/// What can stand right after a word.
pub const MARKS: &str = ".,;:?!";

/// A word's pieces, and whether they are dictated punctuation.
pub struct Word {
    pub pieces: Range<usize>,
    pub command: bool,
}

/// `pieces` with the `found` words in them. Those are in order and don't
/// overlap.
pub fn swap(pieces: &[Piece], found: &[Piece], is_real: impl Fn(&str) -> bool) -> Vec<Piece> {
    let words = words(pieces);
    // Which of `found` takes the place of each piece.
    let mut taken: Vec<Option<usize>> = vec![None; pieces.len()];
    for (n, place) in found.iter().enumerate() {
        for piece in covered(pieces, &words, place, &is_real) {
            taken[piece].get_or_insert(n);
        }
    }

    let mut text: Vec<Piece> = Vec::new();
    let mut waiting = found.iter().enumerate().peekable();
    for word in &words {
        let of_word = &pieces[word.pieces.clone()];
        // A place where the model wrote nothing.
        let unwritten = |(n, place): &(usize, &Piece)| {
            place.start < of_word[0].start + 0.02 && !taken.contains(&Some(*n))
        };
        while let Some((_, place)) = waiting.next_if(unwritten) {
            text.push(place.clone());
        }
        if word.command {
            let first = text.len();
            text.extend_from_slice(of_word);
            text[first].starts_word = true;
            if !text[first].text.starts_with('{') {
                text[first].text.insert(0, '{');
            }
            continue;
        }
        // MedASR sometimes writes a space and nothing after it.
        if of_word.iter().all(|piece| piece.text.is_empty()) {
            continue;
        }
        let all: Vec<usize> = word.pieces.clone().collect();
        for run in all.chunk_by(|&a, &b| taken[a] == taken[b]) {
            let of_run = &pieces[run[0]..run[0] + run.len()];
            match taken[run[0]] {
                Some(taker) => {
                    while let Some((_, place)) = waiting.next_if(|(n, _)| *n <= taker) {
                        text.push(place.clone());
                    }
                }
                None if run.len() == all.len() => text.extend_from_slice(of_run),
                None => leave(&mut text, of_run),
            }
        }
    }
    text.extend(waiting.map(|(_, place)| place.clone()));
    text
}

/// Adds what is left of a word that was cut: "'s" and full stops on the word
/// before, the rest as a word of its own. Brackets alone go.
fn leave(text: &mut Vec<Piece>, rest: &[Piece]) {
    let all = joined(rest);
    let mut marks = all.as_str();
    if let Some(after) = marks.strip_prefix(['\'', '\u{2019}']) {
        marks = after.strip_prefix('s').unwrap_or(after);
    }
    let on_the_word = marks.chars().all(|c| MARKS.contains(c));
    if !all.is_empty() && (on_the_word || all.contains(char::is_alphanumeric)) {
        let first = text.len();
        text.extend_from_slice(rest);
        text[first].starts_word = !on_the_word;
    }
}

/// Groups pieces into words. Dictated punctuation, "{new paragraph}", is a
/// word of its own.
pub fn words(pieces: &[Piece]) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut in_command = false;
    for (i, piece) in pieces.iter().enumerate() {
        let opens = piece.text.starts_with('{');
        match words.last_mut() {
            Some(word) if in_command => word.pieces.end = i + 1,
            Some(word) if !opens && !piece.starts_word && !word.command => word.pieces.end = i + 1,
            _ => words.push(Word {
                pieces: i..i + 1,
                command: opens,
            }),
        }
        in_command = (in_command || opens) && !piece.text.contains('}');
        if !piece.text.ends_with('}') {
            continue;
        }
        // A garbled word that ran into a command: "[Medperiod}".
        if let Some(word) = words.last_mut().filter(|word| !word.command) {
            let all = word.pieces.clone();
            let command = |&at: &usize| {
                let text = joined(&pieces[at..all.end]);
                token_value(text.trim_end_matches('}')).is_some()
            };
            let Some(at) = all.clone().find(command) else {
                continue;
            };
            word.pieces.end = at;
            if word.pieces.is_empty() {
                words.pop();
            }
            words.push(Word {
                pieces: at..all.end,
                command: true,
            });
        }
    }
    words
}

/// The pieces as text, with a space before each that starts a word.
pub fn joined(pieces: &[Piece]) -> String {
    let mut text = String::new();
    for piece in pieces {
        if piece.starts_word && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&piece.text);
    }
    text
}

/// A full stop, a comma and so on.
fn is_mark(piece: &Piece) -> bool {
    !piece.text.is_empty() && piece.text.chars().all(|c| MARKS.contains(c))
}

/// When a word starts and ends. MedASR doesn't say when a piece ends, so
/// that is no later than the next word starts.
pub fn time_of(pieces: &[Piece], words: &[Word], word: usize) -> Range<f32> {
    let start_of = |word: &Word| pieces[word.pieces.start].start;
    let next = words.get(word + 1).map_or(f32::MAX, start_of);
    start_of(&words[word])..pieces[words[word].pieces.end - 1].end.min(next)
}

/// The pieces that the model wrote for the word at `place`.
fn covered(
    pieces: &[Piece],
    words: &[Word],
    place: &Piece,
    is_real: impl Fn(&str) -> bool,
) -> Vec<usize> {
    let start_of = |word: &Word| pieces[word.pieces.start].start;
    let start = place.start;
    // A command is never part of the word.
    let command = words
        .iter()
        .filter(|word| word.command)
        .map(start_of)
        .find(|&at| at > start + 0.1);
    let end = command.map_or(place.end, |at| at.min(place.end));

    let mut covered = Vec::new();
    for (n, word) in words.iter().enumerate() {
        if word.command {
            continue;
        }
        let of_word = &pieces[word.pieces.clone()];
        let marks = of_word.iter().rev().take_while(|piece| is_mark(piece));
        let before_marks = word.pieces.start..word.pieces.end - marks.count();
        let text = joined(of_word);
        let time = time_of(pieces, words, n);
        let next = words.get(n + 1);
        let last_before = !next.is_some_and(|next| next.command || start_of(next) < start);
        let real = text.contains(char::is_alphanumeric) && is_real(&text);
        // Headings are in capitals: "[PLAN]". Tags aren't: "[unintelligible]".
        let heading = real && !text.contains(char::is_lowercase);
        if text.contains('[') && !heading {
            let inside = of_word
                .iter()
                .any(|piece| piece.start >= start - SLACK && piece.start < end);
            if inside || (time.start < end && time.end > start - TAG_REACH && last_before) {
                let at = |bracket| {
                    of_word
                        .iter()
                        .position(|piece| piece.text.contains(bracket))
                };
                let first = word.pieces.start + at('[').unwrap_or(0);
                let last = at(']').map_or(before_marks.end, |at| word.pieces.start + at + 1);
                covered.extend(first..last.max(first + 1));
            }
        } else if time.end <= start || time.start >= end {
            continue;
        } else if real {
            if time.end.min(end) - time.start.max(start) >= (time.end - time.start) / 2.0 {
                covered.extend(before_marks);
            }
        } else {
            let inside =
                |&i: &usize| pieces[i].start >= start - SLACK && pieces[i].start < end + SLACK;
            covered.extend(before_marks.filter(inside));
        }
    }
    covered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "_affe@0.1 cted@0.3": an underscore starts a word.
    fn pieces(text: &str) -> Vec<Piece> {
        let pieces = text.split(' ').map(|piece| {
            let (text, at) = piece.split_once('@').unwrap();
            let start: f32 = at.parse().unwrap();
            Piece {
                text: text.trim_start_matches('_').to_string(),
                starts_word: text.starts_with('_'),
                start,
                end: start + 0.2,
            }
        });
        pieces.collect()
    }

    fn swapped(text: &str, found: &[(&str, f32, f32)]) -> String {
        let found = found.iter().map(|&(text, start, end)| Piece {
            text: text.to_string(),
            starts_word: true,
            start,
            end,
        });
        let real = "a affected at be by dr eg i in me near noon plan princeless saw see she still \
                    the today was";
        let is_real = |word: &str| {
            let letters: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            real.split(' ')
                .any(|real| real == letters.to_lowercase().as_str())
        };
        joined(&swap(&pieces(text), &found.collect::<Vec<_>>(), is_real))
    }

    #[test]
    fn it_takes_the_place_of_what_was_written_for_it() {
        for (written, found, expected) in [
            // A garbled word, a real one, and nothing at all.
            (
                "_i@0 _saw@0.2 _zed@0.5 ni@0.7 _today@1.1",
                ("Zednik", 0.5, 1.0),
                "i saw Zednik today",
            ),
            (
                "_i@0 _saw@0.2 _me@0.5 _today@1.1",
                ("Zednik", 0.5, 1.0),
                "i saw Zednik today",
            ),
            (
                "_i@0 _saw@0.2 _today@1.1",
                ("Zednik", 0.5, 1.0),
                "i saw Zednik today",
            ),
            // At either end.
            (
                "_zed@0.1 ni@0.3 _was@0.7",
                ("Zednik", 0.1, 0.6),
                "Zednik was",
            ),
            ("_i@0 _saw@0.2", ("Zednik", 0.6, 1.1), "i saw Zednik"),
            ("", ("Zednik", 0.6, 1.1), "Zednik"),
        ] {
            let written = if written.is_empty() { "_@0" } else { written };
            assert_eq!(swapped(written, &[found]), expected);
        }
    }

    #[test]
    fn words_beside_it_stay() {
        // A garbled word is cut where the name begins and ends.
        assert_eq!(
            swapped(
                "_affe@0.1 cted@0.3 hi@0.6 ter@0.8 was@1.1",
                &[("Hester", 0.62, 1.03)]
            ),
            "affected Hester was"
        );
        // A real word goes or stays as a whole.
        assert_eq!(
            swapped(
                "_see@0.1 _near@0.4 _gid@0.7 ni@0.8 _at@1.1",
                &[("Zednik", 0.55, 1.15)]
            ),
            "see near Zednik at"
        );
        // Two in a row.
        assert_eq!(
            swapped(
                "_by@0.1 _hi@0.4 ter@0.6 prin@0.8 _was@1.3",
                &[("Hester", 0.4, 0.75), ("Prynne", 0.76, 1.2)]
            ),
            "by Hester Prynne was"
        );
    }

    #[test]
    fn a_tag_goes_as_a_whole() {
        // MedASR starts it while "Dr." is still being said.
        assert_eq!(
            swapped(
                "_by@0.1 _Dr@0.3 .@0.4 _[@0.45 Med@0.5 ic@0.6 _today@1.2",
                &[("Zednik", 0.6, 1.05)]
            ),
            "by Dr. Zednik today"
        );
        assert_eq!(
            swapped(
                "_saw@0.1 _[@0.3 un@0.35 intelligible@0.5 ]@0.7 _today@1.6",
                &[("Zednik", 0.9, 1.4)]
            ),
            "saw Zednik today"
        );
        // A heading isn't a tag.
        assert_eq!(
            swapped("_[@0.1 PLAN@0.2 ]@0.4", &[("Zednik", 0.6, 1.1)]),
            "[PLAN] Zednik"
        );
    }

    #[test]
    fn punctuation_stays() {
        assert_eq!(
            swapped(
                "_[@0.4 Med@0.5 ic@0.7 per@1.1 iod@1.2 }@1.3",
                &[("Zednik", 0.5, 1.2)]
            ),
            "Zednik {period}"
        );
        assert_eq!(
            swapped(
                "_see@0.1 _zed@0.5 ni@0.7 's@0.95 _{@1.5 new@1.6 _para@1.7 graph@1.8 }@1.9",
                &[("Zednik", 0.5, 0.85)]
            ),
            "see Zednik's {new paragraph}"
        );
        assert_eq!(
            swapped(
                "_zed@0.5 .@0.6 ni@0.7 .@0.8 _She@1.4",
                &[("Zednik", 0.5, 0.9)]
            ),
            "Zednik. She"
        );
        // Brackets alone go.
        assert_eq!(
            swapped("_zed@0.5 ni@0.7 ]@1 _was@1.4", &[("Zednik", 0.5, 0.9)]),
            "Zednik was"
        );
    }

    #[test]
    fn the_rest_is_not_touched() {
        let written = "_[@0.1 PLAN@0.2 ]@0.4 _{@0.5 colon@0.6 }@0.7 _be@1 _still@1.2 .@1.5";
        assert_eq!(swap(&pieces(written), &[], |_| true), pieces(written));
    }
}
