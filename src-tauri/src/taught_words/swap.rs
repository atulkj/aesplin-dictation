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
//! - A word that exists goes if most of it lies in the place. If a part of it
//!   does, it goes if the place sounds more like the taught word with it than
//!   without: "a tobacco" for "Etobicoke", but only "verr" of "the verr" for
//!   "Aveir".
//! - The Everyday Dictation model says exactly when each word starts and ends,
//!   and doesn't run words together. So its words go whole, and the sound
//!   doesn't need to decide.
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
/// How much of a word that exists has to lie in the place, for it to go: of
/// one of MedASR's.
const MOST: f32 = 0.8;
/// Of one of the Everyday Dictation model's, and of a garbled one.
const MOST_IN_EVERYDAY: f32 = 0.75;
const SOME_IN_EVERYDAY: f32 = 0.4;
/// If less of the word before the place does, it goes when this is lower than
/// how much more alike the place is with it than without, plus half its share
/// that lies in the place. The same for the word after it. (Learned from 318
/// words that were said beside a taught one, and 71 that were written for it.)
const WITH_THE_LAST: f32 = 0.0;
const WITH_THE_NEXT: f32 = 0.45;
/// How long before the place MedASR's tag for it may end.
const TAG_REACH: f32 = 0.5;
/// A letter that lasts no longer than this wasn't said by itself.
const NO_LETTER: f32 = 0.07;
/// MedASR sometimes runs the start of a name into them: "Dr.a".
const TITLES: [&str; 4] = ["Dr.", "Mr.", "Mrs.", "Ms."];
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

    /// How much of it was said between two times: 1 is all of it.
    fn share(&self, start: f32, end: f32) -> f32 {
        self.between(start, end) / (self.end - self.start)
    }
}

/// `pieces` with the `found` words in them. Those are in order and don't
/// overlap. `alike` says how much a stretch sounds like one of them. It is
/// `None` if the pieces are whole words.
pub fn swap(
    pieces: &[Piece],
    found: &[Piece],
    is_real: impl Fn(&str) -> bool,
    alike: Option<&dyn Fn(usize, Range<f32>) -> f32>,
) -> Vec<Piece> {
    let words = words(pieces, &is_real);
    // Which of `found` takes the place of each piece.
    let mut taken: Vec<Option<usize>> = vec![None; pieces.len()];
    for (n, place) in found.iter().enumerate() {
        let spot = Spot::new(pieces, &words, place);
        let covered = match alike {
            Some(alike) => spot.covered(&is_real, |stretch| alike(n, stretch)),
            None => spot.covered_words(),
        };
        for piece in covered.into_iter().flatten() {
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
        // MedASR sometimes starts a word twice: "b Barostim".
        let starts = |word: &Range<usize>| {
            let begun = joined(&pieces[word.clone()]);
            let letter = begun.chars().count() <= 1 && !matches!(&*begun, "a" | "I" | "i");
            let again = letter && piece.start - pieces[word.start].start < NO_LETTER;
            let name = |c: char| c.is_alphanumeric() || c == '[';
            piece.starts_word && !again || TITLES.contains(&&*begun) && piece.text.starts_with(name)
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
        let start = place.start;
        // A command is never part of the word.
        let mut commands = words.iter().filter(|word| word.kind == Kind::Command);
        let command = commands.find(|word| word.start > start + NEAR);
        let end = command.map_or(place.end, |word| word.start.min(place.end));
        let near = |edge: f32| {
            let starts = words.iter().map(|word| word.start);
            let near = starts.filter(|start| (start - edge).abs() <= NEAR);
            near.min_by(|a, b| (a - edge).abs().total_cmp(&(b - edge).abs()))
        };
        let starts = near(start).unwrap_or(start - BEFORE)..near(end).unwrap_or(end - BEFORE_END);
        Self {
            pieces,
            words,
            start,
            end,
            starts,
        }
    }

    /// The pieces that MedASR wrote for the taught word.
    fn covered(
        &self,
        is_real: impl Fn(&str) -> bool,
        alike: impl Fn(Range<f32>) -> f32,
    ) -> Vec<Range<usize>> {
        let (words, start, end) = (self.words, self.start, self.end);
        let mut goes: Vec<Range<usize>> = (0..words.len())
            .map(|n| match words[n].kind {
                Kind::Garbled => self.of_garbled(n, &is_real),
                Kind::Tag => self.of_tag(n),
                Kind::Real if words[n].share(start, end) >= MOST => self.whole(n),
                _ => 0..0,
            })
            .collect();

        // Words that exist and lie in the place in part.
        let some = |goes: &Range<usize>| !goes.is_empty();
        let Some((first, last)) = goes.iter().position(some).zip(goes.iter().rposition(some))
        else {
            return self.half_in();
        };
        let partly = |&n: &usize| words[n].kind == Kind::Real && words[n].between(start, end) > 0.0;
        for n in (first..last).filter(partly) {
            goes[n] = self.whole(n);
        }
        for n in (0..first).rev().take_while(partly) {
            let word = &words[n];
            let more = alike(word.start..end) - alike(word.end..end);
            if more + word.share(start, end) / 2.0 <= WITH_THE_LAST {
                break;
            }
            goes[n] = self.whole(n);
        }
        for n in (last + 1..words.len()).take_while(partly) {
            let word = &words[n];
            let more = alike(start..word.end) - alike(start..word.start);
            if more + word.share(start, end) / 2.0 <= WITH_THE_NEXT {
                break;
            }
            goes[n] = self.whole(n);
        }
        goes
    }

    /// The words that the Everyday Dictation model wrote for the taught word.
    fn covered_words(&self) -> Vec<Range<usize>> {
        let share = |n: usize| self.words[n].share(self.start, self.end);
        let goes = |&n: &usize| match self.words[n].kind {
            Kind::Command => false,
            Kind::Real => share(n) >= MOST_IN_EVERYDAY,
            Kind::Garbled | Kind::Tag => share(n) >= SOME_IN_EVERYDAY,
        };
        let goes = (0..self.words.len()).filter(goes);
        let goes: Vec<Range<usize>> = goes.map(|n| self.whole(n)).collect();
        if goes.is_empty() {
            return self.half_in();
        }
        goes
    }

    /// The words that exist and lie in the place by half: what was written
    /// for the taught word if nothing else was.
    fn half_in(&self) -> Vec<Range<usize>> {
        let half =
            |word: &&Word| word.kind == Kind::Real && word.share(self.start, self.end) >= 0.5;
        let half = self.words.iter().filter(half);
        half.map(|word| bare(self.pieces, word)).collect()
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
    /// of it that means nothing.
    fn of_garbled(&self, word: usize, is_real: impl Fn(&str) -> bool) -> Range<usize> {
        let all = self.whole(word);
        let Some((first, last)) = self.within(all.clone()) else {
            // MedASR can write it early.
            let early = self.words[word].share(self.start, self.end) >= 0.5;
            return if early { all } else { 0..0 };
        };
        let means_nothing = |rest: Range<usize>, seconds: f32| {
            let text = joined(&self.pieces[rest]);
            seconds < REST && !text.starts_with(['\'', '\u{2019}']) && !is_real(&text)
        };
        let word = &self.words[word];
        let before = self.pieces[first].start - word.start;
        let from = match means_nothing(all.start..first, before) {
            true => all.start,
            false => first,
        };
        match means_nothing(last + 1..all.end, word.end - self.end) {
            true => from..all.end,
            false => from..last + 1,
        }
    }

    /// What goes of a tag: all of it, if it was written for the word.
    fn of_tag(&self, tag: usize) -> Range<usize> {
        let (all, word) = (self.whole(tag), &self.words[tag]);
        let last_before = self
            .words
            .get(tag + 1)
            .is_none_or(|next| next.kind != Kind::Command && next.start >= self.starts.start);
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

/// A word's pieces without an "'s" and full stops and commas at its end.
pub fn bare(pieces: &[Piece], word: &Word) -> Range<usize> {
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
        swapped_in(&pieces(text), found, Some(&alike))
    }

    fn swapped_in(
        pieces: &[Piece],
        found: &[(&str, f32, f32)],
        alike: Option<&dyn Fn(usize, Range<f32>) -> f32>,
    ) -> String {
        let found = found.iter().map(|&(text, start, end)| Piece {
            text: text.to_string(),
            starts_word: true,
            start,
            end,
        });
        let real = "a affected around at be by dose dr dra eg from i in is me near noon of plan \
                    princeless saw see she still the today was who with";
        let is_real = |word: &str| {
            let letters: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            real.split(' ')
                .any(|real| real == letters.to_lowercase().as_str())
        };
        let found: Vec<Piece> = found.collect();
        joined(&swap(pieces, &found, is_real, alike))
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
                "_by@0.1 _Dr@0.3 .@0.4 a@0.5 _today@1.2",
                ("Hryniewicz", 0.52, 1.15),
                (0.5, 1.2),
                "by Dr. Hryniewicz today",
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
        assert_eq!(swap(&pieces, &[], |_| true, None), pieces);
    }
}
