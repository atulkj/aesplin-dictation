//! Aesplin: the second typist. In Medical Dictation, the Everyday Dictation
//! model Cohere Transcribe 2 Light can listen as well, to catch MedASR's
//! mistakes. Off unless switched on in Settings.
//!
//! - Where MedASR wrote a word that doesn't exist, "no" for "now" or "new", or
//!   something else for a date,
//!   the second typist's words go in (`garbled_words`). Where the two disagree
//!   about something else that matters, such as a number, the text stays as
//!   MedASR wrote it (`second_opinion`). The card beside the floating
//!   microphone lists both, to be checked.
//! - The two models take turns. At the same time, both would be far slower on
//!   an old PC.
//! - While the person speaks, it hears each piece after MedASR has written
//!   it. Once they stop, it hears only the seconds around garbled words, then
//!   those around what may be a date (`dates`) and each "no", and the text waits for it no longer than
//!   `PATIENCE`. It hears the rest when the text is in, and what it finds then
//!   is only listed.
//! - It also says what it heard where a word that was taught by voice may have
//!   been said, and right beside that (`around`, for `taught_words`). It hears
//!   garbled and taught words that are close together at once (`together`).
//! - The text goes in as MedASR wrote it when the second typist isn't ready,
//!   takes too long or fails, or when comparing the two fails (`safely`). In
//!   0.7.0 a date with a word too many stopped the whole dictation.
//! - It is in memory only while MedASR is, so Everyday Dictation with the same
//!   model never needs room for both.
//! - The audio is dropped once heard. The list is held in memory until it is
//!   dismissed or the next dictation starts, for `KEEP_FOR` at most, and goes on
//!   Delete all history. No word of it is logged.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use log::{error, info, warn};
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
use crate::garbled_words::{fill_in, garbled, maybe_wrong, RealWords};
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
/// As much as it hears at once for several of them. An old PC takes about as
/// long as `PATIENCE` for it.
const TOGETHER: usize = 8 * SECOND;

/// How long the list is held.
const KEEP_FOR: Duration = Duration::from_secs(10 * 60);
/// How long the card stays when it lists only what was changed.
const CHANGES_FOR: Duration = Duration::from_secs(30);

static ENGINE: Lazy<EngineSupervisor> = Lazy::new(|| {
    let gpu_allowed = !crate::utils::is_windows_x64_emulated_on_arm64();
    EngineSupervisor::new(gpu_allowed)
});

static LOADING: AtomicBool = AtomicBool::new(false);

/// Loads it in the background, if it is switched on and downloaded.
pub fn load(app: &AppHandle) {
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

/// Self-test only: makes comparing the two texts fail.
pub static SELFTEST_FAIL: AtomicBool = AtomicBool::new(false);

/// Self-test only.
pub fn is_loaded() -> bool {
    ENGINE.loaded().is_some()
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
    /// The parts it has heard of the piece that MedASR has just written.
    heard: Vec<(Range<usize>, Transcript)>,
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
        // Normally loaded with MedASR. This is for after a failure.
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
            heard: Vec::new(),
            found: Vec::new(),
            left: Vec::new(),
        })
    }

    /// Listens to a piece that MedASR has just written from `audio`: to all of
    /// it while the person speaks. Once they have stopped, only around `places`,
    /// in seconds, and the garbled words in `written`, and to nothing twice.
    pub fn listen(&mut self, audio: &[f32], written: &Transcript, places: &[Range<f32>]) {
        if self.heard.is_empty() && self.recording.is_open() {
            self.hear_part(audio, 0..audio.len());
        }
        let mut places: Vec<_> = places.iter().map(samples).collect();
        if let Some((words, times)) = timed_words(written) {
            let garbled = garbled(&words, &self.real).into_iter();
            places.extend(garbled.map(|word| times[word].clone()));
        }
        self.hear_around(audio, places);
    }

    fn hear_around(&mut self, audio: &[f32], mut places: Vec<Range<usize>>) {
        places.retain(|place| {
            let mut heard = self.heard.iter();
            !heard.any(|(part, _)| holds(part, place, audio.len()))
        });
        for part in together(places, audio.len()) {
            if self.hear_part(audio, part).is_none() {
                return;
            }
        }
    }

    /// What it wrote for the seconds around `place`, in seconds of a piece
    /// that is `length` samples long. `None` if it hasn't heard them all.
    pub fn around(&self, place: &Range<f32>, length: usize) -> Option<&Transcript> {
        let mut heard = self.heard.iter();
        let part = heard.find(|(part, _)| holds(part, &samples(place), length));
        part.map(|(_, heard)| heard)
    }

    fn hear_part(&mut self, audio: &[f32], part: Range<usize>) -> Option<()> {
        let mut heard = self.hear(audio.get(part.clone())?.to_vec())?;
        let earlier = (part.start * 1000 / SECOND) as i64;
        for word in &mut heard.words {
            word.t0_ms += earlier;
            word.t1_ms += earlier;
        }
        self.heard.push((part, heard));
        Some(())
    }

    /// Goes over a piece that MedASR has just written from `audio`.
    pub fn go_over(&mut self, written: &mut Transcript, audio: Vec<f32>) {
        self.listen(&audio, written, &[]);
        let timed = timed_words(written);
        if let Some((words, times)) = &timed {
            // Last, because there can be many: the others need their time.
            for places in maybe_wrong(words) {
                let places = places.into_iter().map(|word| times[word].clone());
                self.hear_around(&audio, places.collect());
            }
        }
        let heard = std::mem::take(&mut self.heard);
        let Some((mut words, times)) = timed else {
            return;
        };
        let corrected = safely(|| {
            // Self-test only.
            assert!(
                !SELFTEST_FAIL.load(Ordering::SeqCst),
                "the self-test's failure"
            );
            correct(&mut words, &times, &heard, audio.len(), &self.real)
        });
        // `written` is as MedASR wrote it until here.
        let Some(changed) = corrected else {
            return;
        };
        if !changed.is_empty() {
            words.retain(|word| !word.is_empty());
            written.text = words.join(" ");
        }
        let taught = self.taught.as_deref();
        self.found.extend(checks(changed, true, taught));
        if let Some((_, heard)) = heard.iter().find(|(part, _)| part.len() == audio.len()) {
            let differs = safely(|| disagreements(&words, &heard.text, &self.real));
            self.found
                .extend(checks(differs.unwrap_or_default(), false, taught));
        } else {
            self.left.push(Piece { words, audio });
        }
    }

    /// `None` if it fails or takes too long. It then hears nothing more until
    /// the text is in.
    fn hear(&mut self, audio: Vec<f32>) -> Option<Transcript> {
        if self.patience.is_zero() || ENGINE.loaded().is_none() {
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
            // A short dictation can be over before it is ready.
            while LOADING.load(Ordering::SeqCst) {
                std::thread::sleep(TICK);
            }
            for Piece { words, audio } in self.left {
                if is_over(since) {
                    break;
                }
                let Some(heard) = hear(audio) else {
                    break;
                };
                let Some(differs) = safely(|| disagreements(&words, &heard.text, &real)) else {
                    continue;
                };
                list(&app, checks(differs, false, taught.as_deref()), since);
            }
        });
    }
}

/// Comparing the two texts must never cost the dictation: if it panics, there
/// is nothing from the second typist, and the text goes in without it. The
/// panic's own message may hold dictated words, so it isn't logged.
fn safely<T>(compare: impl FnOnce() -> T) -> Option<T> {
    let compared = catch_unwind(AssertUnwindSafe(compare)).ok();
    if compared.is_none() {
        error!("Comparing the two typists' texts failed; the text goes in without it");
    }
    compared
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

fn samples(place: &Range<f32>) -> Range<usize> {
    let sample = |seconds: f32| (seconds * SECOND as f32) as usize;
    sample(place.start)..sample(place.end)
}

/// What it hears for `place` in a piece that is `length` samples long.
fn seconds_around(place: &Range<usize>, length: usize) -> Range<usize> {
    let end = (place.end + AROUND).min(length);
    place.start.saturating_sub(AROUND).min(end)..end
}

/// Whether all of that is in `part`.
fn holds(part: &Range<usize>, place: &Range<usize>, length: usize) -> bool {
    let seconds = seconds_around(place, length);
    part.start <= seconds.start && seconds.end <= part.end
}

/// The parts of a piece to hear for `places`. Where the seconds around them
/// touch, they are one part, up to `TOGETHER`.
fn together(mut places: Vec<Range<usize>>, length: usize) -> Vec<Range<usize>> {
    places.sort_by_key(|place| place.start);
    let mut parts: Vec<Range<usize>> = Vec::new();
    for place in places {
        let seconds = seconds_around(&place, length);
        match parts.last_mut() {
            Some(last)
                if seconds.start <= last.end
                    && seconds.end.max(last.end) - last.start <= TOGETHER =>
            {
                last.end = seconds.end.max(last.end);
            }
            _ => parts.push(seconds),
        }
    }
    parts
}

/// Fills in garbled `words` of a piece that is `length` samples long, with what
/// was `heard` in its parts.
fn correct(
    words: &mut [String],
    times: &[Range<usize>],
    heard: &[(Range<usize>, Transcript)],
    length: usize,
    real: &RealWords,
) -> Vec<Place> {
    let mut changed = Vec::new();
    for (part, heard) in heard {
        let first = times.partition_point(|at| at.end <= part.start);
        let last = times.partition_point(|at| at.start < part.end);
        // Those at its ends can be cut off. Another part has all of them.
        let in_full = |word: usize| holds(part, &times[first + word], length);
        let words = &mut words[first..last];
        changed.extend(fill_in(words, &heard.text, real, in_full));
    }
    changed
}

// --- The list of what to check ------------------------------------------------

/// Each with when its dictation began.
static LIST: Mutex<Vec<(Instant, Check)>> = Mutex::new(Vec::new());

/// When the newest dictation started.
static NEWEST: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether another dictation started after the one that began at `since`.
fn is_over(since: Instant) -> bool {
    let newest = *NEWEST.lock().unwrap_or_else(PoisonError::into_inner);
    newest.is_some_and(|newest| newest > since)
}

fn listed() -> MutexGuard<'static, Vec<(Instant, Check)>> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds what was found in a dictation that began at `since`.
fn list(app: &AppHandle, found: Vec<Check>, since: Instant) {
    if found.is_empty() || is_over(since) || crate::paste_last::was_forgotten(since) {
        return;
    }
    listed().extend(found.into_iter().map(|check| (since, check)));
    show(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(KEEP_FOR).await;
        keep(&app, |since| since.elapsed() < KEEP_FOR);
    });
}

/// Drops the others.
fn keep(app: &AppHandle, wanted: impl Fn(&Instant) -> bool) {
    let dropped = {
        let mut list = listed();
        let before = list.len();
        list.retain(|(since, _)| wanted(since));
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

/// The next dictation is starting: what the card lists is over, and so is what
/// would still have been found.
pub fn next_dictation(app: &AppHandle) {
    *NEWEST.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    forget(app);
}

/// Empties the list.
pub fn forget(app: &AppHandle) {
    keep(app, |_| false);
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

    #[test]
    fn a_comparison_that_fails_gives_nothing() {
        assert_eq!(safely(|| 1), Some(1));
        let nothing: [u8; 0] = [];
        assert_eq!(safely(|| nothing[nothing.len()]), None);
    }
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
    fn it_hears_two_seconds_around_a_word() {
        // Each word lasts half a second.
        let parts = |words: &[usize], seconds: usize| {
            let half = SECOND / 2;
            let places = words.iter().map(|word| word * half..(word + 1) * half);
            let parts = together(places.collect(), seconds * SECOND).into_iter();
            let halves = parts.map(|part| (part.start / half, part.end / half));
            halves.collect::<Vec<_>>()
        };
        assert_eq!(parts(&[], 20), []);
        assert_eq!(parts(&[8], 20), [(4, 13)]);
        // Cut at the ends, and joined where they touch, in any order.
        assert_eq!(parts(&[0, 6, 39], 20), [(0, 11), (35, 40)]);
        assert_eq!(parts(&[9, 8, 8], 20), [(4, 14)]);
        // But not for longer than an old PC can take.
        assert_eq!(parts(&[4, 10, 16, 18], 20), [(0, 15), (12, 23)]);
    }

    #[test]
    fn one_part_serves_a_taught_and_a_garbled_word() {
        // Until the end, this is what stands in the place of a taught word.
        let name = "\u{a000}";
        let typed = |words: &str, heard: &[(Range<usize>, &str)]| {
            let words = words.replace('@', name);
            let mut words: Vec<String> = words.split(' ').map(str::to_string).collect();
            // Each word lasts a second.
            let times = (0..words.len()).map(|i| i * SECOND..(i + 1) * SECOND);
            let times: Vec<_> = times.collect();
            let heard = heard.iter().map(|(seconds, text)| {
                let part = seconds.start * SECOND..seconds.end * SECOND;
                (part, transcript(&[], text))
            });
            let (heard, length) = (heard.collect::<Vec<_>>(), words.len() * SECOND);
            correct(&mut words, &times, &heard, length, &RealWords::with([]));
            words.join(" ").replace(name, "@")
        };
        let heard = [(0..5, "Send the report to MedASR.")];
        assert_eq!(typed("Snd the report to @", &heard), "Send the report to @");
        // The end of the first part cuts "metoprolol" off.
        let heard = [
            (0..7, "Send the list to MedASR and met"),
            (4..9, "MedASR and metoprolol was stopped."),
        ];
        let words = "Snd the list to @ and metopralal was not stopped";
        assert_eq!(typed(words, &heard[..1]), words.replace("Snd", "Send"));
        assert_eq!(
            typed(words, &heard),
            "Send the list to @ and metoprolol was not stopped"
        );
        // It listened to what was around the year.
        let heard = [(2..7, "March 21, 2026, it was well.")];
        assert_eq!(
            typed("compared to M 21 2026 it was well", &heard),
            "compared to March 21 2026 it was well"
        );
    }
}
