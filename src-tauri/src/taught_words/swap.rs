//! Aesplin: puts a taught word in the place of whatever the model wrote for
//! it.
//!
//! MedASR never learned names. Where one is said it writes a word that is
//! close ("zedni"), a broken tag ("[Medic"), or nothing. Its pieces of words
//! carry the time they were said, so what it wrote for the taught word can be
//! told from the words beside it:
//!
//! - A garbled word is cut at its pieces, since MedASR runs a name into its
//!   neighbours: "affectedhiter" gives "affected Hester".
//! - A tag goes as a whole, with what is stuck to it. MedASR starts it early,
//!   while "Dr." is still being said.
//! - A word that exists goes if all of it lies in the place. If a part of it
//!   does, it goes if the place sounds more like the taught word with it than
//!   without: "a tobacco" for "Etobicoke", but only "verr" of "the verr" for
//!   "Aveir".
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

/// A garbled word is cut where the model starts a word, if it does so this
/// close to the edge of the place.
const NEAR: f32 = 0.1;
/// If not, its pieces go from this long before the place to this long before
/// its end.
const BEFORE: f32 = 0.05;
const BEFORE_END: f32 = 0.03;
/// What is left of it goes too if it is shorter than this and isn't a word.
const REST: f32 = 0.25;
/// How far a word that lies in the place may stick out.
const INSIDE: f32 = 0.02;
/// How much more alike the place has to be with the word before it, and with
/// the word after it, for them to be a part of it. (Learned from 308 words
/// that were said beside a taught one, and 81 that were written for it.)
const WITH_THE_LAST: f32 = -0.15;
const WITH_THE_NEXT: f32 = 0.3;
/// How long before the place MedASR's tag for it may end.
const TAG_REACH: f32 = 0.5;
/// A letter that lasts no longer than this wasn't said by itself.
const NO_LETTER: f32 = 0.07;
/// What can stand right after a word.
pub const MARKS: &str = ".,;:?!";

/// What the model wrote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Dictated punctuation: "{new paragraph}".
    Command,
    /// A word that exists, a number, or a heading: "[PLAN]".
    Real,
    /// Such as "[unintelligible]", often without its end.
    Tag,
    /// Anything else.
    Garbled,
}

/// A word that the model wrote.
#[derive(Debug)]
pub struct Word {
    pub pieces: Range<usize>,
    pub kind: Kind,
    pub text: String,
    /// When it was said. MedASR doesn't say when a piece ends, so that is no
    /// later than the next word starts.
    pub start: f32,
    pub end: f32,
}

impl Word {
    /// How long it was said between two times.
    pub fn between(&self, start: f32, end: f32) -> f32 {
        (self.end.min(end) - self.start.max(start)).max(0.0)
    }
}

/// `pieces` with the `found` words in them. Those are in order and don't
/// overlap. `alike` says how much a stretch sounds like one of them.
pub fn swap(
    pieces: &[Piece],
    found: &[Piece],
    is_real: impl Fn(&str) -> bool,
    alike: impl Fn(usize, Range<f32>) -> f32,
) -> Vec<Piece> {
    let words = words(pieces, &is_real);
    // Which of `found` takes the place of each piece.
    let mut taken: Vec<Option<usize>> = vec![None; pieces.len()];
    for (n, place) in found.iter().enumerate() {
        for piece in covered(pieces, &words, place, &is_real, |stretch| alike(n, stretch)) {
            taken[piece].get_or_insert(n);
        }
    }

    let mut text: Vec<Piece> = Vec::new();
    let mut waiting = found.iter().enumerate().peekable();
    for word in &words {
        let of_word = &pieces[word.pieces.clone()];
        // A place where the model wrote nothing.
        let unwritten = |(n, place): &(usize, &Piece)| {
            place.start < word.start + 0.02 && !taken.contains(&Some(*n))
        };
        while let Some((_, place)) = waiting.next_if(unwritten) {
            text.push(place.clone());
        }
        if word.kind == Kind::Command {
            let first = text.len();
            text.extend_from_slice(of_word);
            text[first].starts_word = true;
            if !text[first].text.starts_with('{') {
                text[first].text.insert(0, '{');
            }
            continue;
        }
        // MedASR sometimes writes a space and nothing after it.
        if word.text.is_empty() {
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

/// Groups pieces into words. Dictated punctuation is a word of its own.
pub fn words(pieces: &[Piece], is_real: impl Fn(&str) -> bool) -> Vec<Word> {
    // The pieces of each word, and whether it is dictated punctuation.
    let mut words: Vec<(Range<usize>, bool)> = Vec::new();
    let mut in_command = false;
    for (i, piece) in pieces.iter().enumerate() {
        let opens = piece.text.starts_with('{');
        // MedASR sometimes starts a word twice: "b Barostim".
        let starts = |word: &Range<usize>| {
            let begun = joined(&pieces[word.clone()]);
            let letter = begun.chars().count() <= 1 && !matches!(&*begun, "a" | "I" | "i");
            piece.starts_word && !(letter && piece.start - pieces[word.start].start < NO_LETTER)
        };
        match words.last_mut() {
            Some((word, _)) if in_command => word.end = i + 1,
            Some((word, command)) if !opens && !*command && !starts(word) => word.end = i + 1,
            _ => words.push((i..i + 1, opens)),
        }
        in_command = (in_command || opens) && !piece.text.contains('}');
        if !piece.text.ends_with('}') {
            continue;
        }
        // A garbled word that ran into a command: "[Medperiod}".
        if let Some((word, _)) = words.last_mut().filter(|(_, command)| !command) {
            let all = word.clone();
            let command = |&at: &usize| {
                let text = joined(&pieces[at..all.end]);
                token_value(text.trim_end_matches('}')).is_some()
            };
            let Some(at) = all.clone().find(command) else {
                continue;
            };
            word.end = at;
            if at == all.start {
                words.pop();
            }
            words.push((at..all.end, true));
        }
    }

    let starts = words.iter().map(|(word, _)| pieces[word.start].start);
    let next = starts.skip(1).chain([f32::MAX]);
    let word = |((of_word, command), next): (&(Range<usize>, bool), f32)| {
        let text = joined(&pieces[of_word.clone()]);
        let real = text.contains(char::is_alphanumeric) && is_real(&text);
        // Headings are in capitals and tags aren't: "[PLAN]", "[Medic".
        let heading = real && text.contains(']') && !text.contains(char::is_lowercase);
        Word {
            kind: match () {
                _ if *command => Kind::Command,
                _ if text.contains('[') && !heading => Kind::Tag,
                _ if real => Kind::Real,
                _ => Kind::Garbled,
            },
            text,
            start: pieces[of_word.start].start,
            end: pieces[of_word.end - 1].end.min(next),
            pieces: of_word.clone(),
        }
    };
    words.iter().zip(next).map(word).collect()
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

/// The pieces that the model wrote for the word at `place`.
fn covered(
    pieces: &[Piece],
    words: &[Word],
    place: &Piece,
    is_real: impl Fn(&str) -> bool,
    alike: impl Fn(Range<f32>) -> f32,
) -> Vec<usize> {
    let start = place.start;
    // A command is never part of the word.
    let mut commands = words.iter().filter(|word| word.kind == Kind::Command);
    let command = commands.find(|word| word.start > start + NEAR);
    let end = command.map_or(place.end, |word| word.start.min(place.end));

    // The pieces of garbled words and tags.
    let near = |edge: f32| {
        let starts = words.iter().map(|word| word.start);
        let near = starts.filter(|start| (start - edge).abs() <= NEAR);
        near.min_by(|a, b| (a - edge).abs().total_cmp(&(b - edge).abs()))
    };
    let first = near(start).unwrap_or(start - BEFORE);
    let after = near(end).unwrap_or(end - BEFORE_END);
    let in_place = |i: usize| (first..after).contains(&pieces[i].start);
    let garbled = |word: &Word| -> Vec<usize> {
        let all = bare(pieces, word);
        let Some(from) = all.clone().find(|&i| in_place(i)) else {
            return Vec::new();
        };
        let to = all.clone().rfind(|&i| in_place(i)).map_or(from, |i| i + 1);
        let goes = |rest: &Range<usize>, seconds: f32| {
            let text = joined(&pieces[rest.clone()]);
            seconds < REST && !text.starts_with(['\'', '\u{2019}']) && !is_real(&text)
        };
        let (before, behind) = (all.start..from, to..all.end);
        let from = match goes(&before, pieces[from].start - word.start) {
            true => all.start,
            false => from,
        };
        let to = match goes(&behind, word.end - end) {
            true => all.end,
            false => to,
        };
        (from..to).collect()
    };
    let tag = |n: usize| -> Vec<usize> {
        let word = &words[n];
        let all = bare(pieces, word);
        let last_before = words
            .get(n + 1)
            .is_none_or(|next| next.kind != Kind::Command && next.start >= first);
        let early = word.start < after && word.end > first - TAG_REACH && last_before;
        if early || all.clone().any(in_place) {
            // "]e" is a piece of the tag, and "]period" was said after it.
            let glued = all.clone().find(|&i| pieces[i].start >= end);
            let said = glued.is_some_and(|i| {
                let text = joined(&pieces[i..all.end]);
                pieces[i].start > end + NEAR || token_value(&text).is_some()
            });
            (all.start..glued.filter(|_| said).unwrap_or(all.end)).collect()
        } else {
            Vec::new()
        }
    };

    let mut goes: Vec<Vec<usize>> = (0..words.len())
        .map(|n| match words[n].kind {
            Kind::Command => Vec::new(),
            Kind::Garbled => garbled(&words[n]),
            Kind::Tag => tag(n),
            Kind::Real => {
                let word = &words[n];
                let inside = word.start >= start - INSIDE && word.end <= end + INSIDE;
                let all = bare(pieces, word);
                all.filter(|_| inside).collect()
            }
        })
        .collect();

    // Words that exist and lie in the place in part.
    let partly = |n: usize| words[n].kind == Kind::Real && words[n].between(start, end) > 0.0;
    let whole = |n: usize| bare(pieces, &words[n]).collect();
    let some = |goes: &Vec<usize>| !goes.is_empty();
    match goes.iter().position(some).zip(goes.iter().rposition(some)) {
        Some((first, last)) => {
            for n in (first..last).filter(|&n| partly(n)) {
                goes[n] = whole(n);
            }
            for n in (0..first).rev().take_while(|&n| partly(n)) {
                let word = &words[n];
                if alike(word.start..end) <= alike(word.end..end) + WITH_THE_LAST {
                    break;
                }
                goes[n] = whole(n);
            }
            for n in (last + 1..words.len()).take_while(|&n| partly(n)) {
                let word = &words[n];
                if alike(start..word.end) <= alike(start..word.start) + WITH_THE_NEXT {
                    break;
                }
                goes[n] = whole(n);
            }
        }
        // Nothing else was written there, so it has to be one of these.
        None => {
            for n in (0..words.len()).filter(|&n| partly(n)) {
                let word = &words[n];
                if word.between(start, end) >= (word.end - word.start) / 2.0 {
                    goes[n] = whole(n);
                }
            }
        }
    }
    goes.concat()
}

/// A word's pieces without an "'s" and full stops and commas at its end.
fn bare(pieces: &[Piece], word: &Word) -> Range<usize> {
    let ends = |&i: &usize| {
        let rest = joined(&pieces[i..word.pieces.end]);
        let rest = rest.trim_end_matches(|c| MARKS.contains(c));
        matches!(rest, "" | "'s" | "\u{2019}s")
    };
    word.pieces.start..word.pieces.clone().find(ends).unwrap_or(word.pieces.end)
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

    /// `found` are the words, and where they were said.
    fn swapped(text: &str, found: &[(&str, f32, f32)]) -> String {
        swapped_with(text, found, |_, _| 0.0)
    }

    fn swapped_with(
        text: &str,
        found: &[(&str, f32, f32)],
        alike: impl Fn(usize, Range<f32>) -> f32,
    ) -> String {
        let found = found.iter().map(|&(text, start, end)| Piece {
            text: text.to_string(),
            starts_word: true,
            start,
            end,
        });
        let real = "a affected around at be by dose dr eg from i in is me near noon of plan \
                    princeless saw see she still the today was who with";
        let is_real = |word: &str| {
            let letters: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            real.split(' ')
                .any(|real| real == letters.to_lowercase().as_str())
        };
        let found: Vec<Piece> = found.collect();
        joined(&swap(&pieces(text), &found, is_real, alike))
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
        // Two in a row.
        assert_eq!(
            swapped(
                "_by@0.1 _hi@0.4 ter@0.6 prin@0.8 _was@1.3",
                &[("Hester", 0.4, 0.75), ("Prynne", 0.76, 1.2)]
            ),
            "by Hester Prynne was"
        );
    }

    /// What MedASR wrote, where the word was found, and where it was said.
    #[test]
    fn the_sound_decides_on_a_word_at_the_edge() {
        for (written, found, said, expected) in [
            (
                "_ar@1.2 ound@1.28 _the@1.44 _@1.6 ver@1.68 r@1.76 _{@1.96 period@2.04 }@2.12",
                ("Aveir", 1.51, 1.97),
                (1.6, 1.96),
                "around the Aveir {period}",
            ),
            (
                "_from@0.98 _a@1.06 _to@1.18 b@1.34 a@1.38 co@1.46 o@1.5 _by@1.7",
                ("Etobicoke", 1.11, 1.65),
                (1.06, 1.7),
                "from Etobicoke by",
            ),
            (
                "_The@0.22 _do@0.34 se@0.42 _of@0.5 _L@0.62 x@0.74 i@0.82 o@0.9 _was@1.02 _in@1.14",
                ("Leqvio", 0.65, 1.11),
                (0.62, 1.02),
                "The dose of Leqvio was in",
            ),
            (
                "_is@0.39 _p@0.93 en@1.01 et@1.13 an@1.25 ng@1.29 is@1.45 _see@1.61 _with@1.85",
                ("Penetanguishene", 0.9, 1.75),
                (0.93, 1.85),
                "is Penetanguishene with",
            ),
        ] {
            let alike = |_, at: Range<f32>| {
                1.0 - 4.0 * ((at.start - said.0).abs() + (at.end - said.1).abs())
            };
            assert_eq!(swapped_with(written, &[found], alike), expected);
        }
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
        // With what is stuck to it, but not what was said after it.
        for (rest, expected) in [
            ("]@0.9 am@1 _{@1.1 comma@1.2 }@1.3", "Zednik {comma}"),
            ("]@0.9 comma@1 _who@1.4", "Zednik comma who"),
        ] {
            let written = format!("_[@0.45 Med@0.5 ic@0.6 {rest}");
            assert_eq!(swapped(&written, &[("Zednik", 0.5, 0.98)]), expected);
        }
        // Cut off.
        assert_eq!(
            swapped(
                "_[@0.16 H@0.4 _to@0.88 d@0.96 a@1.04 _the@1.24",
                &[("Hosseinzadeh", 0.41, 1.25)]
            ),
            "Hosseinzadeh the"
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
                "_by@0.1 _zed@0.5 ni@0.7 '@0.85 s@0.87 .@0.9 _She@1.4",
                &[("Zednik", 0.5, 0.98)]
            ),
            "by Zednik's. She"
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
        let pieces = pieces(written);
        assert_eq!(swap(&pieces, &[], |_| true, |_, _| 0.0), pieces);
    }
}
