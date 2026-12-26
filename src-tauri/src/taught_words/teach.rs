//! Aesplin: records a word that is being taught (see `taught_words`). What
//! has to be said is decided in `lesson`.
//!
//! - A recording begins when the page asks for it, and ends when they stop
//!   speaking.
//! - The recordings are in memory until the lesson ends. Nothing is saved
//!   before the last one, and then only how the word sounded. Teaching a word
//!   again adds to that, such as another way to say it.
//! - A dictation that is started meanwhile gets the microphone. Closing the
//!   window ends a recording too.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::ensure;
use log::warn;
use serde::Serialize;
use specta::Type;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use super::lesson::Lesson;
use super::list::{change, taught_words};
use super::{hear, lock, unload, MOST_WORDS};
use crate::audio_toolkit::audio::VadPolicy;
use crate::managers::audio::{recording_notice_code, AudioRecordingManager};
use crate::managers::transcription::TranscriptionManager;
use crate::notices::NoticeCode;
use crate::tray::dictation_in_progress;

/// What the microphone manager knows a recording of a word by.
const RECORDING: &str = "teach_word";
/// A microphone that sends no sound for longer is not still starting. It may
/// only be quiet, because some take out all noise.
const STARTING: Duration = Duration::from_secs(2);
/// How long to wait for them to speak, and to stop.
const WAIT: Duration = Duration::from_secs(8);
const LONGEST: Duration = Duration::from_secs(15);
/// They have stopped speaking when no sound has got through for this long. It
/// is on top of the half second that Handy records after speech.
const QUIET: Duration = Duration::from_millis(400);

/// Why a recording didn't count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TeachProblem {
    /// Nobody spoke.
    Nothing,
    /// The microphone sends no sound.
    Silent,
    /// The microphone couldn't be opened.
    NoMicrophone,
    /// It didn't sound like the time before.
    Different,
    /// The word wasn't heard in the sentence.
    NotInSentence,
    /// Cancelled, a dictation has the microphone, or the window was closed.
    Stopped,
    /// There is no room for another word.
    TooMany,
    Failed,
}

/// How far a lesson is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct TeachProgress {
    /// Good recordings so far: first of the word alone, then of the sentences.
    said: u32,
    /// Whether the word is saved.
    done: bool,
    problem: Option<TeachProblem>,
}

static LESSON: Mutex<Option<Lesson>> = Mutex::new(None);
/// The number of the lesson. Goes up when one is cancelled.
static NUMBER: AtomicU64 = AtomicU64::new(0);

/// The lesson that has the microphone. Held while a recording of a word begins
/// or ends, and while a dictation begins, so that each gets its own sound. The
/// main thread must not wait for it, because a dictation needs that to begin.
static MICROPHONE: Mutex<Option<u64>> = Mutex::new(None);
/// They go up with every bit of sound that is recorded, and of speech.
static SOUND: AtomicU64 = AtomicU64::new(0);
static SPEECH: AtomicU64 = AtomicU64::new(0);

/// Called for every bit of sound once the microphone hears, so not for the
/// zeros of one that is muted or still starting.
pub fn sound_arrived() {
    SOUND.fetch_add(1, Ordering::Relaxed);
}

/// Called for every bit of speech.
pub fn speech_arrived() {
    SPEECH.fetch_add(1, Ordering::Relaxed);
}

/// Ends a recording of a word, because something else needs the microphone.
/// None begins while they hold on to what this returns.
pub fn give_way(app: &AppHandle) -> MutexGuard<'static, Option<u64>> {
    let mut microphone = lock(&MICROPHONE);
    if microphone.take().is_some() {
        app.state::<Arc<AudioRecordingManager>>().cancel_recording();
    }
    microphone
}

fn cancelled(number: u64) -> bool {
    NUMBER.load(Ordering::SeqCst) != number
}

/// Closing the window only hides it, and the page doesn't notice.
fn window_open(app: &AppHandle) -> bool {
    let window = app.get_webview_window("main");
    window.is_some_and(|window| window.is_visible().unwrap_or(true))
}

/// Records until they stop speaking. Says through `hears` when they can start.
fn record(app: &AppHandle, number: u64, hears: &Channel<()>) -> Result<Vec<f32>, TeachProblem> {
    // Self-test only.
    if let Some(samples) = crate::selftest::said(hears) {
        return Ok(samples);
    }
    let audio = app.state::<Arc<AudioRecordingManager>>();
    let open = window_open(app);
    let mut microphone = lock(&MICROPHONE);
    if cancelled(number) || !open || dictation_in_progress(app) || audio.is_recording() {
        return Err(TeachProblem::Stopped);
    }
    let silence = SOUND.load(Ordering::Relaxed);
    let before = SPEECH.load(Ordering::Relaxed);
    if let Err(e) = audio.try_start_recording(RECORDING, VadPolicy::Offline) {
        warn!("The microphone didn't open for a taught word: {e:#}");
        return Err(match recording_notice_code(&e) {
            NoticeCode::NoMicrophone | NoticeCode::MicPermissionDenied => {
                TeachProblem::NoMicrophone
            }
            _ => TeachProblem::Failed,
        });
    }
    *microphone = Some(number);
    drop(microphone);

    let started = Instant::now();
    let (mut last, mut changed) = (before, started);
    let mut told = false;
    while *lock(&MICROPHONE) == Some(number) {
        std::thread::sleep(Duration::from_millis(50));
        let sound = SOUND.load(Ordering::Relaxed) != silence;
        if !told && (sound || started.elapsed() > STARTING) {
            told = hears.send(()).is_ok();
        }
        let speech = SPEECH.load(Ordering::Relaxed);
        if speech != last {
            (last, changed) = (speech, Instant::now());
        }
        let spoke = last != before;
        if started.elapsed() > LONGEST
            || (spoke && changed.elapsed() > QUIET)
            || (!spoke && started.elapsed() > WAIT)
        {
            break;
        }
        if !window_open(app) {
            drop(give_way(app));
        }
    }
    let mut microphone = lock(&MICROPHONE);
    if *microphone != Some(number) {
        return Err(TeachProblem::Stopped);
    }
    *microphone = None;
    match audio.stop_recording(RECORDING, audio.cancel_generation()) {
        Some(samples) if !samples.is_empty() => Ok(samples),
        _ if audio.last_input_silent() => Err(TeachProblem::Silent),
        _ => Err(TeachProblem::Nothing),
    }
}

/// Takes in a recording, and saves the word after the last.
fn take_in(
    app: &AppHandle,
    number: u64,
    lesson: &mut Lesson,
    audio: Vec<f32>,
) -> Result<(), TeachProblem> {
    if cancelled(number) {
        return Err(TeachProblem::Stopped);
    }
    let failed = |e: anyhow::Error| {
        warn!("Can't learn a taught word: {e:#}");
        TeachProblem::Failed
    };
    let heard = hear(app, &audio).map_err(failed)?;
    lesson.listen(audio, &heard)?;
    if !lesson.done() {
        return Ok(());
    }
    let learned = lesson.learned(|audio| hear(app, audio));
    let saved = learned.and_then(|word| {
        ensure!(!cancelled(number), "cancelled");
        change(app, |words| {
            match words.iter_mut().find(|known| known.text == word.text) {
                Some(known) => known.takes.extend(word.takes),
                None => words.push(word),
            }
        })
    });
    saved.map_err(|e| {
        // It is recorded again when they try again.
        lesson.forget_last();
        failed(e)
    })
}

/// Records and takes in the next recording of `text`.
fn next(app: &AppHandle, number: u64, text: &str, hears: &Channel<()>) -> TeachProgress {
    let words = taught_words(app);
    let recorded = if words.len() < MOST_WORDS || words.iter().any(|word| word.text == text) {
        record(app, number, hears)
    } else {
        Err(TeachProblem::TooMany)
    };
    let mut current = lock(&LESSON);
    current.take_if(|lesson| lesson.text != text);
    let lesson = current.get_or_insert_with(|| Lesson::new(text));
    let taken = recorded.and_then(|audio| take_in(app, number, lesson, audio));
    let progress = TeachProgress {
        said: lesson.said() as u32,
        done: lesson.done(),
        problem: taken.err(),
    };
    if progress.done {
        *current = None;
    }
    progress
}

/// The ear is needed no longer, unless a dictation model is in memory too.
fn put_away(app: &AppHandle) {
    let transcription = app.state::<Arc<TranscriptionManager>>();
    if !transcription.is_model_loaded() {
        unload();
    }
}

// --- Commands -----------------------------------------------------------------

/// Records the next time the doctor says `text`, alone or in a sentence, and
/// says how far the lesson is. `hears` gets a message once the microphone
/// hears. It starts over when `text` is another word.
#[tauri::command]
#[specta::specta]
pub async fn teach_word(app: AppHandle, text: String, hears: Channel<()>) -> TeachProgress {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let number = NUMBER.load(Ordering::SeqCst);
    let next = move || {
        let progress = next(&app, number, &text, &hears);
        if progress.done || progress.problem == Some(TeachProblem::Stopped) {
            put_away(&app);
        }
        progress
    };
    let progress = tauri::async_runtime::spawn_blocking(next).await;
    progress.unwrap_or(TeachProgress {
        said: 0,
        done: false,
        problem: Some(TeachProblem::Failed),
    })
}

/// Ends the lesson. Nothing of it is kept. `async`, so that the window doesn't
/// wait for the ear.
#[tauri::command]
#[specta::specta]
pub async fn cancel_teaching(app: AppHandle) {
    NUMBER.fetch_add(1, Ordering::SeqCst);
    drop(give_way(&app));
    *lock(&LESSON) = None;
    put_away(&app);
}

/// The spellings of the taught words.
#[tauri::command]
#[specta::specta]
pub fn list_taught_words(app: AppHandle) -> Vec<String> {
    let words = taught_words(&app);
    words.iter().map(|word| word.text.clone()).collect()
}

/// Forgets a word and how it sounds.
#[tauri::command]
#[specta::specta]
pub fn forget_taught_word(app: AppHandle, text: String) -> Result<(), String> {
    change(&app, |words| words.retain(|word| word.text != text)).map_err(|e| format!("{e:#}"))
}
