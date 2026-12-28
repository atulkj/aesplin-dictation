//! Aesplin: finds a taught word in a recording by its sound.
//!
//! `ear` gives 512 numbers for every 40 ms. This file turns a stretch of
//! them into a sound print: 128 numbers that are close together for the same
//! word and far apart for different ones, however fast it was said and
//! whether it was said alone or in a sentence. What makes them so was learned
//! from 73,000 words that 38 people read out (LibriSpeech): a word that one
//! of them said twice should give two prints that are alike, and everything
//! else that they said should not. It is in `sound_print.bin`.
//!
//! - A word is cut into 8 equal parts, so its length hardly matters.
//! - To find a word, the print of every stretch of about its length is
//!   compared with the prints of the times it was taught.
//! - A stretch that also sounds like an ordinary word counts for less. That
//!   tells more than how alike it is, which noise lowers for every word. So
//!   does any stretch if the taught word itself sounds much like ordinary
//!   ones. The prints of the 6,000 words in `ordinary_words.txt` are in
//!   `ordinary_words.bin`.
//! - The best stretches are then laid over the taught ones frame by frame,
//!   to get their exact start and end.

use std::ops::Range;

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

use super::ear::Ear;

/// Numbers in a print.
const PRINT: usize = 128;
/// Numbers kept of each frame.
const AXES: usize = 64;
/// Parts that a word is cut into.
const PARTS: usize = 8;

/// Seconds a frame lasts, and the middle of the first one.
const FRAME: f32 = 0.04;
const FIRST: f32 = 0.0725;

/// Lengths that are tried, in frames: each about a tenth longer.
const LENGTHS: [usize; 27] = [
    5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60,
    66, 73,
];
/// How many frames are searched at a time. The prints of a long recording
/// would take up too much memory.
const AT_A_TIME: usize = 1000;
/// How much shorter and longer than it was taught a word may be said.
const SHORTER: f32 = 0.5;
const LONGER: f32 = 1.3;
/// Two finds this far over each other are of the same sound, so only the
/// better one counts.
const SAME_PLACE: f32 = 0.35;
/// How much of its likeness to an ordinary word is taken off a find, and of
/// the taught word's own to the ordinary words that are `MOST_LIKE` it, as far
/// as that is more than `USUAL`.
const ORDINARY: f32 = 0.4;
const MOST_LIKE: usize = 20;
const USUAL: f32 = 0.43;
/// How alike a place is to an ordinary word that was said there. With noise it
/// is less, but still this much `MORE_ALIKE` than it is to the taught word.
const SURE: f32 = 0.85;
const MORE_ALIKE: f32 = 0.1;
/// What is taken off a find each time the word was taught twice as often as
/// `USUALLY`. With more takes, something else is sooner like one of them.
const MORE_TAKES: f32 = 0.04;
const USUALLY: f32 = 4.0;

/// What was learned. All of it is `f32`s, one after the other.
struct Learned {
    /// 512 numbers of a frame become `AXES`.
    middle: Vec<f32>,
    axes: Vec<f32>,
    /// All parts of a word become a print.
    print_middle: Vec<f32>,
    print: Vec<f32>,
    /// Whether a frame is speech.
    speech: Vec<f32>,
    speech_at_zero: f32,
    /// From where speech starts and stops in a frame's numbers to where a
    /// word does.
    starts_later: f32,
    stops_later: f32,
    ordinary_words: Vec<&'static str>,
    /// Their prints: the first number of each, then the second of each, and
    /// so on.
    ordinary: Vec<f32>,
}

static LEARNED: Lazy<Learned> = Lazy::new(|| {
    let bytes = include_bytes!("sound_print.bin");
    let numbers = bytes.as_chunks().0.iter();
    let mut numbers = numbers.map(|four| f32::from_le_bytes(*four));
    let mut next = |n: usize| -> Vec<f32> { numbers.by_ref().take(n).collect() };
    Learned {
        middle: next(Ear::WIDTH),
        axes: next(Ear::WIDTH * AXES),
        print_middle: next(PRINT),
        print: next(PARTS * AXES * PRINT),
        speech: next(AXES),
        speech_at_zero: next(1)[0],
        starts_later: next(1)[0],
        stops_later: next(1)[0],
        ordinary_words: include_str!("ordinary_words.txt").lines().collect(),
        ordinary: include_bytes!("ordinary_words.bin")
            .iter()
            .map(|&byte| f32::from(byte as i8) / 256.0)
            .collect(),
    }
});

/// What `ear` heard, as `AXES` numbers a frame.
pub struct Heard {
    frames: Vec<[f32; AXES]>,
}

/// One time that a word was said while it was taught.
#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "Kept", into = "Kept")]
pub struct Take {
    kept: Kept,
    /// The word's frames, each of length 1.
    frames: Vec<[f32; AXES]>,
    print: [f32; PRINT],
}

/// What is stored of a take. The rest is worked out from it.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    /// The word's frames, in hundredths.
    frames: Vec<i16>,
    /// Where the word lies in them, in seconds.
    start: f32,
    end: f32,
}

impl Take {
    /// How alike it is to another: 1 is the same, 0 is nothing alike.
    pub fn alike(&self, other: &Take) -> f32 {
        dot(&self.print, &other.print)
    }

    /// How alike it is to others, as a place in a dictation is.
    pub fn alike_to(&self, others: &[Take]) -> f32 {
        alike(&self.print, others)
    }
}

impl TryFrom<Kept> for Take {
    type Error = &'static str;

    /// Fails only on a file that something else wrote.
    fn try_from(kept: Kept) -> Result<Self, Self::Error> {
        if kept.frames.len() < AXES {
            return Err("a taught word has no sound");
        }
        let frames = kept.frames.as_chunks::<AXES>().0.iter();
        let heard = Heard {
            frames: frames
                .map(|frame| frame.map(|value| f32::from(value) / 100.0))
                .collect(),
        };
        let word = heard.frame_at(kept.start)..=heard.frame_at(kept.end);
        Ok(Self {
            frames: heard.frames[word].iter().map(unit).collect(),
            print: heard.print(&(kept.start..kept.end)),
            kept,
        })
    }
}

impl From<Take> for Kept {
    fn from(take: Take) -> Self {
        take.kept
    }
}

/// Where a word was found, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Which of the words that were looked for.
    pub word: usize,
    pub start: f32,
    pub end: f32,
    /// How alike it sounds to the times it was taught: 1 is the same, 0 is
    /// nothing alike.
    pub sound: f32,
    /// That, less a part of how alike it is to an ordinary word.
    pub alike: f32,
}

impl Heard {
    /// `heard` is what `Ear::listen` gave.
    pub fn new(heard: &[f32]) -> Self {
        let learned = &*LEARNED;
        let axes = learned.axes.as_chunks::<AXES>().0;
        let frames = heard.as_chunks::<{ Ear::WIDTH }>().0.iter().map(|frame| {
            let mut out = [0.0; AXES];
            for ((value, middle), row) in frame.iter().zip(&learned.middle).zip(axes) {
                add(&mut out, row, value - middle);
            }
            out
        });
        Self {
            frames: frames.collect(),
        }
    }

    /// The stretches of speech, in seconds. A pause of fewer than `pause`
    /// frames doesn't end one. At `level` 0 a frame is as likely speech as
    /// not; the higher it is, the surer it has to be.
    pub fn speech(&self, level: f32, pause: usize) -> Vec<Range<f32>> {
        let learned = &*LEARNED;
        let raw: Vec<f32> = self
            .frames
            .iter()
            .map(|frame| dot(frame, &learned.speech) + learned.speech_at_zero - level)
            .collect();
        // Over 0 is speech. Smoothed, so that one frame doesn't decide.
        let last = raw.len().saturating_sub(1);
        let smooth =
            |i: usize| (raw[i.saturating_sub(1)] + 2.0 * raw[i] + raw[(i + 1).min(last)]) / 4.0;
        let smooth: Vec<f32> = (0..raw.len()).map(smooth).collect();
        let speech: Vec<usize> = (0..raw.len()).filter(|&i| smooth[i] > 0.0).collect();

        // Where the line between two frames crosses 0.
        let crossing = |i: usize| i as f32 + smooth[i] / (smooth[i] - smooth[i + 1]);
        let seconds = |frame: f32| frame * FRAME + FIRST;
        let stretch = |frames: &[usize]| {
            let (first, end) = (frames[0], frames[frames.len() - 1]);
            let start = if first == 0 { 0.0 } else { crossing(first - 1) };
            let stop = if end == last {
                end as f32
            } else {
                crossing(end)
            };
            seconds(start) + learned.starts_later..seconds(stop) + learned.stops_later
        };
        let stretches = speech.chunk_by(|a, b| b - a <= pause);
        stretches.map(stretch).collect()
    }

    /// The word said at `place`, to look for later.
    pub fn take(&self, place: &Range<f32>) -> Option<Take> {
        if self.frames.is_empty() {
            return None;
        }
        let first = self.frame_at(place.start - FRAME);
        let last = self.frame_at(place.end + FRAME);
        let frames = self.frames[first..=last].iter().flatten();
        let earlier = first as f32 * FRAME;
        let kept = Kept {
            frames: frames.map(|value| (value * 100.0).round() as i16).collect(),
            start: place.start - earlier,
            end: place.end - earlier,
        };
        Take::try_from(kept).ok()
    }

    /// The print of the word said at `place`.
    fn print(&self, place: &Range<f32>) -> [f32; PRINT] {
        let mut print = [0.0; PRINT];
        for part in 0..PARTS {
            let at = place.start + (part as f32 + 0.5) * (place.end - place.start) / PARTS as f32;
            add_part(&mut print, part, &self.at(at));
        }
        finished(print)
    }

    /// The frame nearest to a time.
    fn frame_at(&self, seconds: f32) -> usize {
        let frame = ((seconds - FIRST) / FRAME).round().max(0.0) as usize;
        frame.min(self.frames.len() - 1)
    }

    /// The numbers at a time between two frames.
    fn at(&self, seconds: f32) -> [f32; AXES] {
        let last = self.frames.len() - 1;
        let frame = ((seconds - FIRST) / FRAME).clamp(0.0, last as f32);
        let before = (frame as usize).min(last.saturating_sub(1));
        let part = frame - before as f32;
        let (a, b) = (&self.frames[before], &self.frames[(before + 1).min(last)]);
        std::array::from_fn(|i| a[i] * (1.0 - part) + b[i] * part)
    }

    /// Where the words were said. `words` holds how each is spelled and the
    /// times it was taught. Only the most alike word is given for a place.
    pub fn find(&self, words: &[(&str, &[Take])], enough: f32) -> Vec<Found> {
        let mut found: Vec<Found> = Vec::new();
        for from in (0..self.frames.len()).step_by(AT_A_TIME) {
            let windows = self.windows(from);
            for (word, (_, takes)) in words.iter().enumerate() {
                found.extend(places(&windows, word, takes, enough));
            }
        }
        let mut found = most_alike(found);
        for place in &mut found {
            let (spelling, takes) = words[place.word];
            let print = self.print(&(place.start..place.end));
            let itself = ordinary(&mean(takes), spelling, MOST_LIKE) - USUAL;
            place.alike -= ORDINARY * (ordinary(&print, spelling, 1) + itself);
            place.alike -= MORE_TAKES * (takes.len() as f32 / USUALLY).max(1.0).log2();
            self.finer(place, takes);
        }
        found.retain(|place| place.alike >= enough);
        // Two can turn out to be of the same sound only now.
        let mut found = most_alike(found);
        found.sort_by(|a, b| a.start.total_cmp(&b.start));
        found
    }

    /// Whether an ordinary word was said at about this place, and not a taught
    /// one with this `sound`. `None` if the word isn't in `ordinary_words.txt`:
    /// then the ear can't tell.
    pub fn says(&self, word: &str, place: &Range<f32>, sound: f32) -> Option<bool> {
        let enough = SURE.min(sound + MORE_ALIKE);
        let words = &LEARNED.ordinary_words;
        let mut all = words.iter();
        let word = all.position(|other| other.eq_ignore_ascii_case(word))?;
        let print = LEARNED.ordinary.iter().skip(word).step_by(words.len());
        let print: Vec<f32> = print.copied().collect();
        Some(self.near(place).any(|other| dot(&other, &print) >= enough))
    }

    /// The prints of all places that start and end at about these times. The
    /// models don't tell exactly when they heard a word.
    fn near(&self, place: &Range<f32>) -> impl Iterator<Item = [f32; PRINT]> + '_ {
        let near = |time: f32| (-3..=3).map(move |frames| time + frames as f32 * FRAME);
        let (starts, ends) = (near(place.start), near(place.end));
        let places = starts.flat_map(move |start| ends.clone().map(move |end| start..end));
        places
            .filter(|place| place.end - place.start > 2.0 * FRAME && !self.frames.is_empty())
            .map(|place| self.print(&place))
    }

    /// The print of every stretch: one of each length from every frame on, for
    /// `AT_A_TIME` frames.
    fn windows(&self, from: usize) -> Vec<Window> {
        // What each frame adds to a print as each part of a word.
        let parts: Vec<[[f32; PRINT]; PARTS]> = self.frames[from..]
            .iter()
            .take(AT_A_TIME + LENGTHS[LENGTHS.len() - 1])
            .map(|frame| {
                std::array::from_fn(|part| {
                    let mut print = [0.0; PRINT];
                    add_part(&mut print, part, frame);
                    print
                })
            })
            .collect();
        let count = parts.len();
        let mut windows = Vec::new();
        for first in 0..count.min(AT_A_TIME) {
            for length in LENGTHS {
                if first + length > count + 1 {
                    break;
                }
                let mut print = [0.0; PRINT];
                for part in 0..PARTS {
                    let at = first as f32 + (part as f32 + 0.5) * length as f32 / PARTS as f32;
                    let at = (at - 0.5).clamp(0.0, count as f32 - 1.001);
                    let before = at as usize;
                    add(&mut print, &parts[before][part], 1.0 - at.fract());
                    add(&mut print, &parts[before + 1][part], at.fract());
                }
                windows.push(Window {
                    first: from + first,
                    length,
                    print: finished(print),
                });
            }
        }
        windows
    }

    /// Lays the taught times over the frames around a place, stretched where
    /// needed, to see where the word starts and ends.
    fn finer(&self, place: &mut Found, takes: &[Take]) {
        const AROUND: f32 = 0.3;
        let first = self.frame_at(place.start - AROUND);
        let last = self.frame_at(place.end + AROUND);
        let here: Vec<[f32; AXES]> = self.frames[first..=last].iter().map(unit).collect();
        let edges = takes.iter().map(|take| overlay(&take.frames, &here));
        let (mut starts, mut ends): (Vec<usize>, Vec<usize>) = edges.unzip();
        let seconds = |frame: f32| (first as f32 + frame) * FRAME + FIRST;
        place.start = seconds(middle(&mut starts) - 0.5);
        place.end = seconds(middle(&mut ends) + 0.5);
    }
}

/// A stretch of a recording, in frames.
struct Window {
    first: usize,
    length: usize,
    print: [f32; PRINT],
}

impl Window {
    fn start(&self) -> f32 {
        (self.first as f32 - 0.5) * FRAME + FIRST
    }

    fn end(&self) -> f32 {
        self.start() + self.length as f32 * FRAME
    }
}

/// How alike a print is to the times a word was taught: the mean of the two
/// most alike, so that one odd take doesn't decide.
fn alike(print: &[f32; PRINT], takes: &[Take]) -> f32 {
    let (mut best, mut second) = (f32::MIN, f32::MIN);
    for take in takes {
        let alike = dot(print, &take.print);
        if alike > best {
            (best, second) = (alike, best);
        } else {
            second = second.max(alike);
        }
    }
    if takes.len() < 2 {
        best
    } else {
        (best + second) / 2.0
    }
}

/// The middle of the times that a word was taught.
fn mean(takes: &[Take]) -> [f32; PRINT] {
    let mut mean = [0.0; PRINT];
    for take in takes {
        add(&mut mean, &take.print, 1.0 / takes.len() as f32);
    }
    mean
}

/// How alike a print is to the `count` ordinary words that are most like it.
/// The taught word can be on that list itself, as "Eliquis" is, and then
/// doesn't count.
fn ordinary(print: &[f32; PRINT], spelling: &str, count: usize) -> f32 {
    let mut alike = vec![0.0; LEARNED.ordinary_words.len()];
    for (&value, words) in print.iter().zip(LEARNED.ordinary.chunks(alike.len())) {
        add(&mut alike, words, value);
    }
    let words = alike.iter().zip(&LEARNED.ordinary_words);
    let others = words.filter(|(_, word)| !word.eq_ignore_ascii_case(spelling));
    let mut others: Vec<f32> = others.map(|(&alike, _)| alike).collect();
    others.select_nth_unstable_by(count - 1, |a, b| b.total_cmp(a));
    others[..count].iter().sum::<f32>() / count as f32
}

/// The places that sound like one word, the most alike first.
fn places(windows: &[Window], word: usize, takes: &[Take], enough: f32) -> Vec<Found> {
    let lengths = takes.iter().map(|take| take.frames.len() as f32);
    let shortest = lengths.clone().fold(f32::MAX, f32::min) * SHORTER;
    let longest = lengths.fold(0.0, f32::max) * LONGER;
    let found = windows
        .iter()
        .filter(|window| (shortest..=longest).contains(&(window.length as f32)))
        .map(|window| {
            let alike = alike(&window.print, takes);
            Found {
                word,
                start: window.start(),
                end: window.end(),
                sound: alike,
                alike,
            }
        })
        .filter(|place| place.alike >= enough);
    most_alike(found.collect())
}

/// The places without those that lie over a better one. The best is first.
fn most_alike(mut found: Vec<Found>) -> Vec<Found> {
    found.sort_by(|a, b| b.alike.total_cmp(&a.alike));
    let mut best: Vec<Found> = Vec::new();
    for place in found {
        if !best.iter().any(|other| same_place(other, &place)) {
            best.push(place);
        }
    }
    best
}

fn same_place(a: &Found, b: &Found) -> bool {
    let over = a.end.min(b.end) - a.start.max(b.start);
    over > SAME_PLACE * (a.end - a.start).min(b.end - b.start)
}

/// The first and last frame of `here` that `take` lies over best, when it may
/// be stretched and squeezed (dynamic time warping).
fn overlay(take: &[[f32; AXES]], here: &[[f32; AXES]]) -> (usize, usize) {
    /// The best way to lie the take so far over the frames up to here.
    #[derive(Clone, Copy)]
    struct Way {
        cost: f32,
        steps: f32,
        first: usize,
    }
    impl Way {
        fn then(self, cost: f32, steps: f32) -> Self {
            Self {
                cost: self.cost + cost * steps,
                steps: self.steps + steps,
                first: self.first,
            }
        }
        fn mean(&self) -> f32 {
            self.cost / self.steps
        }
    }

    let mut ways: Vec<Way> = Vec::new();
    for (row, frame) in take.iter().enumerate() {
        let before = std::mem::take(&mut ways);
        for (column, other) in here.iter().enumerate() {
            let cost = 1.0 - dot(frame, other);
            let mut way = match row {
                0 => Way {
                    cost,
                    steps: 1.0,
                    first: column,
                },
                _ => before[column].then(cost, 1.0),
            };
            if row > 0 && column > 0 {
                for other in [
                    before[column - 1].then(cost, 2.0),
                    ways[column - 1].then(cost, 1.0),
                ] {
                    if other.mean() < way.mean() {
                        way = other;
                    }
                }
            }
            ways.push(way);
        }
    }
    let last = (0..ways.len()).min_by(|&a, &b| ways[a].mean().total_cmp(&ways[b].mean()));
    last.map_or((0, 0), |last| (ways[last].first, last))
}

fn middle(values: &mut [usize]) -> f32 {
    values.sort_unstable();
    let half = values.len() / 2;
    if values.len() % 2 == 1 {
        values[half] as f32
    } else {
        (values[half - 1] + values[half]) as f32 / 2.0
    }
}

/// `to += from * times`
fn add(to: &mut [f32], from: &[f32], times: f32) {
    for (to, from) in to.iter_mut().zip(from) {
        *to += from * times;
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn unit<const N: usize>(from: &[f32; N]) -> [f32; N] {
    let length = dot(from, from).sqrt().max(1e-9);
    from.map(|value| value / length)
}

/// Adds what one part of a word says to a print.
fn add_part(print: &mut [f32; PRINT], part: usize, frame: &[f32; AXES]) {
    let rows = &LEARNED.print[part * AXES * PRINT..][..AXES * PRINT];
    for (&value, row) in frame.iter().zip(rows.as_chunks::<PRINT>().0) {
        add(print, row, value);
    }
}

fn finished(mut print: [f32; PRINT]) -> [f32; PRINT] {
    add(&mut print, &LEARNED.print_middle, -1.0);
    unit(&print)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Sounds that change from frame to frame as speech does, the same for
    /// the same `seed`.
    fn sound(seed: u32, frames: usize) -> Vec<[f32; AXES]> {
        let mut state = seed.wrapping_mul(0x9E37_79B9) | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 - 0.5) * 4.0
        };
        // A new sound every 4 frames, and a straight line between them.
        let sounds: Vec<[f32; AXES]> = (0..frames / 4 + 2)
            .map(|_| std::array::from_fn(|_| next()))
            .collect();
        let frame = |i: usize| {
            let (sound, part) = (i / 4, (i % 4) as f32 / 4.0);
            std::array::from_fn(|k| sounds[sound][k] * (1.0 - part) + sounds[sound + 1][k] * part)
        };
        (0..frames).map(frame).collect()
    }

    /// Said slower or faster.
    fn stretched(sound: &[[f32; AXES]], frames: usize) -> Vec<[f32; AXES]> {
        let heard = Heard {
            frames: sound.to_vec(),
        };
        let step = sound.len() as f32 / frames as f32;
        let frame = |i: usize| heard.at((i as f32 + 0.5) * step * FRAME - FRAME / 2.0 + FIRST);
        (0..frames).map(frame).collect()
    }

    /// From the start of its first frame to the end of its last.
    fn seconds(frames: Range<usize>) -> Range<f32> {
        let edge = |frame: usize| (frame as f32 - 0.5) * FRAME + FIRST;
        edge(frames.start)..edge(frames.end)
    }

    /// Words of (seed, frames), one after the other. Seed 0 is silence.
    pub fn recording(words: &[(u32, usize)]) -> Heard {
        let speech = &LEARNED.speech;
        let said = |&(seed, frames): &(u32, usize)| {
            let wanted = if seed == 0 { -3.0 } else { 3.0 };
            let mut said = sound(seed, frames);
            for frame in &mut said {
                let off = wanted - LEARNED.speech_at_zero - dot(frame, speech);
                add(frame, speech, off / dot(speech, speech));
            }
            said
        };
        Heard {
            frames: words.iter().flat_map(said).collect(),
        }
    }

    fn taught(sound: &[[f32; AXES]]) -> Take {
        let frames = [&self::sound(99, 10), sound, &self::sound(98, 10)].concat();
        let place = seconds(10..10 + sound.len());
        Heard { frames }.take(&place).unwrap()
    }

    #[test]
    fn a_word_is_found_where_it_was_said() {
        let (one, other) = (sound(1, 16), sound(2, 14));
        let words = [
            vec![taught(&one), taught(&stretched(&one, 19))],
            vec![taught(&other)],
        ];
        let words: Vec<_> = words.iter().map(|takes| ("", takes.as_slice())).collect();
        // The first word, faster, between other sounds.
        let frames = [sound(3, 40), stretched(&one, 13), sound(4, 40)].concat();
        let found = Heard { frames }.find(&words, 0.5);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].word, 0);
        let place = seconds(40..53);
        assert!((found[0].start - place.start).abs() < 0.05, "{found:?}");
        assert!((found[0].end - place.end).abs() < 0.05, "{found:?}");
        // Neither of them.
        let frames = sound(5, 120);
        assert_eq!(Heard { frames }.find(&words, 0.5), []);
        // In a long recording, where one search ends and the next starts.
        let frames = [sound(3, AT_A_TIME - 6), one.clone(), sound(4, 40)].concat();
        let found = Heard { frames }.find(&words, 0.5);
        assert_eq!(found.len(), 1, "{found:?}");
        let place = seconds(AT_A_TIME - 6..AT_A_TIME + 10);
        assert!((found[0].start - place.start).abs() < 0.05, "{found:?}");
        assert!((found[0].end - place.end).abs() < 0.05, "{found:?}");
        // Too short for any word, and nothing at all.
        assert_eq!(
            Heard {
                frames: sound(6, 3)
            }
            .find(&words, 0.5),
            []
        );
        assert_eq!(Heard { frames: vec![] }.find(&words, 0.5), []);
    }

    #[test]
    fn a_word_is_known_when_its_times_are_a_bit_off() {
        let word = sound(1, 16);
        let frames = [sound(3, 20), word, sound(4, 20)].concat();
        let (heard, place) = (Heard { frames }, seconds(20..36));
        let print = heard.print(&place);
        let known = |place: Range<f32>| heard.near(&place).any(|other| dot(&other, &print) > 0.99);
        assert!(known(place.start - 0.1..place.end + 0.1));
        assert!(!known(place.start - 0.6..place.end - 0.6));
        // Nothing was heard, or not a word that has a print.
        let nothing = Heard { frames: vec![] };
        assert_eq!(nothing.says("strange", &place, 0.0), Some(false));
        assert_eq!(heard.says("Zednik", &place, 0.0), None);
    }

    #[test]
    fn with_noise_an_ordinary_word_is_more_alike_than_the_taught_one() {
        let frames = [sound(3, 20), sound(1, 16), sound(4, 20)].concat();
        let (heard, place) = (Heard { frames }, seconds(20..36));
        let words = &LEARNED.ordinary_words;
        let print: Vec<f32> = LEARNED
            .ordinary
            .iter()
            .step_by(words.len())
            .copied()
            .collect();
        let alike = heard.near(&place).map(|other| dot(&other, &print));
        let alike = alike.fold(0.0, f32::max);
        assert!(alike < SURE);
        let says = |taught| heard.says(words[0], &place, taught);
        assert_eq!(says(alike - MORE_ALIKE - 0.01), Some(true));
        assert_eq!(says(alike - MORE_ALIKE + 0.01), Some(false));
    }

    #[test]
    fn an_ordinary_word_is_known() {
        let words = &LEARNED.ordinary_words;
        assert_eq!(LEARNED.ordinary.len(), words.len() * PRINT);
        for word in [0, words.len() / 2, words.len() - 1] {
            let numbers = LEARNED.ordinary.iter().skip(word).step_by(words.len());
            let mut numbers = numbers.copied();
            let print = std::array::from_fn(|_| numbers.next().unwrap());
            assert!(ordinary(&print, "Zednik", 1) > 0.99);
            assert!(ordinary(&print, "Zednik", 20) < 0.95);
            assert!(ordinary(&print, &words[word].to_uppercase(), 1) < 0.95);
        }
    }

    #[test]
    fn a_short_pause_does_not_end_speech() {
        let heard = recording(&[(0, 20), (1, 10), (0, 5), (2, 10), (0, 30), (3, 8), (0, 20)]);
        let speech = heard.speech(0.0, 10);
        assert_eq!(speech.len(), 2, "{speech:?}");
        assert!(
            (speech[0].end - speech[0].start - 1.0).abs() < 0.2,
            "{speech:?}"
        );
        assert_eq!(heard.speech(0.0, 2).len(), 3);
        assert_eq!(heard.speech(9.0, 10), []);
        assert_eq!(recording(&[(0, 40)]).speech(0.0, 10), []);
    }

    #[test]
    fn a_take_is_the_same_once_stored() {
        let take = taught(&sound(1, 16));
        let stored = serde_json::to_string(&take).unwrap();
        let read: Take = serde_json::from_str(&stored).unwrap();
        assert!(read.alike(&take) > 0.9999);
        assert_eq!(read.frames, take.frames);
        assert!(serde_json::from_str::<Take>(r#"{"frames":[],"start":0,"end":1}"#).is_err());
    }
}
