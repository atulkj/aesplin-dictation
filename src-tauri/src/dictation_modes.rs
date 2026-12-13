//! Aesplin: two dictation modes, each with its own shortcut and model.
//!
//! - **Medical Dictation** is the `transcribe` shortcut (Ctrl + Windows) and
//!   uses the selected model, MedASR, with the medical formatter.
//! - **Everyday Dictation** is the `transcribe_everyday` shortcut (Ctrl +
//!   Shift + Windows) and uses `everyday_model`, a general model for letters,
//!   emails and greetings. It is off while `everyday_model` is empty, and its
//!   shortcut then does nothing.
//!
//! One model is in memory at a time. Starting a dictation loads its mode's
//! model in the background while the person speaks; stopping waits for it.
//! `selected_model` never changes, so startup and the setup screen still see
//! MedASR.
//!
//! Each shortcut has its own toggle-or-hold setting: `shortcut_activation`
//! for Medical, `everyday_shortcut_activation` for Everyday (the microphone
//! button has a third, `mic_button_activation`).
//!
//! Ctrl + Windows is part of Ctrl + Shift + Windows, so pressing Ctrl, then
//! Windows, then Shift starts Medical Dictation a moment before the Everyday
//! shortcut matches. An Everyday press that soon after a Medical start turns
//! that recording into Everyday Dictation instead of being ignored, and the
//! Everyday shortcut then works that recording like the Medical one would,
//! with Everyday's toggle-or-hold setting.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{debug, error, info};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Emitter, Manager};
use transcribe_cpp::TranscriptStyle;

use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::settings::{get_settings, write_settings, AppSettings};

/// The Everyday Dictation shortcut's id. Medical Dictation is `transcribe`.
pub const EVERYDAY_BINDING: &str = "transcribe_everyday";
const MEDICAL_BINDING: &str = "transcribe";

/// The two general models Everyday Dictation offers: Light, then Better.
pub const EVERYDAY_MODELS: [&str; 2] = [
    "handy-computer/cohere-transcribe-2.0-nano-gguf/cohere-transcribe-2.0-nano-Q8_0.gguf",
    "handy-computer/cohere-transcribe-2.0-gguf/cohere-transcribe-2.0-Q8_0.gguf",
];

/// How soon after a Medical start an Everyday press takes the recording over
/// (the keys of one chord pressed in the "wrong" order).
const CHORD_WINDOW: Duration = Duration::from_millis(300);

/// Sent to the windows whenever a dictation starts or changes mode, with
/// "medical" or "everyday", so the floating microphone can show which.
const MODE_EVENT: &str = "dictation-mode";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum DictationMode {
    #[default]
    Medical,
    Everyday,
}

/// The current (or last) dictation's mode, and when it started.
static EVERYDAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static STARTED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// The recording was started by the Medical shortcut and taken over.
static TAKEN_OVER: AtomicBool = AtomicBool::new(false);

pub fn mode_for_binding(binding_id: &str) -> DictationMode {
    if binding_id == EVERYDAY_BINDING {
        DictationMode::Everyday
    } else {
        DictationMode::Medical
    }
}

fn binding_for(mode: DictationMode) -> &'static str {
    match mode {
        DictationMode::Medical => MEDICAL_BINDING,
        DictationMode::Everyday => EVERYDAY_BINDING,
    }
}

/// The model a mode transcribes with. Empty means none (Everyday is off).
pub fn model_for(settings: &AppSettings, mode: DictationMode) -> String {
    match mode {
        DictationMode::Medical => settings.selected_model.clone(),
        DictationMode::Everyday => settings.everyday_model.clone(),
    }
}

/// The shortcut the dictation microphone's record button sends.
pub fn mic_button_binding(app: &AppHandle) -> &'static str {
    binding_for(get_settings(app).mic_button_mode)
}

/// Cohere Transcribe 2 can leave out ums, repetitions and false starts,
/// which suits dictated letters. Other models keep their default.
pub fn transcript_style(arch: &str) -> TranscriptStyle {
    if arch.eq_ignore_ascii_case("cohere_v2") {
        TranscriptStyle::Clean
    } else {
        TranscriptStyle::Default
    }
}

pub fn current() -> DictationMode {
    if EVERYDAY_ACTIVE.load(Ordering::SeqCst) {
        DictationMode::Everyday
    } else {
        DictationMode::Medical
    }
}

fn set_current(app: &AppHandle, mode: DictationMode) {
    EVERYDAY_ACTIVE.store(mode == DictationMode::Everyday, Ordering::SeqCst);
    let name = match mode {
        DictationMode::Medical => "medical",
        DictationMode::Everyday => "everyday",
    };
    let _ = app.emit(MODE_EVENT, name);
}

/// A dictation is starting: remember its mode and return its model.
pub fn begin(app: &AppHandle, binding_id: &str) -> String {
    let mode = mode_for_binding(binding_id);
    set_current(app, mode);
    TAKEN_OVER.store(false, Ordering::SeqCst);
    *STARTED_AT.lock().unwrap() = Some(Instant::now());
    model_for(&get_settings(app), mode)
}

/// Whether an Everyday press should take over the Medical recording that
/// started `since_start` ago, rather than be ignored.
fn takes_over(current: DictationMode, recording: bool, since_start: Option<Duration>) -> bool {
    current == DictationMode::Medical
        && recording
        && since_start.is_some_and(|elapsed| elapsed <= CHORD_WINDOW)
}

/// Called for every shortcut edge before the coordinator sees it, with the
/// binding the edge goes to, or `None` to drop it. Only Everyday edges
/// change: dropped while Everyday Dictation is off; a press just after a
/// Medical start takes that recording over; and while a taken-over recording
/// runs, its edges go to the Medical shortcut that owns it.
pub fn route<'a>(app: &AppHandle, binding_id: &'a str, is_pressed: bool) -> Option<&'a str> {
    if binding_id != EVERYDAY_BINDING {
        return Some(binding_id);
    }
    let settings = get_settings(app);
    if settings.everyday_model.is_empty() {
        debug!("Everyday Dictation is off; ignoring its shortcut");
        return None;
    }
    let recording = app
        .try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|rm| rm.is_recording());
    if recording && TAKEN_OVER.load(Ordering::SeqCst) {
        return Some(MEDICAL_BINDING);
    }
    let since_start = STARTED_AT.lock().unwrap().map(|at| at.elapsed());
    if !is_pressed || !takes_over(current(), recording, since_start) {
        return Some(binding_id);
    }
    info!("Everyday Dictation takes over the recording Ctrl + Windows started");
    TAKEN_OVER.store(true, Ordering::SeqCst);
    set_current(app, DictationMode::Everyday);
    if let Some(coordinator) = app.try_state::<crate::TranscriptionCoordinator>() {
        coordinator.take_over(settings.everyday_shortcut_activation);
    }
    if let Some(tm) = app.try_state::<Arc<TranscriptionManager>>() {
        start_loading(app, tm.inner(), &settings.everyday_model);
    }
    None
}

/// Starts loading `model` in the background unless it is already loaded.
/// Returns whether a load was started (a started load reports its own
/// failure).
pub fn start_loading(app: &AppHandle, tm: &Arc<TranscriptionManager>, model: &str) -> bool {
    let selected = get_settings(app).selected_model;
    let current = tm.get_current_model();
    // The usual case, MedASR with nothing else loaded: Handy's own path.
    if model == selected && current.as_deref().is_none_or(|m| m == model) {
        return tm.initiate_model_load(true);
    }
    if is_loaded(tm, model) {
        return false;
    }
    let tm = Arc::clone(tm);
    let model = model.to_string();
    std::thread::spawn(move || {
        if let Err(e) = switch_to(&tm, &model) {
            error!("Failed to load model {}: {}", model, e);
            tm.raise_model_load_failed(&model, &e);
        }
    });
    true
}

/// Called after recording stops, before transcribing: makes sure the
/// dictation's own model is the one in memory, waiting for a load in
/// progress.
pub fn ensure_model(tm: &Arc<TranscriptionManager>, model: &str) {
    if model.is_empty() {
        return;
    }
    if let Err(e) = switch_to(tm, model) {
        error!("Failed to load model {}: {}", model, e);
        tm.raise_model_load_failed(model, &e);
    }
}

fn is_loaded(tm: &TranscriptionManager, model: &str) -> bool {
    tm.is_model_loaded() && tm.get_current_model().as_deref() == Some(model)
}

/// Loads `model` unless it is loaded, first waiting for any other load to
/// finish (only one runs at a time).
fn switch_to(tm: &TranscriptionManager, model: &str) -> anyhow::Result<()> {
    loop {
        if is_loaded(tm, model) {
            return Ok(());
        }
        if let Some(_loading) = tm.try_start_loading() {
            debug!("Switching the loaded model to {}", model);
            return tm.load_model(model);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Turns Everyday Dictation on with `model` (one of [`EVERYDAY_MODELS`]), or
/// off with an empty string. Turning it off sends the microphone button back
/// to Medical Dictation.
#[tauri::command]
#[specta::specta]
pub fn change_everyday_model_setting(app: AppHandle, model: String) -> Result<(), String> {
    if !model.is_empty() && !EVERYDAY_MODELS.contains(&model.as_str()) {
        return Err(format!("Not an Everyday Dictation model: {model}"));
    }
    let mut settings = get_settings(&app);
    if model.is_empty() {
        settings.mic_button_mode = DictationMode::Medical;
    }
    settings.everyday_model = model;
    write_settings(&app, settings);
    Ok(())
}

/// Sets which dictation the microphone's record button starts.
#[tauri::command]
#[specta::specta]
pub fn change_mic_button_mode_setting(app: AppHandle, mode: DictationMode) {
    let mut settings = get_settings(&app);
    settings.mic_button_mode = mode;
    write_settings(&app, settings);
}

/// Sets how the Everyday Dictation shortcut starts and stops dictation,
/// apart from the Medical one.
#[tauri::command]
#[specta::specta]
pub fn change_everyday_shortcut_activation_setting(
    app: AppHandle,
    activation: crate::settings::ShortcutActivation,
) {
    let mut settings = get_settings(&app);
    settings.everyday_shortcut_activation = activation;
    write_settings(&app, settings);
}

/// Turns Everyday Dictation's spoken punctuation on or off.
#[tauri::command]
#[specta::specta]
pub fn change_everyday_spoken_punctuation_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.everyday_spoken_punctuation = enabled;
    write_settings(&app, settings);
}

/// Turns Medical Dictation's Auto Punctuation on or off.
#[tauri::command]
#[specta::specta]
pub fn change_medical_auto_punctuation_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.medical_auto_punctuation = enabled;
    write_settings(&app, settings);
}

/// Saves the replacement pairs from the Auto Text tab, in order.
#[tauri::command]
#[specta::specta]
pub fn change_replacements_setting(app: AppHandle, pairs: Vec<crate::replacements::Replacement>) {
    let mut settings = get_settings(&app);
    settings.replacements = pairs;
    write_settings(&app, settings);
}

/// What `text` becomes with `pairs`, for the Auto Text tab's "Try it" box.
/// Nothing is saved or pasted.
#[tauri::command]
#[specta::specta]
pub fn preview_replacements(text: String, pairs: Vec<crate::replacements::Replacement>) -> String {
    crate::replacements::apply(&text, &pairs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shortcut_has_its_mode() {
        assert_eq!(mode_for_binding("transcribe"), DictationMode::Medical);
        assert_eq!(mode_for_binding(EVERYDAY_BINDING), DictationMode::Everyday);
        // Everything else (the floating microphone, the CLI) is Medical.
        assert_eq!(
            mode_for_binding("transcribe_with_post_process"),
            DictationMode::Medical
        );
        for mode in [DictationMode::Medical, DictationMode::Everyday] {
            assert_eq!(mode_for_binding(binding_for(mode)), mode);
        }
    }

    #[test]
    fn each_mode_has_its_model() {
        let settings = AppSettings {
            selected_model: "medasr".into(),
            everyday_model: EVERYDAY_MODELS[0].into(),
            ..crate::settings::get_default_settings()
        };
        assert_eq!(model_for(&settings, DictationMode::Medical), "medasr");
        assert_eq!(
            model_for(&settings, DictationMode::Everyday),
            EVERYDAY_MODELS[0]
        );
    }

    #[test]
    fn everyday_dictation_starts_off() {
        let settings = crate::settings::get_default_settings();
        assert_eq!(model_for(&settings, DictationMode::Everyday), "");
        assert_eq!(settings.mic_button_mode, DictationMode::Medical);
        assert_eq!(
            settings.bindings[EVERYDAY_BINDING].current_binding,
            if cfg!(target_os = "windows") {
                "ctrl+shift+win"
            } else {
                "ctrl+alt+e"
            }
        );
    }

    #[test]
    fn settings_saved_before_everyday_dictation_get_it_off() {
        let raw = serde_json::json!({ "bindings": {} });
        let settings: AppSettings = serde_json::from_value(raw).unwrap();
        assert_eq!(settings.everyday_model, "");
        assert_eq!(settings.mic_button_mode, DictationMode::Medical);
        assert!(settings.everyday_spoken_punctuation);
        assert!(!settings.medical_auto_punctuation);
    }

    #[test]
    fn the_everyday_models_are_in_the_catalog() {
        for id in EVERYDAY_MODELS {
            assert!(
                crate::catalog::CATALOG.iter().any(|m| m.id == id),
                "{id} is not offered by the catalog"
            );
        }
    }

    #[test]
    fn only_cohere_transcribe_2_writes_clean_text() {
        assert_eq!(transcript_style("cohere_v2"), TranscriptStyle::Clean);
        assert_eq!(transcript_style("medasr"), TranscriptStyle::Default);
        assert_eq!(transcript_style("cohere"), TranscriptStyle::Default);
        assert_eq!(transcript_style("whisper"), TranscriptStyle::Default);
    }

    #[test]
    fn an_everyday_press_takes_over_only_a_medical_recording_just_begun() {
        let soon = Some(Duration::from_millis(80));
        let late = Some(Duration::from_millis(900));
        assert!(takes_over(DictationMode::Medical, true, soon));
        // Too late: Medical Dictation was meant, and keeps going.
        assert!(!takes_over(DictationMode::Medical, true, late));
        // Nothing recording: the press starts Everyday Dictation normally.
        assert!(!takes_over(DictationMode::Medical, false, soon));
        assert!(!takes_over(DictationMode::Medical, false, None));
        // Already Everyday.
        assert!(!takes_over(DictationMode::Everyday, true, soon));
    }
}
