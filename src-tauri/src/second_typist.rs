//! Aesplin: the second typist. In Medical Dictation, the Everyday Dictation
//! model Cohere Transcribe 2 Light can listen as well, to catch MedASR's
//! mistakes. Off unless switched on in Settings.
//!
//! - Where MedASR wrote a word that doesn't exist, the second typist's words
//!   go in (`garbled_words`). Where the two disagree about something that
//!   matters, such as a "no", the text stays as MedASR wrote it
//!   (`second_opinion`). The card beside the floating microphone lists both,
//!   to be checked.
//! - The two models take turns. At the same time, both would be far slower on
//!   an old PC.
//! - While the person speaks, it hears each piece after MedASR has written
//!   it. Once they stop, it hears only the seconds around garbled words, and
//!   the text waits for it no longer than `PATIENCE`. It hears the rest when
//!   the text is in, and what it finds then is only listed.
//! - It also says what it heard where a word that was taught by voice may have
//!   been said, and right before that (`around`, for `taught_words`).
//! - The text goes in as MedASR wrote it when the second typist isn't ready,
//!   takes too long or fails.
//! - It is in memory only while MedASR is, so Everyday Dictation with the same
//!   model never needs room for both.
//! - The audio is dropped once heard. The list is held in memory until it is
//!   dismissed, for `KEEP_FOR` at most, and goes on Delete all history. No
//!   word of it is logged.

use std::cmp::Reverse;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use log::{info, warn};
use once_cell::sync::Lazy;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use transcribe_cpp::{RunOptions, Transcript};

use crate::audio_toolkit::chunking::ChunkLength;
use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::card::{self, Card, CardText, Message};
use crate::dictation_modes::EVERYDAY_MODELS;
use crate::engine_supervisor::{EngineError, EngineSupervisor, LoadSpec, LoadedInfo};
use crate::garbled_words::{fill_in, garbled, RealWords};
use crate::managers::model::ModelManager;
use crate::managers::transcription::{chosen_device, StreamRouter};
use crate::medical_format::applies_to_arch;
use crate::second_opinion::disagreements;
use crate::settings::{get_settings, write_settings, AppSettings};
use crate::taught_words::Taught;
use crate::word_diff::Place;

/// Cohere Transcribe 2 Light.
const MODEL: &str = EVERYDAY_MODELS[0];

/// In samples.
const SECOND: usize = WHISPER_SAMPLE_RATE as usize;

/// How long one dictation's text waits for the second typist, in all.
const PATIENCE: Duration = Duration::from_secs(2);
/// How often to look whether the person has stopped speaking.
const TICK: Duration = Duration::from_millis(50);
/// What it hears before and after a garbled or taught word.
const AROUND: usize = 2 * SECOND;

/// How long the list is held.
const KEEP_FOR: Duration = Duration::from_secs(10 * 60);
/// How long the card stays when it lists only what was changed.
const CHANGES_FOR: Duration = Duration::from_secs(30);

static ENGINE: Lazy<EngineSupervisor> = Lazy::new(|| {
    let gpu_allowed = !crate::utils::is_windows_x64_emulated_on_arm64();
    EngineSupervisor::new(gpu_allowed)
});

/// Loads it in the background, if it is switched on and downloaded.
pub fn load(app: &AppHandle) {
    static LOADING: AtomicBool = AtomicBool::new(false);
    let settings = get_settings(app);
    if !settings.second_typist || ENGINE.loaded().is_some() {
        return;
    }
    let Ok(path) = app.state::<Arc<ModelManager>>().get_model_path(MODEL) else {
        return;
    };
    if LOADING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        // Reads the file once, or the first piece would wait for the disk.
        let _ = File::open(&path).and_then(|mut file| io::copy(&mut file, &mut io::sink()));
        let (backend, device) = chosen_device(&settings);
        let spec = LoadSpec {
            path,
            backend,
            device,
        };
        if let Err(e) = ENGINE.load(spec) {
            warn!("The second typist didn't load: {e}");
        }
        LOADING.store(false, Ordering::SeqCst);
    });
}

/// Takes it out of memory. Returns at once.
pub fn unload() {
    if ENGINE.loaded().is_some() {
        drop(ENGINE.unload());
    }
}

/// While it is on, MedASR writes pieces of at most 20 seconds, like the clips
/// it learned from. It then starts once 25 seconds are waiting instead of 45,
/// which leaves less to write when the person stops, and makes up for the
/// second typist's time. Off, the pieces are Handy's: they take longer, but
/// MedASR alone makes slightly fewer mistakes in them.
pub fn chunk_length(app: &AppHandle, model: Option<LoadedInfo>) -> ChunkLength {
    let medasr = model.is_some_and(|model| applies_to_arch(&model.arch));
    if medasr && get_settings(app).second_typist {
        ChunkLength {
            target_seconds: 15.0,
            max_samples: 20 * SECOND,
        }
    } else {
        ChunkLength::default()
    }
}

/// Something to check in the text. No `Debug`, so that it can't be logged.
#[derive(Clone, Serialize, Type)]
pub struct Check {
    place: Place,
    /// Whether the text has the second typist's words.
    changed: bool,
}

/// A piece of the dictation that hasn't been heard in full.
struct Piece {
    words: Vec<String>,
    audio: Vec<f32>,
}

/// One Medical dictation, while the second typist goes over it.
pub struct Dictation {
    /// Open while the person is still speaking.
    recording: Arc<StreamRouter>,
    since: Instant,
    real: RealWords,
    /// Spells out the taught words in the list.
    taught: Option<Arc<Taught>>,
    patience: Duration,
    /// All of the piece that MedASR has just written, once heard.
    heard: Option<Transcript>,
    found: Vec<Check>,
    left: Vec<Piece>,
}

impl Dictation {
    /// `None` while the second typist is switched off.
    pub fn begin(
        app: &AppHandle,
        settings: &AppSettings,
        recording: Arc<StreamRouter>,
        taught: Option<Arc<Taught>>,
    ) -> Option<Self> {
        if !settings.second_typist {
            return None;
        }
        // Normally loaded with MedASR, but it may have been downloaded since.
        load(app);
        let own = settings.replacements.iter();
        let own = own.flat_map(|own| [&*own.from, &*own.to]);
        let spellings = taught.iter().flat_map(|taught| taught.spellings());
        Some(Self {
            recording,
            since: Instant::now(),
            // The doctor's own words are never garbled.
            real: RealWords::with(own.chain(spellings)),
            taught: taught.clone(),
            patience: PATIENCE,
            heard: None,
            found: Vec::new(),
            left: Vec::new(),
        })
    }

    /// What it writes around `place`, in seconds, of a piece that MedASR has
    /// just written from `audio`: for `taught_words`, before `go_over`. `None`
    /// if the text would have to wait for it and that isn't `worth_the_wait`.
    pub fn around(
        &mut self,
        audio: &[f32],
        place: Range<f32>,
        worth_the_wait: bool,
    ) -> Option<Transcript> {
        self.hear_piece(audio);
        if self.heard.is_some() || !worth_the_wait {
            return self.heard.clone();
        }
        ENGINE.loaded()?;
        let sample = |seconds: f32| (seconds * SECOND as f32) as usize;
        let start = sample(place.start).saturating_sub(AROUND);
        let end = (sample(place.end) + AROUND).min(audio.len());
        let mut heard = self.hear(audio.get(start..end)?.to_vec())?;
        let earlier = (start * 1000 / SECOND) as i64;
        for word in &mut heard.words {
            word.t0_ms += earlier;
            word.t1_ms += earlier;
        }
        Some(heard)
    }

    /// Hears all of a piece while the person speaks, once.
    fn hear_piece(&mut self, audio: &[f32]) {
        if self.heard.is_none() && ENGINE.loaded().is_some() && self.recording.is_open() {
            self.heard = self.hear(audio.to_vec());
        }
    }

    /// Goes over a piece that MedASR has just written from `audio`.
    pub fn go_over(&mut self, written: &mut Transcript, audio: Vec<f32>) {
        self.hear_piece(&audio);
        let heard = self.heard.take().map(|heard| heard.text);
        let Some((mut words, times)) = timed_words(written) else {
            return;
        };
        let ready = ENGINE.loaded().is_some();
        let changed = match &heard {
            Some(heard) => fill_in(&mut words, heard, &self.real),
            None if ready => self.fill_in_seconds(&mut words, &times, &audio),
            None => Vec::new(),
        };
        if !changed.is_empty() {
            words.retain(|word| !word.is_empty());
            written.text = words.join(" ");
        }
        let taught = self.taught.as_deref();
        self.found.extend(checks(changed, true, taught));
        if let Some(heard) = heard {
            let differs = disagreements(&words, &heard);
            self.found.extend(checks(differs, false, taught));
        } else {
            self.left.push(Piece { words, audio });
        }
    }

    /// Hears only the seconds around garbled words.
    fn fill_in_seconds(
        &mut self,
        words: &mut [String],
        times: &[Range<usize>],
        audio: &[f32],
    ) -> Vec<Place> {
        let mut changed = Vec::new();
        for window in windows(words, times, &self.real, audio.len()) {
            let Some(heard) = self.hear(audio[window.clone()].to_vec()) else {
                break;
            };
            let first = times.partition_point(|at| at.end <= window.start);
            let last = times.partition_point(|at| at.start < window.end);
            changed.extend(fill_in(&mut words[first..last], &heard.text, &self.real));
        }
        changed
    }

    /// `None` if it fails or takes too long. It then hears nothing more until
    /// the text is in.
    fn hear(&mut self, audio: Vec<f32>) -> Option<Transcript> {
        if self.patience.is_zero() {
            return None;
        }
        // While the person speaks, MedASR needs the other half of the time.
        let mut while_speaking = duration(&audio) / 2;
        let (sender, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hear(audio));
        });
        loop {
            match heard.recv_timeout(TICK) {
                Ok(heard) => return heard,
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let left = if self.recording.is_open() {
                        &mut while_speaking
                    } else {
                        &mut self.patience
                    };
                    *left = left.saturating_sub(TICK);
                    if left.is_zero() {
                        info!("The second typist is too slow; the text goes in without it");
                        self.patience = Duration::ZERO;
                        ENGINE.cancel();
                        return None;
                    }
                }
            }
        }
    }

    /// The text has gone in: lists what was found, then hears what is left.
    /// Returns at once.
    pub fn finish(self, app: &AppHandle) {
        let (since, real, taught) = (self.since, self.real, self.taught);
        list(app, self.found, since);
        let app = app.clone();
        std::thread::spawn(move || {
            for Piece { mut words, audio } in self.left {
                let Some(heard) = hear(audio).map(|heard| heard.text) else {
                    break;
                };
                let mut differs = fill_in(&mut words, &heard, &real);
                differs.extend(disagreements(&words, &heard));
                list(&app, checks(differs, false, taught.as_deref()), since);
            }
        });
    }
}

fn checks(places: Vec<Place>, changed: bool, taught: Option<&Taught>) -> Vec<Check> {
    let check = |mut place: Place| {
        if let Some(taught) = taught {
            for text in [&mut place.before, &mut place.after, &mut place.typed] {
                *text = taught.spell_out(text);
            }
        }
        Check { place, changed }
    };
    places.into_iter().map(check).collect()
}

fn duration(audio: &[f32]) -> Duration {
    Duration::from_secs_f64(audio.len() as f64 / SECOND as f64)
}

fn hear(audio: Vec<f32>) -> Option<Transcript> {
    let (length, started) = (duration(&audio), Instant::now());
    let options = RunOptions {
        language: Some("en".into()),
        ..Default::default()
    };
    match ENGINE.transcribe(audio, options) {
        Ok(heard) => {
            let took = started.elapsed();
            info!("The second typist heard {length:.1?} of audio in {took:.1?}");
            Some(heard)
        }
        Err(EngineError::Cancelled) => None,
        Err(e) => {
            warn!("The second typist failed: {e}");
            unload(); // Until the next dictation.
            None
        }
    }
}

/// MedASR's words, and when each was said, in samples. `None` if the two
/// can't be matched up.
fn timed_words(transcript: &Transcript) -> Option<(Vec<String>, Vec<Range<usize>>)> {
    let samples = |ms: i64| ms.max(0) as usize * SECOND / 1000;
    let mut words: Vec<String> = Vec::new();
    let mut times: Vec<Range<usize>> = Vec::new();
    for token in &transcript.tokens {
        if token.text == "</s>" {
            continue;
        }
        let end = samples(token.t1_ms);
        // This character starts a word.
        match (
            token.text.strip_prefix('\u{2581}'),
            words.last_mut(),
            times.last_mut(),
        ) {
            (None, Some(word), Some(at)) => {
                word.push_str(&token.text);
                at.end = end;
            }
            (start, ..) => {
                words.push(start.unwrap_or(&token.text).to_string());
                times.push(samples(token.t0_ms)..end);
            }
        }
    }
    // MedASR sometimes writes a space and nothing after it.
    let (words, times): (Vec<_>, Vec<_>) = words
        .into_iter()
        .zip(times)
        .filter(|(word, _)| !word.is_empty())
        .unzip();
    let text = transcript.text.replace("</s>", "");
    text.split_whitespace()
        .eq(words.iter())
        .then_some((words, times))
}

/// The seconds around each garbled word, joined where they touch.
fn windows(
    words: &[String],
    times: &[Range<usize>],
    real: &RealWords,
    samples: usize,
) -> Vec<Range<usize>> {
    let mut windows: Vec<Range<usize>> = Vec::new();
    for word in garbled(words, real) {
        let start = times[word].start.saturating_sub(AROUND);
        let end = (times[word].end + AROUND).min(samples);
        match windows.last_mut() {
            Some(last) if start <= last.end => last.end = end,
            _ => windows.push(start.min(end)..end),
        }
    }
    windows
}

// --- The list of what to check ------------------------------------------------

/// Each with when its dictation began.
static LIST: Mutex<Vec<(Instant, Check)>> = Mutex::new(Vec::new());

fn listed() -> MutexGuard<'static, Vec<(Instant, Check)>> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds what was found in a dictation that began at `since`.
fn list(app: &AppHandle, found: Vec<Check>, since: Instant) {
    if found.is_empty() || crate::paste_last::was_forgotten(since) {
        return;
    }
    let mut list = listed();
    list.extend(found.into_iter().map(|check| (since, check)));
    // The newest dictation comes first: its text is the one on the screen.
    list.sort_by_key(|(since, _)| Reverse(*since));
    drop(list);
    show(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(KEEP_FOR).await;
        keep(&app, |since, _| since.elapsed() < KEEP_FOR);
    });
}

/// Drops the others.
fn keep(app: &AppHandle, wanted: impl Fn(&Instant, &Check) -> bool) {
    let dropped = {
        let mut list = listed();
        let before = list.len();
        list.retain(|(since, check)| wanted(since, check));
        list.len() < before
    };
    if dropped {
        show(app);
    }
}

/// Shows the card for as long as there is something to check. It waits while
/// another is shown, such as when the text didn't go in (`card::close_if`).
pub fn show(app: &AppHandle) {
    let text = CardText::Message(Message::CheckWords);
    let (none, only_changes) = {
        let list = listed();
        (list.is_empty(), list.iter().all(|(_, check)| check.changed))
    };
    if none {
        card::close_if(app, |shown| shown == text);
    } else if card::current_card().is_none_or(|shown| shown.text == text) {
        let card = Card { text, button: None };
        card::show(app, card, only_changes.then_some(CHANGES_FOR));
    }
}

/// The next dictation is starting. What was changed has been seen; the places
/// where the two typists disagree stay until they are dismissed.
pub fn next_dictation(app: &AppHandle) {
    keep(app, |_, check| !check.changed);
}

/// Empties the list.
pub fn forget(app: &AppHandle) {
    keep(app, |_, _| false);
}

// --- Commands -----------------------------------------------------------------

/// The list, for the card.
#[tauri::command]
#[specta::specta]
pub fn words_to_check() -> Vec<Check> {
    listed().iter().map(|(_, check)| check.clone()).collect()
}

/// Switches the second typist on or off.
#[tauri::command]
#[specta::specta]
pub fn change_second_typist_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.second_typist = enabled;
    write_settings(&app, settings);
    if enabled {
        load(&app);
    } else {
        unload();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transcribe_cpp::Token;

    /// Each token lasts a second.
    fn transcript(tokens: &[&str], text: &str) -> Transcript {
        let token = |(i, text): (usize, &&str)| Token {
            t0_ms: i as i64 * 1000,
            t1_ms: (i as i64 + 1) * 1000,
            text: text.to_string(),
            ..Default::default()
        };
        Transcript {
            text: text.to_string(),
            tokens: tokens.iter().enumerate().map(token).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn words_get_their_times() {
        let tokens = ["▁[", "PLAN", "]", "▁{", "colon", "}", "▁", "rest", "</s>"];
        let (words, times) = timed_words(&transcript(&tokens, "[PLAN] {colon} rest</s>")).unwrap();
        assert_eq!(words, ["[PLAN]", "{colon}", "rest"]);
        assert_eq!(
            times,
            [
                0..3 * SECOND,
                3 * SECOND..6 * SECOND,
                6 * SECOND..8 * SECOND
            ]
        );
        // The text is not what the tokens say.
        assert!(timed_words(&transcript(&tokens, "[PLAN] {colon} test")).is_none());
        assert!(timed_words(&transcript(&[], "rest")).is_none());
    }

    #[test]
    fn it_hears_two_seconds_around_garbled_words() {
        let windows = |text: &str| {
            let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
            // Each word lasts a second.
            let times: Vec<_> = (0..words.len())
                .map(|i| i * SECOND..(i + 1) * SECOND)
                .collect();
            let samples = words.len() * SECOND;
            let windows = windows(&words, &times, &RealWords::with([]), samples);
            let seconds = windows
                .into_iter()
                .map(|w| w.start / SECOND..w.end / SECOND);
            seconds.collect::<Vec<_>>()
        };
        assert!(windows("all of this is well").is_empty());
        assert_eq!(windows("one two three four anjina six seven eight"), [2..7]);
        // Cut at the ends, and joined where they touch.
        assert_eq!(
            windows("anjina is one and this fatige was all of it at the hospitl"),
            [0..8, 10..13]
        );
    }
}
