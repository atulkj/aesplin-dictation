//! Aesplin: words that the doctor taught by voice. They say a word, type how
//! it is spelled, and from then on it is typed that way whenever they say it.
//!
//! The models never learned most names. Where one is said they write
//! something that sounds a bit like it, or nothing. A taught word is found by
//! its sound instead, in both kinds of dictation:
//!
//! 1. `ear` runs the first part of MedASR on each piece of a dictation, up to
//!    where it describes sounds and hasn't yet decided on words.
//! 2. `sound_print` compares every stretch of that with the times the word
//!    was said while it was taught (`teach`, `lesson`).
//! 3. `decide` settles whether it was that word.
//! 4. `swap` puts the word in the place of what the model wrote, and `beside`
//!    sees to it that the words beside it are those that were said: none is
//!    lost, and none is written for the word's sound.
//!
//! - Until all formatting is done, the text holds a stand-in for the word: a
//!   letter of a script that has no capitals (`STAND_INS`). So nothing
//!   rewrites the spelling, and `spell_out` types it as it was taught.
//! - What is kept of a word is in `list`. The recordings aren't, and no word
//!   is logged.

mod beside;
mod decide;
mod ear;
mod lesson;
mod list;
mod sound_print;
mod swap;
pub mod teach;

use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result};
use log::{info, warn};
use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use tauri::{AppHandle, Manager};
use transcribe_cpp::{Token, Transcript};

use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::caret_context::ends_in_abbreviation;
use crate::dictation_modes::{model_for, DictationMode};
use crate::garbled_words::RealWords;
use crate::managers::model::ModelManager;
use crate::replacements::{capitalised, sentence_starts_at};
use crate::second_typist::Dictation;
use crate::settings::{get_settings, AppSettings};

use beside::{beside, worth_asking, Beside};
use decide::{ordinary, was_said, written_right, ENOUGH_FOR_TWO};
use ear::Ear;
use list::{taught_words, TaughtWord};
use sound_print::{Found, Heard};
use swap::{joined, swap, words, Piece, Said, Word, HYPHENS, MARKS};

/// The first word's stand-in; the others follow. These are Yi syllables,
/// which no model here writes.
const STAND_INS: char = '\u{A000}';
/// As many as there are stand-ins.
const MOST_WORDS: usize = 1000;

/// An "a" and the stand-in after it.
static ARTICLE: Lazy<Regex> = Lazy::new(|| {
    let last = stand_in(MOST_WORDS - 1);
    Regex::new(&format!(r"(?i)\ba ([{STAND_INS}-{last}])")).unwrap()
});

/// How much of MedASR the ear runs. Words taught with another number would
/// have to be taught again.
const BLOCKS: usize = 12;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// --- The ear --------------------------------------------------------------------

static EAR: Mutex<Option<Ear>> = Mutex::new(None);

/// Loads the ear in the background if there are taught words to listen for.
pub fn load(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if taught_words(&app).is_empty() {
            return;
        }
        if let Err(e) = ear(&app).map(drop) {
            warn!("Can't get ready to listen for taught words: {e:#}");
        }
    });
}

/// Takes it out of memory. Returns at once.
pub fn unload() {
    std::thread::spawn(|| *lock(&EAR) = None);
}

/// Self-test only: as after a new start.
pub fn selftest_start_over() {
    *lock(&EAR) = None;
    list::selftest_read_again();
}

/// Loads it, unless it is loaded.
fn ear(app: &AppHandle) -> Result<MutexGuard<'static, Option<Ear>>> {
    let mut ear = lock(&EAR);
    if ear.is_none() {
        let medasr = model_for(&get_settings(app), DictationMode::Medical);
        let path = app.state::<Arc<ModelManager>>().get_model_path(&medasr)?;
        *ear = Some(Ear::load(&path, BLOCKS)?);
    }
    Ok(ear)
}

fn hear(app: &AppHandle, audio: &[f32]) -> Result<Heard> {
    // It needs a second, as MedASR does.
    let mut audio = Cow::from(audio);
    if audio.len() < WHISPER_SAMPLE_RATE as usize {
        audio
            .to_mut()
            .resize(WHISPER_SAMPLE_RATE as usize * 5 / 4, 0.0);
    }
    let ear = ear(app)?;
    let ear = ear.as_ref().context("the ear was unloaded")?;
    Ok(Heard::new(&ear.listen(&audio)))
}

// --- In a dictation ---------------------------------------------------------------

/// The taught words, as they were when a dictation began.
pub struct Taught {
    words: Arc<Vec<TaughtWord>>,
    real: RealWords,
}

impl Taught {
    /// `None` while no word has been taught.
    pub fn begin(app: &AppHandle, settings: &AppSettings) -> Option<Arc<Self>> {
        let words = taught_words(app);
        if words.is_empty() {
            return None;
        }
        let own = settings.replacements.iter();
        let own = own.flat_map(|own| [&*own.from, &*own.to]);
        let spellings = words.iter().map(|word| &*word.text);
        Some(Arc::new(Self {
            real: RealWords::with(own.chain(spellings)),
            words,
        }))
    }

    /// The spellings, which are never garbled words.
    pub fn spellings(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(|word| &*word.text)
    }

    /// Puts a stand-in where a taught word is heard in `audio`, from which
    /// MedASR has just written `written`.
    pub fn write_in(
        &self,
        app: &AppHandle,
        written: &mut Transcript,
        audio: &[f32],
        mut second_typist: Option<&mut Dictation>,
    ) {
        let Some((heard, found)) = self.find(app, audio) else {
            return;
        };
        let sounds_right = sounds_right(&heard);
        if let Some(second_typist) = &mut second_typist {
            // Once without it, to see where it has to listen.
            let (mut first, mut places) = (written.clone(), Vec::new());
            self.put_in(
                &mut first,
                &found,
                &sounds_right,
                |place, worth_the_wait| {
                    places.extend(worth_the_wait.then_some(place.start..place.end));
                    None
                },
            );
            second_typist.listen(audio, &first, &places);
        }
        let said = self.put_in(written, &found, &sounds_right, |place, _| {
            let second_typist = second_typist.as_ref()?;
            let heard = second_typist.around(&(place.start..place.end), audio.len());
            heard.cloned()
        });
        info!("{said} taught words were said");
    }

    /// The same for Everyday Dictation, whose model is the second typist and
    /// hears all of a dictation at once. This listens while it writes, and
    /// what is returned then puts the words in.
    pub fn listen(
        self: &Arc<Self>,
        app: &AppHandle,
        audio: &[f32],
    ) -> impl FnOnce(&mut Transcript) {
        let (taught, app, audio) = (self.clone(), app.clone(), audio.to_vec());
        let listening = std::thread::spawn(move || taught.find(&app, &audio));
        let taught = self.clone();
        move |written| {
            let Some((heard, found)) = listening.join().ok().flatten() else {
                return;
            };
            let other = (!written.words.is_empty()).then(|| written.clone());
            let said = taught.put_in(written, &found, sounds_right(&heard), |_, _| other.clone());
            info!("{said} taught words were said");
        }
    }

    /// What the ear heard in `audio`, and where the words may have been said.
    fn find(&self, app: &AppHandle, audio: &[f32]) -> Option<(Heard, Vec<Found>)> {
        let started = Instant::now();
        let heard = hear(app, audio)
            .inspect_err(|e| warn!("Can't listen for taught words: {e:#}"))
            .ok()?;
        let words = self.words.iter().map(|word| (&*word.text, &*word.takes));
        let found = heard.find(&words.collect::<Vec<_>>(), ENOUGH_FOR_TWO);
        let seconds = audio.len() as f32 / WHISPER_SAMPLE_RATE as f32;
        let took = started.elapsed();
        info!("Listened for taught words in {seconds:.1} s of audio, in {took:.1?}");
        Some((heard, found))
    }

    /// Puts in what was found, where it is alike enough, and returns how many
    /// that were. `sounds_right` tells whether an ordinary word that was
    /// written there is what was said. `ask` gives what the second typist wrote
    /// around a place, if it has or that is worth the wait.
    fn put_in(
        &self,
        written: &mut Transcript,
        found: &[Found],
        sounds_right: impl Fn(&Word, &Found) -> Option<bool>,
        mut ask: impl FnMut(&Found, bool) -> Option<Transcript>,
    ) -> usize {
        let pieces = pieces(written);
        let letters = |text: &str| {
            text.replace("</s>", "")
                .split_whitespace()
                .collect::<String>()
        };
        if letters(&joined(&pieces)) != letters(&written.text) {
            // Nothing that was dictated may go missing.
            warn!("The model didn't say when it heard each word");
            return 0;
        }
        let is_real = |word: &str| !self.real.is_garbled(word);
        let typed = words(&pieces, is_real);
        // The Everyday Dictation model gives words, and is the second typist.
        let everyday = !written.words.is_empty();
        let mut said: Vec<Said> = Vec::new();
        for place in found {
            let word = &self.words[place.word].text;
            let mut answer = None;
            let mut heard = |worth_the_wait| {
                answer = answer.take().or_else(|| ask(place, worth_the_wait));
                Some(words(&self::pieces(answer.as_ref()?), is_real))
            };
            let ordinary = ordinary(&typed, place, &sounds_right);
            // Only in Medical Dictation are there two who can write the same.
            let first = if everyday { &[][..] } else { &typed };
            let right = written_right(&typed, place, word);
            let by_sound = || {
                let said = was_said(word, place, first, ordinary, || heard(true));
                said.then_some((place.start, place.end))
            };
            let Some((start, end)) = right.or_else(by_sound) else {
                continue;
            };
            let right = right.is_some();
            let heard = match everyday {
                true => None,
                false => heard(worth_asking(&pieces, &typed, &(start..end), word, right)),
            };
            let heard = heard.unwrap_or_default();
            let beside = beside(&pieces, &typed, &heard, start..end, word);
            let Beside { title, start, .. } = beside;
            let place = Piece {
                text: format!("{title}{}", stand_in(place.word)),
                starts_word: true,
                start,
                end,
            };
            let spelling = format!("{title}{word}");
            said.push(Said {
                spelling,
                place,
                between: beside.between,
                // Beside a word that it wrote itself there are none.
                strays: if right { Vec::new() } else { beside.strays },
            });
        }
        if !said.is_empty() {
            let pieces = swap(&pieces, &said, is_real);
            written.text = joined(&pieces);
            written.tokens = pieces.iter().flat_map(tokens).collect();
        }
        said.len()
    }

    /// Types the spelling in the place of each stand-in, with a capital where
    /// it starts a sentence (see `replacements`).
    pub fn spell_out(&self, text: &str) -> String {
        // MedASR writes "a" for how "Orillia" starts. Nobody says "a Orillia".
        let text = ARTICLE.replace_all(text, |found: &Captures| {
            let word = found[1].chars().next().and_then(stands_for);
            let word = word.and_then(|word| self.words.get(word));
            let an = word.is_some_and(|word| takes_an(&word.text));
            found[if an { 1 } else { 0 }].to_string()
        });
        let chars: Vec<char> = text.chars().collect();
        let mut spelled = String::with_capacity(text.len());
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            let word = stands_for(c).and_then(|word| self.words.get(word));
            let last = || spelled.split_whitespace().next_back().unwrap_or_default();
            match word.map(|word| beside::after(last(), &word.text)) {
                Some(word) if sentence_starts_at(&chars, i) && !ends_in_abbreviation(last()) => {
                    spelled.push_str(&capitalised(word));
                }
                Some(word) => spelled.push_str(word),
                None => spelled.push(c),
            }
            i += 1;
            let ends_with = |c| word.is_some_and(|word| word.text.to_lowercase().ends_with(c));
            if ends_with('s') && chars[i..].starts_with(&['\'', 's']) {
                // That was the end of the word: "Cardiomed's" for "CardioMEMS".
                i += 2;
            } else if ends_with('.') && chars.get(i) == Some(&'.') {
                // The sentence ends with "Jr.".
                i += 1;
            }
        }
        spelled
    }
}

/// Whether an ordinary word that a model wrote is what the ear heard there,
/// and not the taught word that it found. `None` if it can't tell.
fn sounds_right(heard: &Heard) -> impl Fn(&Word, &Found) -> Option<bool> + '_ {
    |word, found| {
        let text = word.text.trim_matches(|c| MARKS.contains(c));
        heard.says(text, &(word.start..word.end), found.sound)
    }
}

/// Whether "an" goes before it, by how it starts.
fn takes_an(word: &str) -> bool {
    let word = word.to_lowercase();
    let starts = |starts: &[&str]| starts.iter().any(|start| word.starts_with(start));
    starts(&["a", "e", "i", "o"]) && !starts(&["eu", "ew", "one", "once"])
}

fn stand_in(word: usize) -> char {
    char::from_u32(STAND_INS as u32 + word as u32).unwrap_or(STAND_INS)
}

fn stands_for(c: char) -> Option<usize> {
    let word = (c as usize).checked_sub(STAND_INS as usize)?;
    (word < MOST_WORDS).then_some(word)
}

/// Whether a word of the text is a taught one.
pub fn is_stand_in(word: &str) -> bool {
    word.contains(|c| stands_for(c).is_some())
}

/// What the model wrote, piece by piece.
fn pieces(written: &Transcript) -> Vec<Piece> {
    if written.tokens.is_empty() {
        return written.words.iter().flat_map(of_word).collect();
    }
    // MedASR's pieces of words.
    let tokens = written.tokens.iter().filter(|token| token.text != "</s>");
    let pieces = tokens.enumerate().map(|(i, token)| {
        // This character starts a word.
        let word = token.text.strip_prefix('\u{2581}');
        let start = seconds(token.t0_ms);
        Piece {
            text: word.unwrap_or(&token.text).to_string(),
            starts_word: i == 0 || word.is_some(),
            start,
            // It says when a piece starts, not how long it lasts.
            end: start + 0.2,
        }
    });
    pieces.collect()
}

/// The Everyday Dictation model gives whole words: "non-Kalam's," is "non",
/// "-", "Kalam", "'s" and ",". Their times go by their letters.
fn of_word(word: &transcribe_cpp::Word) -> Vec<Piece> {
    let (start, end) = (seconds(word.t0_ms), seconds(word.t1_ms));
    let text = word.text.trim();
    let letter = (end - start) / text.len().max(1) as f32;
    let mut pieces = Vec::new();
    let mut before = 0;
    for part in text.split_inclusive(HYPHENS) {
        let bare = part.trim_end_matches(|c| MARKS.contains(c));
        let name = bare.trim_end_matches("'s");
        for text in [name, &bare[name.len()..], &part[bare.len()..]] {
            if !text.is_empty() {
                pieces.push(Piece {
                    text: text.to_string(),
                    starts_word: pieces.is_empty(),
                    start: start + letter * before as f32,
                    end,
                });
            }
            before += text.len();
        }
    }
    pieces
}

fn seconds(ms: i64) -> f32 {
    ms as f32 / 1000.0
}

/// A title and the name after it are two words.
fn tokens(piece: &Piece) -> impl Iterator<Item = Token> + '_ {
    let ms = |seconds: f32| (seconds * 1000.0) as i64;
    piece.text.split(' ').enumerate().map(move |(i, text)| {
        let starts_word = piece.starts_word || i > 0;
        let start = if starts_word { "\u{2581}" } else { "" };
        Token {
            text: format!("{start}{text}"),
            t0_ms: ms(piece.start),
            t1_ms: ms(piece.end),
            ..Default::default()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garbled_words::fill_in;
    use crate::medical_format::format;

    fn taught(spellings: &[&str]) -> Taught {
        let words = spellings.iter().map(|text| TaughtWord {
            text: text.to_string(),
            takes: Vec::new(),
        });
        Taught {
            words: Arc::new(words.collect()),
            real: RealWords::with(spellings.iter().copied()),
        }
    }

    /// MedASR's pieces of words, one every 0.2 seconds.
    fn transcript(pieces: &[&str]) -> Transcript {
        let token = |(i, text): (usize, &&str)| Token {
            t0_ms: i as i64 * 200,
            text: text.to_string(),
            ..Default::default()
        };
        Transcript {
            text: pieces.concat().replace('\u{2581}', " "),
            tokens: pieces.iter().enumerate().map(token).collect(),
            ..Default::default()
        }
    }

    /// The Everyday Dictation model's words: "Dr.@0.1-0.4 Kalam,@0.42-0.9".
    fn whole_words(text: &str) -> Transcript {
        let word = |word: &str| {
            let (text, times) = word.split_once('@').unwrap();
            let (start, end) = times.split_once('-').unwrap();
            let ms = |seconds: &str| (seconds.parse::<f64>().unwrap() * 1000.0) as i64;
            transcribe_cpp::Word {
                text: text.to_string(),
                t0_ms: ms(start),
                t1_ms: ms(end),
                ..Default::default()
            }
        };
        let words: Vec<_> = text.split(' ').map(word).collect();
        let text: Vec<&str> = words.iter().map(|word| &*word.text).collect();
        Transcript {
            text: text.join(" "),
            words,
            ..Default::default()
        }
    }

    fn found(word: usize, start: f32, end: f32, alike: f32) -> Found {
        Found {
            word,
            start,
            end,
            sound: alike,
            alike,
        }
    }

    #[test]
    fn it_is_spelled_as_it_was_taught() {
        let taught = taught(&[
            "Zednik",
            "apixaban",
            "de la Cruz",
            "pH probe",
            "St. John's",
            "CardioMEMS",
            "Euflexxa",
            "Borg Jr.",
            "Dr. Borg",
        ]);
        for (raw, expected) in [
            (
                "{0} was seen {period} {0} is well {period}",
                "Zednik was seen. Zednik is well.",
            ),
            // A capital where a sentence starts, as for any word.
            (
                "{1} was held {period} {1} is back {period}",
                "Apixaban was held. Apixaban is back.",
            ),
            (
                "start {1} {comma} then {2} calls",
                "Start apixaban, then de la Cruz calls",
            ),
            (
                "{3} placed {period} {3} out",
                "pH probe placed. pH probe out",
            ),
            (
                "saw Dr. {2} {comma} not {7} {period}",
                "Saw Dr. de la Cruz, not Borg Jr.",
            ),
            (
                "[PLAN] {colon} see {4}'s {new paragraph} rest",
                "PLAN: see St. John's\n\nRest",
            ),
            // What MedASR wrote for its first or last sound isn't a word.
            (
                "[PLAN] {colon} a {1} dose {comma} a {5}'s report {comma} a {0}'s",
                "PLAN: Apixaban dose, a CardioMEMS report, a Zednik's",
            ),
            ("she had a {6} dose", "She had a Euflexxa dose"),
            // It was taught with its title, and the model wrote that or another.
            (
                "with {8} {period} Dr. {8} met Mrs. {8}",
                "With Dr. Borg. Dr. Borg met Mrs. Borg",
            ),
            (
                "to doctor {8} {comma} not that doctor {period} {8} is out",
                "To doctor Borg, not that doctor. Dr. Borg is out",
            ),
        ] {
            let raw = (0..9).fold(raw.to_string(), |raw, word| {
                raw.replace(&format!("{{{word}}}"), &stand_in(word).to_string())
            });
            assert_eq!(taught.spell_out(&format(&raw).text), expected);
        }
    }

    #[test]
    fn text_and_pieces_still_agree() {
        let taught = taught(&["Zednik"]);
        let mut written = transcript(&["▁saw", "▁zed", "ni", "▁{", "new", "▁para", "graph", "}"]);
        taught.put_in(
            &mut written,
            &[found(0, 0.2, 0.6, 0.9)],
            |_, _| Some(false),
            |_, _| None,
        );
        let word = stand_in(0);
        assert_eq!(written.text, format!("saw {word} {{new paragraph}}"));
        assert_eq!(joined(&pieces(&written)), written.text);
        assert_eq!(written.tokens[1].t0_ms, 200);
    }

    /// What the Everyday Dictation model wrote, and where a word was found.
    #[test]
    fn everyday_dictation_has_whole_words() {
        for (written, spelling, start, end, expected) in [
            (
                "Dr.@0.1-0.4 Kalam,@0.42-0.9 please@1-1.3 call.@1.32-1.7",
                "Zednik",
                0.4,
                0.92,
                "Dr. @, please call.",
            ),
            // The words beside it stay, even if a bit of them is in the place.
            (
                "results@13.3-13.72 to@13.73-13.85 Etobico@13.85-14.36 period.@14.36-14.87",
                "Etobicoke",
                13.81,
                14.43,
                "results to @ period.",
            ),
            // What was written for it goes, even if it starts early.
            (
                "adding@12.92-13.21 opacetropib@13.21-14.05 to@14.05-14.16",
                "Obicetrapib",
                13.39,
                13.97,
                "adding @ to",
            ),
            (
                "Dr.@0.91-1.26 Rizai@1.26-1.72 E@1.77-1.98 that@1.98-2.16",
                "Rezaei",
                1.25,
                1.93,
                "Dr. @ that",
            ),
            (
                "around@6.19-6.47 the@6.47-6.59 impeller.@6.59-6.95 Period.@6.95-7.52",
                "Impella",
                6.51,
                7.01,
                "around the @. Period.",
            ),
            (
                "around@1.13-1.5 the@1.5-1.6 Aver@1.6-1.9 period@1.9-2.46",
                "Aveir",
                1.51,
                1.95,
                "around the @ period",
            ),
            (
                "tolerating@0.52-1.02 Wayneua,@1.02-1.43 well,@1.43-1.61 period@1.61-2",
                "Wainua",
                1.01,
                1.59,
                "tolerating @, well, period",
            ),
            // The spelling tells that both words were written for it.
            (
                "The@0.28-0.38 ferro@0.38-0.66 pulse@0.66-0.98 device@0.98-1.38",
                "Farapulse",
                0.41,
                0.89,
                "The @ device",
            ),
            (
                "Dr.@0.73-1.06 Gabriel@1.06-1.44 Jesus@1.44-1.86 that@1.86-2.02",
                "Gebreyesus",
                1.05,
                1.69,
                "Dr. @ that",
            ),
            // The words beside it that are one with it stay too.
            (
                "a@7.46-7.54 non-Atruby@7.54-8.53 patient@8.53-8.9",
                "Attruby",
                7.93,
                8.49,
                "a non-@ patient",
            ),
            (
                "not@15.92-16.24 Olezarcin-related,@16.24-17.31 period@17.31-17.7",
                "Olezarsen",
                16.21,
                16.89,
                "not @-related, period",
            ),
            // Of the words that go, only the last leaves its marks.
            (
                "by@0.2-0.3 Dr.@0.3-0.6 Bork@0.6-1 today.@1-1.4",
                "Dr. Borg",
                0.33,
                0.98,
                "by Dr. @ today.",
            ),
            // Not the title of who comes next.
            (
                "saw@0.1-0.3 Dr.@0.3-0.6 Bork,@0.6-1 Dr.@1-1.3 Smith@1.3-1.7 today.@1.7-2",
                "Dr. Borg",
                0.33,
                1.02,
                "saw Dr. @, Dr. Smith today.",
            ),
            // It was said without its title.
            (
                "Her@0.2-0.4 daughter@0.4-0.8 Wijesinge@0.8-1.5 was@1.5-1.7",
                "Dr. Wijesinghe",
                0.45,
                1.45,
                "Her daughter @ was",
            ),
            // Two words ran into it, and one is a drug. So it stays to be seen.
            (
                "are@1.23-1.33 lecveoconalbiasoprolol@1.33-2.73",
                "Leqvio",
                1.31,
                1.81,
                "are @ lecveoconalbiasoprolol",
            ),
        ] {
            let mut written = whole_words(written);
            let found = [found(0, start, end, 0.9)];
            taught(&[spelling]).put_in(&mut written, &found, |_, _| Some(false), |_, _| None);
            assert_eq!(written.text.replace(stand_in(0), "@"), expected);
        }
    }

    /// What is typed where a name was said at `start` to `end`, with an @ for
    /// it. `written` is what MedASR wrote, with an underscore where a word
    /// starts, and `heard` what the second typist did.
    fn typed(written: &str, heard: &str, name: &str, start: f32, end: f32) -> String {
        let of_word = written.split(' ').map(|piece| {
            let (text, start) = piece.split_once('@').unwrap();
            (text.replace('_', "\u{2581}"), start.parse::<f64>().unwrap())
        });
        let (texts, starts): (Vec<String>, Vec<f64>) = of_word.unzip();
        let texts: Vec<&str> = texts.iter().map(|text| &**text).collect();
        let mut written = transcript(&texts);
        for (token, start) in written.tokens.iter_mut().zip(starts) {
            token.t0_ms = (start * 1000.0) as i64;
        }
        let found = [found(0, start, end, 0.9)];
        let ask = |_: &Found, _| Some(whole_words(heard));
        taught(&[name]).put_in(&mut written, &found, |_, _| Some(false), ask);
        assert_eq!(joined(&pieces(&written)).trim(), written.text.trim());
        written.text.replace(stand_in(0), "@")
    }

    #[test]
    fn the_words_before_it_are_there() {
        for (written, heard, name, start, end, expected) in [
            // MedASR ran the word before into it, or wrote that word for it.
            (
                "_a@0.8 d@0.84 d@0.96 ing@1 un@1.16 ig@1.36 ible@1.4 _to@1.76",
                "adding@0.88-1.14 Zepbound@1.14-1.66 to@1.82-1.93",
                "Zepbound",
                1.03,
                1.61,
                "adding @ to",
            ),
            (
                "_s@13 _are@13.28 D@13.52 on@13.8 _{@14.12 comma@14.2 }@14.28",
                "medications@12.52-13.3 are@13.35-13.45 Zephound,@13.45-14.08",
                "Zepbound",
                13.29,
                14.09,
                "s are @ {comma}",
            ),
            (
                "_around@5.72 _the@6 _the@6.12 ra@6.2 p@6.28 le@6.32 s@6.4 _{@6.48 period@6.56 }@6.68",
                "around@5.76-6.06 the@6.06-6.13 therapist@6.13-6.55 period.@6.55-6.85",
                "Farapulse",
                6.13,
                6.53,
                "around the @ {period}",
            ),
            (
                "_had@4.56 _A@4.72 S@4.96 el@5.2 in@5.28 _imp@5.6 l@5.68 ant@5.76 ed@5.88",
                "had@4.56-4.73 A-esplin@4.73-5.48 implanted@5.48-6.12",
                "Aesplin",
                4.93,
                5.43,
                "had @ implanted",
            ),
            (
                "_is@0.36 _no@0.52 b@0.8 _such@0.96 _or@1.12 _pa@1.24 pe@1.36 _on@1.48",
                "is@0.41-0.54 no@0.55-0.76 Obi@0.76-0.95 Sucher@0.95-1.27 paper@1.27-1.56 on@1.56-1.66",
                "Obicetrapib",
                0.71,
                1.43,
                "is no @ on",
            ),
            // It wrote nothing for a title, or ran that into the word before.
            (
                "_sent@7.84 _to@8.08 _{@9.24 period@9.32 }@9.4",
                "sent@7.92-8.14 to@8.14-8.23 Dr.@8.23-8.61 Eisenberg@8.61-9.24 period.@9.25-9.77",
                "Aizenberg",
                8.61,
                9.17,
                "sent to Dr. @ {period}",
            ),
            (
                "_up@10.8 _with@10.92 D@11.04 .@11.16 _[@11.2 un@11.28 in@11.36 ]@11.64 _repeat@12.08",
                "up@10.87-10.97 with@10.97-11.11 Dr.@11.11-11.43 Ramanathan@11.43-11.98 and@11.99-12.1",
                "Ramanathan",
                11.41,
                11.95,
                "up with Dr. @ repeat",
            ),
            // It took it for other words, or for the end of a command.
            (
                "_{@8.24 period@8.32 }@8.4 _This@9.28 _is@9.44 _to@9.6 v@9.72 on@9.8 _denies@9.96",
                "Period.@8.26-8.67 Mrs.@9.32-9.59 Siobhan@9.59-10 denies@10-10.42",
                "Siobhan",
                9.59,
                9.95,
                "{period} Mrs. @ denies",
            ),
            (
                "_patient@1.44 _to@1.92 _do@2.08 _for@3.2",
                "patient@1.41-1.95 to@1.99-2.08 Dr.@2.08-2.46 Tevaraja@2.46-3.19 for@3.19-3.41",
                "Thevarajah",
                2.49,
                3.09,
                "patient to Dr. @ for",
            ),
            (
                "_{@4.32 period@4.4 }@4.52 s@6.08 .@6.16 _[@6.2 un@6.28 in@6.36 ]@6.64 _denies@6.92",
                "period.@4.33-4.87 Mrs.@6.07-6.35 Adebayo@6.35-6.91 denies@6.91-7.32",
                "Adebayo",
                6.31,
                6.85,
                "{period} Mrs. @ denies",
            ),
            (
                "_said@5 _Mr@5.2 .@5.32 _Art@6.52 hur@6.68",
                "said@4.98-5.21 Mr.@5.21-5.53 Irwin.@5.53-5.92 Arthur@6.53-6.86",
                "Irwine",
                5.41,
                5.83,
                "said Mr. @ Arthur",
            ),
            // Not these, which can turn the meaning round.
            (
                "_has@0.5 _no@0.7 _[@0.9 Med@1 ic@1.1 _today@1.9",
                "has@0.5-0.75 Dr.@0.85-1.15 Adebaye@1.15-1.8 today.@1.8-2.2",
                "Adebayo",
                1.15,
                1.75,
                "has no Dr. @ today",
            ),
            (
                "_has@0.5 _no@0.9 _today@1.9",
                "has@0.5-0.75 Dr.@0.85-1.15 Adebaye@1.15-1.8 today.@1.8-2.2",
                "Adebayo",
                1.15,
                1.75,
                "has no Dr. @ today",
            ),
            (
                "_This@0.2 _is@0.5 n@0.62 '@0.66 t@0.7 _[@0.95 Med@1.05 ic@1.15 _patient@2",
                "This@0.2-0.5 is@0.5-0.75 Dr.@0.75-1.05 Adebayo's@1.05-1.8 patient@2-2.5",
                "Adebayo",
                1.05,
                1.7,
                "This isn't Dr. @ patient",
            ),
            // It wrote one, the name was taught with it, or it is someone
            // else's.
            (
                "_with@0.8 _doctor@0.96 _y@1.33 il@1.5 _that@1.76",
                "with@0.82-0.98 Dr.@0.98-1.34 Yildirin@1.34-1.81 that@1.82-1.94",
                "Yildirim",
                1.33,
                1.73,
                "with doctor @ that",
            ),
            (
                "_by@0.2 _Dr@0.3 .@0.4 _Bork@0.6 _today@1",
                "by@0.2-0.3 Dr.@0.3-0.6 Bork@0.6-1 today.@1-1.4",
                "Dr. Borg",
                0.33,
                0.98,
                "by Dr. @ today",
            ),
            (
                "_by@0.2 _Mr@0.3 .@0.4 _Bork@0.6 _today@1",
                "by@0.2-0.3 Mr.@0.3-0.6 Bork@0.6-1 today.@1-1.4",
                "Dr. Borg",
                0.33,
                0.98,
                "by Mr. @ today",
            ),
            (
                "_up@0.48 _with@0.6 D@0.72 r@0.8 .@0.84 _[@0.88 un@0.92 in@1 _and@1.76",
                "up@0.47-0.6 with@0.6-0.75 Dr.@0.75-1 Abdulrahman@1-1.75 and@1.76-1.9",
                "Dr. Abdelrahman",
                0.77,
                1.73,
                "up with Dr. @ and",
            ),
            (
                "_{@8.24 period@8.32 }@8.4 _This@9.28 _is@9.44 _to@9.6 v@9.72 on@9.8 _denies@9.96",
                "Period.@8.26-8.67 Mrs.@9.32-9.59 Siobhan@9.59-10 denies@10-10.42",
                "Dr. Siobhan",
                9.35,
                9.95,
                "{period} Mrs. @ denies",
            ),
            (
                "_from@0.2 _[@0.5 Med@0.6 ic@0.7 ]@0.8 _on@1.9 _le@2.2 k@2.3 _today@2.9",
                "from@0.2-0.4 Dr.@0.4-0.7 Smith@0.7-1.2 on@2-2.2 Lekvio@2.2-2.8 today.@2.9-3.3",
                "Leqvio",
                2.18,
                2.75,
                "from [Medic] on @ today",
            ),
        ] {
            assert_eq!(typed(written, heard, name, start, end), expected);
        }
    }

    #[test]
    fn what_was_written_for_its_sound_goes() {
        for (written, heard, name, start, end, expected) in [
            // Words that exist, for how it starts or ends.
            (
                "_b@0.44 ro@0.52 ther@0.6 _and@0.72 _a@0.8 g@0.92 ar@1 age@1.2 an@1.32 _c@1.6 ar@1.68",
                "brother@0.45-0.77 Nagarajan@0.77-1.59 carries@1.63-2",
                "Nagarajan",
                0.73,
                1.49,
                "brother @ car",
            ),
            (
                "_b@0.4 ro@0.48 ther@0.56 '@0.64 s@0.72 _G@0.8 er@0.88 s@0.96 ke@1.04 i@1.08 _the@1.6",
                "brother@0.43-0.83 Zgurski@0.83-1.24 carries@1.24-1.63 the@1.63-1.73",
                "Zgurski",
                0.73,
                1.25,
                "brother @ the",
            ),
            (
                "_b@0.36 ro@0.4 ther@0.48 _and@0.56 _[@0.6 _w@0.68 e@0.76 _who@0.84 _c@1 ar@1.04 ri@1.12 es@1.16",
                "brother@0.4-0.64 Nwasu@0.64-1 carries@1-1.31 the@1.31-1.38",
                "Nwosu",
                0.59,
                0.97,
                "brother @ carries",
            ),
            // A number, if the second typist wrote only a name.
            (
                "_his@13.44 _@13.6 1@13.68 0@13.72 -@13.84 9@13.88 _to@14.12 ge@14.24 ther@14.36",
                "his@13.49-13.66 tendine@13.66-14.17 together,@14.17-14.49",
                "Tendyne",
                13.67,
                14.13,
                "his @ together",
            ),
            (
                "_the@9.24 _@9.32 1@9.4 0@9.44 d@9.6 in@9.64 e@9.72 ,@9.8 _the@9.88 _le@10 a@10.04",
                "the@9.29-9.38 tendine,@9.38-9.91 the@9.91-10 leak@10-10.3",
                "Tendyne",
                9.39,
                9.83,
                "the @, the lea",
            ),
        ] {
            assert_eq!(typed(written, heard, name, start, end), expected);
        }
    }

    #[test]
    fn what_was_said_beside_it_stays() {
        for (written, heard, name, start, end, expected) in [
            // Both heard it, also as the start of another word.
            (
                "_[@0.4 ell@0.6 ig@0.68 g@0.76 or@0.84 ic@1 _and@1.16 _I@1.24 _a@1.32 g@1.4 re@1.48",
                "Gzegorczyk@0.6-1.23 and@1.23-1.32 I@1.32-1.42 agreed@1.42-1.66",
                "Grzegorczyk",
                0.57,
                1.21,
                "@ and I agre",
            ),
            (
                "_in@0.88 v@1 ol@1.04 ve@1.12 _pa@1.24 t@1.32 i@1.4 ent@1.44 _did@1.8 _not@1.96",
                "in@0.91-1.02 Barb@1.02-1.26 Cajun@1.26-1.72 did@1.84-1.97 not@1.97-2.17",
                "Bobcaygeon",
                0.99,
                1.65,
                "in @ did not",
            ),
            // The second typist ran it into the name.
            (
                "_the@15.08 _T@15.2 ri@15.24 ic@15.32 li@15.36 p@15.4 _the@15.48 _le@15.52 a@15.6",
                "the@15.13-15.2 trichlithe@15.2-15.58 leak@15.58-15.76",
                "TriClip",
                15.17,
                15.53,
                "the @ the lea",
            ),
            (
                "_no@6.44 _A@6.56 v@6.68 a@6.72 ir@6.76 _in@6.88 _place@7.08",
                "no@6.46-6.64 Avarin@6.64-7.04 place,@7.04-7.29",
                "Aveir",
                6.61,
                6.89,
                "no @ in place",
            ),
            // MedASR stuck it to what it wrote for the name.
            (
                "_by@11.8 .@12.08 _[@12.12 un@12.16 in@12.24 t@12.28 ell@12.32 ig@12.4 ible@12.44 ]@12.52 comma@12.84 _who@13.12",
                "by@11.86-12.01 Dr.@12.01-12.35 Yildreem,@12.35-12.77 who@13.13-13.27",
                "Yildirim",
                12.37,
                12.81,
                "by. Dr. @ comma who",
            ),
            (
                "_of@5 _o@5.16 b@5.2 b@5.24 y@5.36 '@5.4 s@5.44 _let@5.48 ter@5.6",
                "of@5.07-5.2 Wabby's@5.2-5.52 letter@5.52-5.83",
                "Wabi",
                5.09,
                5.45,
                "of @'s letter",
            ),
            // A title is one, also before a name that it wasn't for.
            (
                "_with@0.68 _@0.76 D@0.84 r@0.92 .@0.96 _[@1.04 M@1.08 ed@1.12 ic@1.2 ro@1.32 al@1.52 _about@2.04",
                "with@0.76-0.94 Dr.@0.94-1.28 Sherbakov@1.28-1.98 about@1.98-2.23",
                "Achterberg",
                0.89,
                1.29,
                "with Dr. @ about",
            ),
            // It was said twice.
            (
                "_he@0.1 _had@0.24 _had@0.44 _zep@0.64 bound@0.8 _be@1.12 fore@1.2",
                "he@0.12-0.25 had@0.25-0.45 had@0.45-0.63 Zephound@0.63-1.1 before@1.13-1.5",
                "Zepbound",
                0.61,
                1.09,
                "he had had @ before",
            ),
            // A number stays, unless the second typist wrote a name there.
            (
                "_in@14.4 _@14.52 1@14.6 0@14.68 _day@14.84 s@14.96 _and@15.24",
                "in@14.45-14.59 10@14.59-14.86 days@14.86-15.23 and@15.32-15.43",
                "Tendyne",
                14.55,
                14.89,
                " in 10 days and",
            ),
            (
                "_in@14.4 _@14.52 1@14.6 0@14.68 _day@14.84 s@14.96 _and@15.24",
                "in@14.45-14.59 ten@14.59-14.86 days@14.86-15.23 and@15.32-15.43",
                "Tendyne",
                14.55,
                14.89,
                " in 10 days and",
            ),
        ] {
            assert_eq!(typed(written, heard, name, start, end), expected);
        }
    }

    #[test]
    fn words_without_a_time_do_not_go_missing() {
        // The model said when it heard two of the three.
        let mut written = transcript(&["▁saw", "▁zedni"]);
        written.text = "saw zedni today".to_string();
        let found = [found(0, 0.2, 0.4, 0.9)];
        taught(&["Zednik"]).put_in(&mut written, &found, |_, _| Some(false), |_, _| None);
        assert_eq!(written.text, "saw zedni today");
    }

    #[test]
    fn the_second_typist_leaves_it_alone() {
        let filled = |typed: &str, heard: &str| {
            let typed = typed.replace('@', &stand_in(0).to_string());
            let mut words: Vec<String> = typed.split(' ').map(str::to_string).collect();
            fill_in(&mut words, heard, &RealWords::with([]), |_| true);
            words.join(" ").replace(stand_in(0), "@")
        };
        assert_eq!(
            filled("saw @ in clinc today", "Saw Color in clinic today."),
            "saw @ in clinic today"
        );
        assert_eq!(
            filled("saw @ clinc today", "Saw a color clinic today."),
            "saw @ clinc today"
        );
        assert_eq!(filled("saw @ today", "Saw color today."), "saw @ today");
    }
}
