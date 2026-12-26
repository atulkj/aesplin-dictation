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
//! 3. `decide` settles whether it was that word, also by what the models
//!    wrote there.
//! 4. `swap` puts the word in the place of what the model wrote.
//!
//! - Until all formatting is done, the text holds a stand-in for the word: a
//!   letter of a script that has no capitals (`STAND_INS`). So nothing
//!   rewrites the spelling, and `spell_out` types it as it was taught.
//! - `taught_words.json` keeps the spelling, and numbers for how the word
//!   sounded each time. The recordings aren't kept. No word is logged.

mod decide;
mod ear;
mod lesson;
mod sound_print;
mod swap;
pub mod teach;

use std::borrow::Cow;
use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result};
use log::{info, warn};
use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use transcribe_cpp::{Token, Transcript};

use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::caret_context::ends_in_abbreviation;
use crate::dictation_modes::{model_for, DictationMode};
use crate::garbled_words::RealWords;
use crate::managers::model::ModelManager;
use crate::portable::resolve_app_data;
use crate::replacements::{capitalised, sentence_starts_at};
use crate::second_typist::Dictation;
use crate::settings::{get_settings, AppSettings};

use decide::{was_said, written_right, ENOUGH_FOR_TWO};
use ear::Ear;
use sound_print::{Found, Heard, Take};
use swap::{joined, swap, words, Piece, HYPHENS, MARKS};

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

#[derive(Clone, Serialize, Deserialize)]
struct TaughtWord {
    text: String,
    takes: Vec<Take>,
}

// --- The list -----------------------------------------------------------------

/// Read from the disk once.
static WORDS: Mutex<Option<Arc<Vec<TaughtWord>>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn file(app: &AppHandle) -> Result<PathBuf> {
    Ok(resolve_app_data(app, "taught_words.json")?)
}

fn taught_words(app: &AppHandle) -> Arc<Vec<TaughtWord>> {
    let read = || -> Result<Vec<TaughtWord>> {
        let file = file(app)?;
        if !file.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_slice(&fs::read(file)?)?)
    };
    let words = || match read() {
        Ok(words) => Arc::new(words),
        Err(e) => {
            warn!("The taught words can't be read: {e:#}");
            Arc::default()
        }
    };
    lock(&WORDS).get_or_insert_with(words).clone()
}

/// Changes the list, on the disk first.
fn change(app: &AppHandle, change: impl FnOnce(&mut Vec<TaughtWord>)) -> Result<()> {
    let mut words = taught_words(app).to_vec();
    change(&mut words);
    let file = file(app)?;
    let partial = file.with_extension("json.partial");
    fs::write(&partial, serde_json::to_vec(&words)?).context("writing the taught words")?;
    fs::rename(&partial, &file).context("saving the taught words")?;
    *lock(&WORDS) = Some(Arc::new(words));
    Ok(())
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
    /// the model has just written `written`.
    pub fn write_in(
        &self,
        app: &AppHandle,
        written: &mut Transcript,
        audio: &[f32],
        mut second_typist: Option<&mut Dictation>,
    ) {
        let started = Instant::now();
        let heard = match hear(app, audio) {
            Ok(heard) => heard,
            Err(e) => {
                warn!("Can't listen for taught words: {e:#}");
                return;
            }
        };
        let takes: Vec<&[Take]> = self.words.iter().map(|word| &*word.takes).collect();
        let found = heard.find(&takes, ENOUGH_FOR_TWO);
        // The Everyday Dictation model is the second typist, and gives words.
        let everyday = (!written.words.is_empty()).then(|| written.clone());
        let took = started.elapsed();
        let ask = |place: Range<f32>| match &mut second_typist {
            Some(typist) => typist.around(audio, place),
            None => everyday.clone(),
        };
        let count = self.put_in(written, found, ask);
        let seconds = audio.len() as f32 / WHISPER_SAMPLE_RATE as f32;
        info!("Heard {count} taught words in {seconds:.1} s of audio, in {took:.1?}");
    }

    /// Puts in what was found, where it is alike enough. Returns how many.
    /// `ask` gives what the second typist wrote around a place.
    fn put_in(
        &self,
        written: &mut Transcript,
        mut found: Vec<Found>,
        mut ask: impl FnMut(Range<f32>) -> Option<Transcript>,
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
        let all = words(&pieces, is_real);
        found.retain_mut(|place| {
            let spelling = &self.words[place.word].text;
            if let Some(exactly) = written_right(&all, place, spelling) {
                (place.start, place.end) = exactly;
                return true;
            }
            was_said(spelling, &pieces, &all, place, &self.real, || {
                let other = ask(place.start..place.end)?;
                Some(words(&self::pieces(&other), is_real))
            })
        });
        if !found.is_empty() {
            let stand_ins = found.iter().map(|place| {
                let stand_in = Piece {
                    text: stand_in(place.word).to_string(),
                    starts_word: true,
                    start: place.start,
                    end: place.end,
                };
                (&*self.words[place.word].text, stand_in)
            });
            let pieces = swap(&pieces, &stand_ins.collect::<Vec<_>>(), is_real);
            written.text = joined(&pieces);
            written.tokens = pieces.iter().map(token).collect();
        }
        found.len()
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
            let after_title = || ends_in_abbreviation(spelled.trim_end());
            match word {
                Some(word) if sentence_starts_at(&chars, i) && !after_title() => {
                    spelled.push_str(&capitalised(&word.text));
                }
                Some(word) => spelled.push_str(&word.text),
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

fn token(piece: &Piece) -> Token {
    let starts_word = if piece.starts_word { "\u{2581}" } else { "" };
    let ms = |seconds: f32| (seconds * 1000.0) as i64;
    Token {
        text: format!("{starts_word}{}", piece.text),
        t0_ms: ms(piece.start),
        t1_ms: ms(piece.end),
        ..Default::default()
    }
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

    fn found(word: usize, start: f32, end: f32, alike: f32) -> Found {
        Found {
            word,
            start,
            end,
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
        ] {
            let raw = (0..8).fold(raw.to_string(), |raw, word| {
                raw.replace(&format!("{{{word}}}"), &stand_in(word).to_string())
            });
            assert_eq!(taught.spell_out(&format(&raw).text), expected);
        }
    }

    #[test]
    fn text_and_pieces_still_agree() {
        let taught = taught(&["Zednik"]);
        let mut written = transcript(&["▁saw", "▁zed", "ni", "▁{", "new", "▁para", "graph", "}"]);
        assert_eq!(
            taught.put_in(&mut written, vec![found(0, 0.2, 0.6, 0.9)], |_| None),
            1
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
                "by @ today.",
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
            let words: Vec<_> = written.split(' ').map(word).collect();
            let text: Vec<&str> = words.iter().map(|word| &*word.text).collect();
            let mut written = Transcript {
                text: text.join(" "),
                words,
                ..Default::default()
            };
            let found = vec![found(0, start, end, 0.9)];
            taught(&[spelling]).put_in(&mut written, found, |_| None);
            assert_eq!(written.text.replace(stand_in(0), "@"), expected);
        }
    }

    #[test]
    fn words_without_a_time_do_not_go_missing() {
        // The model said when it heard two of the three.
        let mut written = transcript(&["▁saw", "▁zedni"]);
        written.text = "saw zedni today".to_string();
        let found = vec![found(0, 0.2, 0.4, 0.9)];
        assert_eq!(taught(&["Zednik"]).put_in(&mut written, found, |_| None), 0);
        assert_eq!(written.text, "saw zedni today");
    }

    #[test]
    fn the_second_typist_leaves_it_alone() {
        let filled = |typed: &str, heard: &str| {
            let typed = typed.replace('@', &stand_in(0).to_string());
            let mut words: Vec<String> = typed.split(' ').map(str::to_string).collect();
            fill_in(&mut words, heard, &RealWords::with([]));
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
