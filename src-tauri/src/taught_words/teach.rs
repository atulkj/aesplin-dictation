//! Aesplin: records a word that is being taught (see `taught_words`). What
//! has to be said is decided in `lesson`.
//!
//! - A recording begins when the page asks for it, and ends when they stop
//!   speaking.
//! - The recordings are in memory until the lesson ends. Nothing is saved
//!   before the last one, and then only how the word sounded. Teaching a word
//!   again adds to that, such as another way to say it.
//! - A dictation that is started meanwhile gets the microphone.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::warn;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use super::lesson::Lesson;
use super::{change, hear, lock, taught_words, unload, MOST_WORDS};
use crate::audio_toolkit::audio::VadPolicy;
use crate::managers::audio::{recording_notice_code, AudioRecordingManager};
use crate::managers::transcription::TranscriptionManager;
use crate::notices::NoticeCode;
use crate::tray::dictation_in_progress;

/// What the microphone manager knows a recording of a word by.
const RECORDING: &str = "teach_word";
/// How long to wait for the first sound, and for the last.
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
    /// Cancelled, or a dictation has the microphone.
    Stopped,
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

/// Whether a word is being recorded.
static LISTENING: AtomicBool = AtomicBool::new(false);
/// Goes up with every bit of speech that the microphone records.
static SPEECH: AtomicU64 = AtomicU64::new(0);

/// Called for every bit of speech that is recorded.
pub fn speech_arrived() {
    SPEECH.fetch_add(1, Ordering::Relaxed);
}

/// Ends a recording of a word, because a dictation is starting or the lesson
/// was cancelled.
pub fn give_way(app: &AppHandle) {
    if LISTENING.swap(false, Ordering::SeqCst) {
        let audio = app.state::<Arc<AudioRecordingManager>>();
        audio.stop_recording(RECORDING, audio.cancel_generation());
    }
}

/// Records until they stop speaking.
fn record(app: &AppHandle) -> Result<Vec<f32>, TeachProblem> {
    let audio = app.state::<Arc<AudioRecordingManager>>();
    if dictation_in_progress(app) || audio.is_recording() {
        return Err(TeachProblem::Stopped);
    }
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
    LISTENING.store(true, Ordering::SeqCst);

    let started = Instant::now();
    let (mut last, mut changed) = (before, started);
    while LISTENING.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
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
    }
    if !LISTENING.swap(false, Ordering::SeqCst) {
        return Err(TeachProblem::Stopped);
    }
    let samples = audio.stop_recording(RECORDING, audio.cancel_generation());
    match samples {
        Some(samples) if !samples.is_empty() => Ok(samples),
        _ if audio.last_input_silent() => Err(TeachProblem::Silent),
        _ => Err(TeachProblem::Nothing),
    }
}

/// Records and takes in the next recording for `text`, and saves the word
/// after the last.
fn next(app: &AppHandle, text: &str) -> TeachProgress {
    let recorded = record(app);
    let mut lesson = lock(&LESSON);
    lesson.take_if(|lesson| lesson.text != text);
    let lesson = lesson.get_or_insert_with(|| Lesson::new(text));
    let failed = |e: anyhow::Error| {
        warn!("Can't learn a taught word: {e:#}");
        TeachProblem::Failed
    };
    let problem = recorded.and_then(|audio| {
        let heard = hear(app, &audio).map_err(failed)?;
        lesson.listen(audio, &heard)
    });
    let mut progress = TeachProgress {
        said: lesson.said() as u32,
        done: lesson.done(),
        problem: problem.err(),
    };
    if progress.done {
        let learned =
            std::mem::replace(lesson, Lesson::new(text)).learned(|audio| hear(app, audio));
        let saved = learned.and_then(|word| {
            change(app, |words| {
                match words.iter_mut().find(|w| w.text == text) {
                    Some(known) => known.takes.extend(word.takes),
                    None => words.push(word),
                }
            })
        });
        if let Err(problem) = saved.map_err(failed) {
            // It starts over.
            progress = TeachProgress {
                said: 0,
                done: false,
                problem: Some(problem),
            };
        }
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

/// The spelling as it is kept, or why it can't be taught.
fn spelling(app: &AppHandle, text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.contains(char::is_alphanumeric) {
        return Err("Nothing to teach".to_string());
    }
    let words = taught_words(app);
    if words.len() >= MOST_WORDS && !words.iter().any(|word| word.text == text) {
        return Err("Too many taught words".to_string());
    }
    Ok(text)
}

/// Records the next time the doctor says `text`, alone or in a sentence, and
/// says how far the lesson is. It starts over when `text` is another word.
#[tauri::command]
#[specta::specta]
pub async fn teach_word(app: AppHandle, text: String) -> Result<TeachProgress, String> {
    let text = spelling(&app, &text)?;
    let next = move || {
        let progress = next(&app, &text);
        if progress.done {
            put_away(&app);
        }
        progress
    };
    tauri::async_runtime::spawn_blocking(next)
        .await
        .map_err(|e| e.to_string())
}

/// Ends the lesson. Nothing of it is kept.
#[tauri::command]
#[specta::specta]
pub fn cancel_teaching(app: AppHandle) {
    give_way(&app);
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
