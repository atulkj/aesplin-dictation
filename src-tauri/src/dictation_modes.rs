//! Aesplin: two dictation modes, each with its own shortcut and model.
//!
//! - **Medical Dictation** is the `transcribe` shortcut (Ctrl + Windows) and
//!   uses the selected model, MedASR, with the medical formatter.
//! - **Everyday Dictation** is the `transcribe_everyday` shortcut (Alt +
//!   Windows) and uses `everyday_model`, a general model for letters,
//!   emails and greetings. It is off while `everyday_model` is empty, and its
//!   shortcut then does nothing.
//!
//! One mode's model is in memory at a time (with MedASR's, `second_typist`'s
//! can be). Starting a dictation loads its mode's model in the background
//! while the person speaks; stopping waits for it.
//! If the other mode's model is still loading when a dictation starts, the
//! recording is not decoded live: it is transcribed after stopping, by its
//! own model and with its own formatting (`may_decode_live`).
//! `selected_model` never changes, so startup and the setup screen still see
//! MedASR.
//!
//! Each shortcut has its own toggle-or-hold setting: `shortcut_activation`
//! for Medical, `everyday_shortcut_activation` for Everyday (the microphone
//! button has a third, `mic_button_activation`).
//!
//! Neither default shortcut contains the other, so the order the keys are
//! pressed in never decides which dictation starts. (Everyday used to be
//! Ctrl + Shift + Windows, which contains Ctrl + Windows; settings still on
//! it move to Alt + Windows, see `settings::apply_settings_migrations`.)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use log::{debug, error};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Emitter};
use transcribe_cpp::TranscriptStyle;

use crate::managers::transcription::TranscriptionManager;
use crate::settings::{get_settings, write_settings, AppSettings};

/// The Everyday Dictation shortcut's id. Medical Dictation is `transcribe`.
pub const EVERYDAY_BINDING: &str = "transcribe_everyday";
const MEDICAL_BINDING: &str = "transcribe";

/// Everyday Dictation's default shortcut on Windows and Macs. It shares no chord
/// with Medical Dictation's Ctrl + Windows, or Control + Command.
pub const EVERYDAY_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "option+command"
} else {
    "alt+win"
};
/// The default before v0.5.0, which contained Ctrl + Windows.
const OLD_EVERYDAY_SHORTCUT: &str = "ctrl+shift+win";

/// The two general models Everyday Dictation offers: Light, then Better.
pub const EVERYDAY_MODELS: [&str; 2] = [
    "handy-computer/cohere-transcribe-2.0-nano-gguf/cohere-transcribe-2.0-nano-Q8_0.gguf",
    "handy-computer/cohere-transcribe-2.0-gguf/cohere-transcribe-2.0-Q8_0.gguf",
];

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

/// The current (or last) dictation's mode.
static EVERYDAY_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn mode_for_binding(binding_id: &str) -> DictationMode {
    if binding_id == EVERYDAY_BINDING {
        DictationMode::Everyday
    } else {
        DictationMode::Medical
    }
}

pub fn binding_for(mode: DictationMode) -> &'static str {
    match mode {
        DictationMode::Medical => MEDICAL_BINDING,
        DictationMode::Everyday => EVERYDAY_BINDING,
    }
}

/// Moves an Everyday shortcut still on the old default, and the default that
/// Reset goes back to, to the new one. A shortcut the person chose themselves
/// is kept. Returns whether anything changed.
pub fn move_off_old_everyday_shortcut(settings: &mut AppSettings) -> bool {
    let Some(binding) = settings.bindings.get_mut(EVERYDAY_BINDING) else {
        return false;
    };
    let mut moved = false;
    for shortcut in [&mut binding.current_binding, &mut binding.default_binding] {
        if shortcut == OLD_EVERYDAY_SHORTCUT {
            *shortcut = EVERYDAY_SHORTCUT.to_string();
            moved = true;
        }
    }
    moved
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
    if mode == DictationMode::Everyday {
        crate::second_typist::unload(); // It goes with MedASR.
    }
    model_for(&get_settings(app), mode)
}

/// Whether a shortcut edge should reach the coordinator: Everyday
/// Dictation's shortcut does nothing while it is off.
pub fn accepts(app: &AppHandle, binding_id: &str) -> bool {
    if binding_id == EVERYDAY_BINDING && get_settings(app).everyday_model.is_empty() {
        debug!("Everyday Dictation is off; ignoring its shortcut");
        return false;
    }
    true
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

/// Whether the `loaded` model may decode a dictation that uses `wanted` while
/// it is being recorded. The live decode keeps the loaded model's formatting
/// rules to the end, so another mode's model would format this text wrongly.
/// `loaded` is empty when no model is.
pub fn may_decode_live(loaded: &str, wanted: &str) -> bool {
    !loaded.is_empty() && loaded == wanted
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
    fn only_the_dictations_own_model_decodes_live() {
        let everyday = EVERYDAY_MODELS[0];
        assert!(may_decode_live("medasr", "medasr"));
        assert!(may_decode_live(everyday, everyday));
        // Ctrl+Win while the everyday model loads, and the reverse at launch.
        assert!(!may_decode_live(everyday, "medasr"));
        assert!(!may_decode_live("medasr", everyday));
        // The load failed, or hasn't begun.
        assert!(!may_decode_live("", "medasr"));
        assert!(!may_decode_live("", ""));
    }

    #[test]
    fn everyday_dictation_starts_off() {
        let settings = crate::settings::get_default_settings();
        assert_eq!(model_for(&settings, DictationMode::Everyday), "");
        assert_eq!(settings.mic_button_mode, DictationMode::Medical);
        assert_eq!(
            settings.bindings[EVERYDAY_BINDING].current_binding,
            if cfg!(target_os = "windows") {
                "alt+win"
            } else if cfg!(target_os = "macos") {
                "option+command"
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
    fn the_old_everyday_shortcut_moves_but_a_chosen_one_stays() {
        let mut settings = crate::settings::get_default_settings();
        let binding = settings.bindings.get_mut(EVERYDAY_BINDING).unwrap();
        binding.current_binding = OLD_EVERYDAY_SHORTCUT.to_string();
        binding.default_binding = OLD_EVERYDAY_SHORTCUT.to_string();
        assert!(move_off_old_everyday_shortcut(&mut settings));
        assert_eq!(
            settings.bindings[EVERYDAY_BINDING].current_binding,
            EVERYDAY_SHORTCUT
        );
        // Moved once: nothing more to do.
        assert!(!move_off_old_everyday_shortcut(&mut settings));

        let binding = settings.bindings.get_mut(EVERYDAY_BINDING).unwrap();
        binding.current_binding = "f9".to_string();
        binding.default_binding = OLD_EVERYDAY_SHORTCUT.to_string();
        assert!(move_off_old_everyday_shortcut(&mut settings));
        let binding = &settings.bindings[EVERYDAY_BINDING];
        assert_eq!(binding.current_binding, "f9");
        assert_eq!(binding.default_binding, EVERYDAY_SHORTCUT);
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
}
