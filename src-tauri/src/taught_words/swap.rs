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
//! - Words that exist and lie in the place, or partly, go as far as that fits
//!   the time and the spelling best: "a tobacco" for "Etobicoke", but only
//!   "Aver" of "the Aver" for "Aveir". One that can turn the meaning round,
//!   such as "no", and a title only go if nearly all of it lies in the place.
//! - Dictated punctuation always stays, also when a garbled word ran into it:
//!   "[unintelligibleperiod}" gives "Zednik {period}".
//! - A full stop, comma or hyphen after the word stays on it, and so does an
//!   "'s". "Non-" and "-related" are words beside it.

use std::ops::Range;

use super::beside::{is_title, TITLES};
use crate::garbled_words::turns_meaning;
use crate::medical_format::token_value;

/// A piece of a word, as the model wrote it. Times are in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub starts_word: bool,
    pub start: f32,
    pub end: f32,
}

/// A taught word that was said, and the title that it goes in with, if any.
pub struct Said {
    pub spelling: String,
    /// The text that goes in, and when it was said.
    pub place: Piece,
    /// The model's pieces that can have been written for it.
    pub between: Range<usize>,
    /// Those that were, though they lie beside the place.
    pub strays: Vec<usize>,
}

/// A garbled word is cut where the model starts a word, if it does so this
/// close to the edge of the place.
const NEAR: f32 = 0.1;
/// If not, its pieces go from this long before the place to this long before
/// its end.
const BEFORE: f32 = 0.05;
/// What is left of it goes too if it is shorter than this and isn't a word.
const REST: f32 = 0.25;
/// How much of a word has to lie in the place: of a garbled one that is one
/// piece, of a word that exists, and of a title or one that can turn the
/// meaning round.
const SOME: f32 = 0.4;
const HALF: f32 = 0.5;
const MOST: f32 = 0.8;
/// How long before the place MedASR's tag for it may end.
const TAG_REACH: f32 = 0.5;
/// A letter that lasts no longer than this wasn't said by itself.
const NO_LETTER: f32 = 0.07;
/// They join words: "non-verbal", "mg/dL".
pub const HYPHENS: [char; 2] = ['-', '/'];
/// What can stand right after a word.
pub const MARKS: &str = ".,;:?!-/";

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

    /// How much of it was said between two times: 1 is all of it.
    fn share(&self, start: f32, end: f32) -> f32 {
        self.between(start, end) / (self.end - self.start)
    }
}

/// `pieces` with the words that were `said` in them. Those are in order and
/// don't overlap.
pub fn swap(pieces: &[Piece], said: &[Said], is_real: impl Fn(&str) -> bool) -> Vec<Piece> {
    let words = words(pieces, &is_real);
    // Which of `said` takes the place of each piece.
    let mut taken: Vec<Option<usize>> = vec![None; pieces.len()];
    for (n, word) in said.iter().enumerate() {
        let covered = Spot::new(pieces, &words, &word.place).covered(&word.spelling, &is_real);
        let covered = covered.into_iter().flatten();
        let covered = covered.filter(|piece| word.between.contains(piece));
        for piece in covered.chain(word.strays.iter().copied()) {
            taken[piece].get_or_insert(n);
        }
    }

    let mut text: Vec<Piece> = Vec::new();
    let put = |text: &mut Vec<Piece>, place: &Piece| {
        let joins = |last: &Piece| !last.starts_word && last.text.ends_with(HYPHENS);
        let starts_word = !text.last().is_some_and(joins);
        text.push(Piece {
            starts_word,
            ..place.clone()
        });
    };
    let mut waiting = said.iter().enumerate().peekable();
    for word in &words {
        let of_word = &pieces[word.pieces.clone()];
        // A place where the model wrote nothing.
        let unwritten = |(n, said): &(usize, &Said)| {
            let before = said.place.start < word.start && said.between.start <= word.pieces.start;
            before && !taken.contains(&Some(*n))
        };
        while let Some((_, said)) = waiting.next_if(unwritten) {
            put(&mut text, &said.place);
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
                    while let Some((_, said)) = waiting.next_if(|(n, _)| *n <= taker) {
                        put(&mut text, &said.place);
                    }
                }
                None if run.len() == all.len() => {
                    let last = text.last().map_or("", |last| &last.text);
                    // MedASR can have stuck it to a command: "{period}year-old".
                    let after_it = said.iter().any(|said| said.place.text == last)
                        && word.text.starts_with(char::is_alphanumeric);
                    let title = TITLES.contains(&&*word.text) && !last.ends_with(HYPHENS);
                    let first = text.len();
                    text.extend_from_slice(of_run);
                    text[first].starts_word |= after_it || title;
                }
                None => leave(&mut text, of_run),
            }
        }
    }
    for (_, said) in waiting {
        put(&mut text, &said.place);
    }
    text
}

/// Adds what is left of a word that was cut: "'s" and full stops on the word
/// before, the rest as a word of its own. Brackets alone go.
fn leave(text: &mut Vec<Piece>, rest: &[Piece]) {
    let all = joined(rest);
    let mut marks = all.as_str();
    if let Some(after) = marks.strip_prefix('\'') {
        marks = after.strip_prefix('s').unwrap_or(after);
    }
    let on_the_word = marks.chars().all(|c| MARKS.contains(c));
    if !all.is_empty() && (on_the_word || all.contains(char::is_alphanumeric)) {
        let first = text.len();
        text.extend_from_slice(rest);
        text[first].starts_word = !on_the_word;
    }
}

/// Groups pieces into words. Dictated punctuation is a word of its own, and
/// so are the parts of "non-verbal".
pub fn words(pieces: &[Piece], is_real: impl Fn(&str) -> bool) -> Vec<Word> {
    // MedASR sometimes leaves a bracket open: "{period There was {comma}".
    let closed = |open: usize| {
        let after = pieces.get(open + 1..).unwrap_or_default().iter();
        let mut after = after.take_while(|piece| !piece.text.starts_with('{'));
        pieces[open].text.contains('}') || after.any(|piece| piece.text.contains('}'))
    };
    // The pieces of each word, and whether it is dictated punctuation.
    let mut words: Vec<(Range<usize>, bool)> = Vec::new();
    let mut in_command = false;
    for (i, piece) in pieces.iter().enumerate() {
        let opens = piece.text.starts_with('{') && closed(i);
        // MedASR sometimes starts a word twice, as in "b Barostim", or runs
        // the start of a name into the word before: "Dr.a", "withoutK".
        let starts = |word: &Range<usize>| {
            let begun = joined(&pieces[word.clone()]);
            let letter = begun.chars().count() <= 1 && !matches!(&*begun, "a" | "A" | "I" | "i");
            let again = letter && piece.start - pieces[word.start].start < NO_LETTER;
            let name = |c: char| c.is_alphanumeric() || c == '[';
            let capital = piece.text.starts_with(char::is_uppercase);
            let lower = begun.len() > 1 && begun.chars().all(char::is_lowercase);
            piece.starts_word && !again
                || TITLES.contains(&&*begun) && piece.text.starts_with(name)
                || begun.ends_with(HYPHENS) && !begun.contains('[')
                || capital && lower && is_real(&begun)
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
        let start = pieces[of_word.start].start;
        Word {
            kind: match () {
                _ if *command => Kind::Command,
                _ if text.contains('[') && !heading => Kind::Tag,
                _ if real => Kind::Real,
                _ => Kind::Garbled,
            },
            text,
            start,
            end: pieces[of_word.end - 1].end.min(next).max(start + 0.01),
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

/// Where a taught word was said, among what the model wrote.
struct Spot<'a> {
    pieces: &'a [Piece],
    words: &'a [Word],
    start: f32,
    end: f32,
    /// When the pieces that the model wrote for it start.
    starts: Range<f32>,
}

impl<'a> Spot<'a> {
    fn new(pieces: &'a [Piece], words: &'a [Word], place: &Piece) -> Self {
        let near = |edge: f32| {
            let starts = words.iter().map(|word| word.start);
            let near = starts.filter(|start| (start - edge).abs() <= NEAR);
            let nearest = near.min_by(|a, b| (a - edge).abs().total_cmp(&(b - edge).abs()));
            nearest.unwrap_or(edge - BEFORE)
        };
        Self {
            pieces,
            words,
            start: place.start,
            end: place.end,
            starts: near(place.start)..near(place.end),
        }
    }

    /// The pieces that the model wrote for the taught word, of each word.
    fn covered(&self, spelling: &str, is_real: impl Fn(&str) -> bool) -> Vec<Range<usize>> {
        let words = self.words;
        let matters = |word: &Word| turns_meaning(&letters(&word.text)) || is_title(&word.text);
        let least = |word: &Word| match matters(word) {
            true => MOST,
            false => HALF,
        };
        let of_word = |n: usize| {
            let word = &words[n];
            let real = || word.share(self.start, self.end) >= least(word);
            match word.kind {
                Kind::Garbled => self.of_garbled(n, spelling, &is_real),
                Kind::Tag => self.of_tag(n),
                Kind::Real if real() => self.whole(n),
                _ => 0..0,
            }
        };
        let mut goes: Vec<Range<usize>> = (0..words.len()).map(of_word).collect();
        let there: Vec<usize> = (0..words.len()).filter(|&n| !goes[n].is_empty()).collect();
        // Garbled words and tags in the place were written for the word. Of
        // those that exist beside them, the ones go that fit best.
        let sure = |n: &&usize| words[**n].kind != Kind::Real;
        let runs = there
            .iter()
            .flat_map(|&first| there.iter().map(move |&last| first..last + 1));
        let runs = runs
            .filter(|run| !run.is_empty() && there.iter().filter(sure).all(|n| run.contains(n)));
        let fits = |run: &Range<usize>| self.fits(spelling, &goes, run.clone());
        let best = runs.max_by(|a, b| fits(a).total_cmp(&fits(b)));
        let best = best.unwrap_or(0..0);
        for (n, goes) in goes.iter_mut().enumerate() {
            if !best.contains(&n) {
                *goes = 0..0;
            } else if goes.start < goes.end && n + 1 < best.end {
                // "Dr. Bork" for "Dr. Borg", with its full stop.
                goes.end = words[n].pieces.end;
            }
        }
        goes
    }

    /// How well some words in a row fit the place and the spelling: a letter
    /// that is wrong counts as much as a letter's time outside the place.
    fn fits(&self, spelling: &str, goes: &[Range<usize>], run: Range<usize>) -> f32 {
        let real = self.words[run.clone()].iter();
        let real = real.filter(|word| word.kind == Kind::Real);
        let inside_not_outside = |word: &Word| {
            let inside = word.between(self.start, self.end);
            2.0 * inside - (word.end - word.start)
        };
        let time: f32 = real.map(inside_not_outside).sum();
        // A tag says nothing about how the word sounded.
        let sounds = |n: &usize| self.words[*n].kind != Kind::Tag;
        let written = run.filter(sounds);
        let written = written.map(|n| joined(&self.pieces[goes[n].clone()]));
        let (spelling, written) = (letters(spelling), letters(&written.collect::<String>()));
        let wrong = strsim::damerau_levenshtein(&spelling, &written);
        time / (self.end - self.start) - wrong as f32 / spelling.chars().count() as f32
    }

    fn whole(&self, word: usize) -> Range<usize> {
        bare(self.pieces, &self.words[word])
    }

    /// The first and last of some pieces that start in the place.
    fn within(&self, pieces: Range<usize>) -> Option<(usize, usize)> {
        let mut within = pieces.filter(|&i| self.starts.contains(&self.pieces[i].start));
        let first = within.next()?;
        Some((first, within.next_back().unwrap_or(first)))
    }

    /// What goes of a garbled word: the pieces in the place, and a short rest
    /// of it that means nothing or belongs to the spelling.
    fn of_garbled(
        &self,
        word: usize,
        spelling: &str,
        is_real: impl Fn(&str) -> bool,
    ) -> Range<usize> {
        let (all, word) = (self.whole(word), &self.words[word]);
        if all.len() == 1 {
            let some = word.share(self.start, self.end) >= SOME;
            return if some { all } else { 0..0 };
        }
        let Some((first, last)) = self.within(all.clone()) else {
            return 0..0;
        };
        let spelling = letters(spelling);
        let text = |rest: Range<usize>| joined(&self.pieces[rest]);
        let means_nothing = |rest: &str| !rest.starts_with('\'') && !is_real(rest);
        let (before, after) = (text(all.start..first), text(last + 1..all.end));
        let too_before = self.pieces[first].start - word.start < REST
            && (means_nothing(&before) || spelling.starts_with(&letters(&before)));
        let too_after = word.end - self.end < REST
            && (means_nothing(&after) || spelling.ends_with(&letters(&after)));
        let from = if too_before { all.start } else { first };
        from..if too_after { all.end } else { last + 1 }
    }

    /// What goes of a tag: all of it, if it was written for the word.
    fn of_tag(&self, tag: usize) -> Range<usize> {
        let (all, word) = (self.whole(tag), &self.words[tag]);
        let last_before = self.words.get(tag + 1).is_none_or(|next| match next.kind {
            Kind::Command => next.start >= self.end,
            _ => next.start >= self.starts.start,
        });
        let early =
            last_before && word.start < self.starts.end && word.end > self.starts.start - TAG_REACH;
        if !early && self.within(all.clone()).is_none() {
            return 0..0;
        }
        // "]e" is a piece of the tag, and "]period" was said after it.
        let said_after = |&i: &usize| {
            let start = self.pieces[i].start;
            let command = || token_value(&joined(&self.pieces[i..all.end])).is_some();
            start > self.end + NEAR || start >= self.end && command()
        };
        let glued = all.clone().find(|&i| self.pieces[i].start >= self.end);
        all.start..glued.filter(said_after).unwrap_or(all.end)
    }
}

/// Letters and digits only, in lower case.
pub fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// A word's pieces without an "'s", full stops, commas and hyphens at its end.
/// The full stop of "Dr." belongs to it.
pub fn bare(pieces: &[Piece], word: &Word) -> Range<usize> {
    if TITLES.contains(&&*word.text) {
        return word.pieces.clone();
    }
    let ends = |&i: &usize| {
        let rest = joined(&pieces[i..word.pieces.end]);
        let rest = rest.trim_end_matches(|c| MARKS.contains(c));
        matches!(rest, "" | "'s")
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
        let said = found.iter().map(|&(spelling, start, end)| Said {
            spelling: spelling.to_string(),
            place: Piece {
                text: spelling.to_string(),
                starts_word: true,
                start,
                end,
            },
            between: 0..usize::MAX,
            strays: Vec::new(),
        });
        let real = "5 a about affected around at be by check chest dose dr dra eg from i in is letter me mg \
                    name near no non noon of on patient plan princeless related saw se see she \
                    still the this today was who with";
        let is_real = |word: &str| {
            let letters: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            real.split(' ')
                .any(|real| real == letters.to_lowercase().as_str())
        };
        joined(&swap(&pieces(text), &said.collect::<Vec<_>>(), is_real))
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
        // MedASR left out the space before it.
        assert_eq!(
            swapped(
                "_is@0.36 _no@0.52 B@0.8 _such@0.96 _or@1.12 _pa@1.24 pe@1.36 _on@1.48",
                &[("Obicetrapib", 0.71, 1.43)]
            ),
            "is no Obicetrapib on"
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

    /// What MedASR wrote, and where the word was found.
    #[test]
    fn words_that_exist_stay_beside_it() {
        for (written, found, expected) in [
            (
                "_{@3 period@3.08 }@3.2 y@7.4 e@7.44 ar@7.52 -@7.6 old@7.68 _man@7.8",
                ("Oyelaran", 5.41, 6.39),
                "{period} Oyelaran year-old man",
            ),
            (
                "_name@0.4 _is@0.6 _Ch@0.8 ro@0.84 ke@0.96 hi@1.16 .@1.32",
                ("Chokichi", 0.59, 1.39),
                "name is Chokichi.",
            ),
            (
                "_letter@5.95 _from@6.2 _@6.36 ph@6.4 al@6.48 or@6.72",
                ("Falander", 6.21, 7.01),
                "letter from Falander",
            ),
            // It ran into the name.
            (
                "_with@5.04 un@5.24 low@5.28 _ho@5.48 se@5.56 _this@5.72",
                ("Vlahos", 5.19, 5.73),
                "with Vlahos this",
            ),
            // The name and it are one word.
            (
                "_F@13.76 ar@13.84 a@13.88 p@14 ul@14.08 se@14.16 -@14.24 re@14.32 l@14.4 \
                 ated@14.48 _in@14.72",
                ("Farapulse", 13.77, 14.31),
                "Farapulse-related in",
            ),
            (
                "_a@7.46 _no@7.54 n@7.62 -@7.7 A@7.94 tru@8.02 b@8.18 _patient@8.53",
                ("Attruby", 7.93, 8.49),
                "a non-Attruby patient",
            ),
            // These can turn the meaning round, so less than all of one in
            // the place isn't enough.
            (
                "_is@0.24 _on@0.36 _no@0.5 _today@1.4",
                ("Leqvio", 0.6, 1.2),
                "is on no Leqvio today",
            ),
            (
                "_Dr@0.1 .@0.18 _[@0.3 Med@0.42 ic@0.55 al@0.62 ]@0.7 _no@1.02 _chest@1.2",
                ("Zednik", 0.42, 1.14),
                "Dr. Zednik no chest",
            ),
            (
                "_on@0.1 _@0.98 5@1.02 _mg@1.2",
                ("Leqvio", 0.42, 1.14),
                "on Leqvio 5 mg",
            ),
        ] {
            assert_eq!(swapped(written, &[found]), expected);
        }
    }

    /// What MedASR wrote, and where the word was found.
    #[test]
    fn time_and_spelling_decide_on_words_that_exist() {
        for (written, found, expected) in [
            (
                "_ar@1.2 ound@1.28 _the@1.44 _@1.6 ver@1.68 r@1.76 _{@1.96 period@2.04 }@2.12",
                ("Aveir", 1.51, 1.97),
                "around the Aveir {period}",
            ),
            (
                "_from@0.98 _a@1.06 _to@1.18 b@1.34 a@1.38 co@1.46 o@1.5 _by@1.7",
                ("Etobicoke", 1.11, 1.65),
                "from Etobicoke by",
            ),
            (
                "_The@0.22 _do@0.34 se@0.42 _of@0.5 _L@0.62 x@0.74 i@0.82 o@0.9 _was@1.02 _in@1.14",
                ("Leqvio", 0.65, 1.11),
                "The dose of Leqvio was in",
            ),
            (
                "_by@0.1 _Dr@0.3 .@0.4 a@0.5 _today@1.2",
                ("Hryniewicz", 0.52, 1.15),
                "by Dr. Hryniewicz today",
            ),
            (
                "_is@0.39 _p@0.93 en@1.01 et@1.13 an@1.25 ng@1.29 is@1.45 _see@1.61 _with@1.85",
                ("Penetanguishene", 0.9, 1.75),
                "is Penetanguishene with",
            ),
            // What stands in a tag isn't what it sounded like.
            (
                "_[@9.4 M@9.48 ed@9.52 ic@9.56 M@9.64 er@9.72 _Ch@9.84 e@9.88 ck@9.96 _about@10.16",
                ("Marczak", 9.65, 10.05),
                "Marczak about",
            ),
            // "se" is a word too, but here it belongs to the name.
            (
                "_a@0.5 _F@0.7 ra@0.82 a@0.86 P@0.98 ul@1.06 se@1.14 _is@1.5",
                ("Farapulse", 0.69, 1.15),
                "a Farapulse is",
            ),
        ] {
            assert_eq!(swapped(written, &[found]), expected);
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
        // Not only if a word comes next.
        assert_eq!(
            swapped(
                "_[@4.16 ell@4.44 _{@5.24 period@5.32 }@5.44",
                &[("Kinoshita", 4.57, 5.21)]
            ),
            "Kinoshita {period}"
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
        // One that was left open isn't around all that follows.
        assert_eq!(
            swapped(
                "_{@0 period@0.1 _the@1.39 _B@1.55 ar@1.59 ra@1.67 st@1.83 e@1.87 m@1.95 \
                 _{@2.07 period@2.15 }@2.23",
                &[("Barostim", 1.57, 2.13)]
            ),
            "{period the Barostim {period}"
        );
    }

    #[test]
    fn the_rest_is_not_touched() {
        let written = "_[@0.1 PLAN@0.2 ]@0.4 _{@0.5 colon@0.6 }@0.7 _be@1 _still@1.2 .@1.5";
        let pieces = pieces(written);
        assert_eq!(swap(&pieces, &[], |_| true), pieces);
    }
}
