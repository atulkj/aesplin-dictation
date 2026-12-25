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
//! 3. `swap` puts the word in the place of what the model wrote there.
//!
//! - Where the model wrote words that exist, such as "aspirin" for "Aesplin",
//!   the sound has to match more closely (`ENOUGH_FOR_REAL`).
//! - Until all formatting is done, the text holds a stand-in for the word: a
//!   letter of a script that has no capitals (`STAND_INS`). So nothing
//!   rewrites the spelling, and `spell_out` types it as it was taught.
//! - `taught_words.json` keeps the spelling, and numbers for how the word
//!   sounded each time. The recordings aren't kept. No word is logged.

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
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use transcribe_cpp::{Token, Transcript};

use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::dictation_modes::{model_for, DictationMode};
use crate::garbled_words::RealWords;
use crate::managers::model::ModelManager;
use crate::portable::resolve_app_data;
use crate::replacements::{capitalised, sentence_starts_at};
use crate::settings::{get_settings, AppSettings};

use ear::Ear;
use sound_print::{Found, Heard, Take};
use swap::{joined, swap, words, Kind, Piece, Word, MARKS};

/// How alike a place has to be to the times the word was taught.
const ENOUGH: f32 = 0.6;
/// How alike where the model wrote words that exist.
const ENOUGH_FOR_REAL: f32 = 0.75;

/// How long an "'s" lasts, in seconds.
const POSSESSIVE: f32 = 0.1;

/// The first word's stand-in; the others follow. These are Yi syllables,
/// which no model here writes.
const STAND_INS: char = '\u{A000}';
/// As many as there are stand-ins.
const MOST_WORDS: usize = 1000;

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
        Some(Arc::new(Self {
            words,
            real: RealWords::with(own),
        }))
    }

    /// The spellings, which are never garbled words.
    pub fn spellings(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(|word| &*word.text)
    }

    /// Puts a stand-in where a taught word is heard in `audio`, from which
    /// the model has just written `written`.
    pub fn write_in(&self, app: &AppHandle, written: &mut Transcript, audio: &[f32]) {
        let started = Instant::now();
        let heard = match hear(app, audio) {
            Ok(heard) => heard,
            Err(e) => {
                warn!("Can't listen for taught words: {e:#}");
                return;
            }
        };
        let takes: Vec<&[Take]> = self.words.iter().map(|word| &*word.takes).collect();
        let alike = |word: usize, place: Range<f32>| heard.alike(&place, takes[word]);
        let count = self.put_in(written, heard.find(&takes, ENOUGH), alike);
        let seconds = audio.len() as f32 / WHISPER_SAMPLE_RATE as f32;
        let took = started.elapsed();
        info!("Heard {count} taught words in {seconds:.1} s of audio, in {took:.1?}");
    }

    /// Puts in what was found, where it is alike enough. Returns how many.
    /// `alike` says how much a stretch sounds like a taught word.
    fn put_in(
        &self,
        written: &mut Transcript,
        mut found: Vec<Found>,
        alike: impl Fn(usize, Range<f32>) -> f32,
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
        let is_real = |word: &str| self.real.is_real(word);
        let words = words(&pieces, is_real);
        found.retain_mut(|place| {
            let spelling = &self.words[place.word].text;
            if let Some((start, end)) = written_right(&words, place, spelling) {
                (place.start, place.end) = (start, end);
                return true;
            }
            let real = only_real_words(&words, place);
            place.alike >= if real { ENOUGH_FOR_REAL } else { ENOUGH }
        });
        if !found.is_empty() {
            let stand_ins = found.iter().map(|place| Piece {
                text: stand_in(place.word).to_string(),
                starts_word: true,
                start: place.start,
                end: place.end,
            });
            let alike = |place: usize, stretch| alike(found[place].word, stretch);
            let pieces = swap(&pieces, &stand_ins.collect::<Vec<_>>(), is_real, alike);
            written.text = joined(&pieces);
            written.tokens = pieces.iter().map(token).collect();
        }
        found.len()
    }

    /// Types the spelling in the place of each stand-in, with a capital where
    /// it starts a sentence (see `replacements`).
    pub fn spell_out(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut spelled = String::with_capacity(text.len());
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            let word = stands_for(c).and_then(|word| self.words.get(word));
            match word {
                Some(word) if sentence_starts_at(&chars, i) => {
                    spelled.push_str(&capitalised(&word.text));
                }
                Some(word) => spelled.push_str(&word.text),
                None => spelled.push(c),
            }
            i += 1;
            // The model heard the "'s" of "St. John's" too.
            if word.is_some_and(|word| word.text.ends_with("'s"))
                && chars[i..].starts_with(&['\'', 's'])
            {
                i += 2;
            }
        }
        spelled
    }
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

/// The Everyday Dictation model gives whole words: "Kalam's," is "Kalam",
/// "'s" and ",".
fn of_word(word: &transcribe_cpp::Word) -> Vec<Piece> {
    let (start, end) = (seconds(word.t0_ms), seconds(word.t1_ms));
    let text = word.text.trim();
    let bare = text.trim_end_matches(|c| MARKS.contains(c));
    let name = bare.trim_end_matches("'s").trim_end_matches("\u{2019}s");
    let parts = [
        (name, start),
        (&bare[name.len()..], end - POSSESSIVE),
        (&text[bare.len()..], end),
    ];
    let parts = parts.into_iter().filter(|(text, _)| !text.is_empty());
    let pieces = parts.enumerate().map(|(i, (text, start))| Piece {
        text: text.to_string(),
        starts_word: i == 0,
        start,
        end,
    });
    pieces.collect()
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

/// When the model wrote the taught word itself where it was heard, if it did.
fn written_right(words: &[Word], place: &Found, spelling: &str) -> Option<(f32, f32)> {
    let letters = |text: &str| -> String {
        let letters = text.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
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

/// Whether the model wrote words that exist over the place, and nothing else.
fn only_real_words(words: &[Word], place: &Found) -> bool {
    let length = place.end - place.start;
    let mut over = 0.0;
    for word in words {
        let share = word.between(place.start, place.end);
        // Of a word beside it, a bit can lie over the place.
        if word.kind == Kind::Command || share < length.min(word.end - word.start) / 3.0 {
            continue;
        }
        if word.kind != Kind::Real {
            return false;
        }
        over += share;
    }
    over >= length / 2.0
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
            real: RealWords::with([]),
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
        let taught = taught(&["Zednik", "apixaban", "de la Cruz", "pH probe", "St. John's"]);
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
                "[PLAN] {colon} see {4}'s {new paragraph} rest",
                "PLAN: see St. John's\n\nRest",
            ),
        ] {
            let raw = (0..5).fold(raw.to_string(), |raw, word| {
                raw.replace(&format!("{{{word}}}"), &stand_in(word).to_string())
            });
            assert_eq!(taught.spell_out(&format(&raw).text), expected);
        }
    }

    #[test]
    fn a_real_word_needs_a_closer_match() {
        let taught = taught(&["Aesplin", "Eliquis"]);
        let put_in = |pieces: &[&str], place: Found| {
            let mut written = transcript(pieces);
            taught.put_in(&mut written, vec![place], |_, _| 0.0)
        };
        let aspirin = ["▁takes", "▁aspirin", "▁daily"];
        assert_eq!(put_in(&aspirin, found(0, 0.2, 0.4, 0.7)), 0);
        assert_eq!(put_in(&aspirin, found(0, 0.2, 0.4, 0.8)), 1);
        // A garbled word, a tag, and several words that exist.
        assert_eq!(
            put_in(&["▁takes", "▁asplen", "▁daily"], found(0, 0.2, 0.4, 0.7)),
            1
        );
        assert_eq!(
            put_in(&["▁see", "▁[Medical]", "▁today"], found(0, 0.2, 0.4, 0.7)),
            1
        );
        assert_eq!(
            put_in(&["▁i", "▁saw", "▁a", "▁plan"], found(0, 0.2, 0.8, 0.7)),
            0
        );
        // Written right already.
        assert_eq!(put_in(&["▁takes", "▁Eliquis"], found(1, 0.2, 0.4, 0.7)), 1);
    }

    #[test]
    fn text_and_pieces_still_agree() {
        let taught = taught(&["Zednik"]);
        let mut written = transcript(&["▁saw", "▁zed", "ni", "▁{", "new", "▁para", "graph", "}"]);
        assert_eq!(
            taught.put_in(&mut written, vec![found(0, 0.2, 0.6, 0.9)], |_, _| 0.0),
            1
        );
        let word = stand_in(0);
        assert_eq!(written.text, format!("saw {word} {{new paragraph}}"));
        assert_eq!(joined(&pieces(&written)), written.text);
        assert_eq!(written.tokens[1].t0_ms, 200);
    }

    #[test]
    fn everyday_dictation_has_whole_words() {
        let word = |text: &str, t0_ms, t1_ms| transcribe_cpp::Word {
            text: text.to_string(),
            t0_ms,
            t1_ms,
            ..Default::default()
        };
        let mut written = Transcript {
            text: "Dr. Kalam, please call.".to_string(),
            words: vec![
                word("Dr.", 100, 400),
                word("Kalam,", 420, 900),
                word("please", 1000, 1300),
                word("call.", 1320, 1700),
            ],
            ..Default::default()
        };
        assert_eq!(
            taught(&["Zednik"]).put_in(&mut written, vec![found(0, 0.4, 0.92, 0.9)], |_, _| 0.0),
            1
        );
        assert_eq!(written.text, format!("Dr. {}, please call.", stand_in(0)));
    }

    #[test]
    fn words_without_a_time_do_not_go_missing() {
        // The model said when it heard two of the three.
        let mut written = transcript(&["▁saw", "▁zedni"]);
        written.text = "saw zedni today".to_string();
        let found = vec![found(0, 0.2, 0.4, 0.9)];
        assert_eq!(
            taught(&["Zednik"]).put_in(&mut written, found, |_, _| 0.0),
            0
        );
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
