//! Shared shortcut event handling logic
//!
//! This module contains the common logic for handling shortcut events,
//! used by both the Tauri and handy-keys implementations.

use log::warn;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

use crate::actions::ACTION_MAP;
use crate::managers::audio::AudioRecordingManager;
use crate::settings::{get_settings, AppSettings, ShortcutActivation};
use crate::transcription_coordinator::is_transcribe_binding;
use crate::TranscriptionCoordinator;

/// Aesplin: the microphone button and the Everyday Dictation shortcut each
/// have their own activation setting; the floating microphone follows the
/// Medical Dictation shortcut. The floating microphone and the microphone
/// button are pressed on purpose, so a single click or press starts and stops
/// dictation there; double-tapping is only for the keyboard shortcuts.
fn activation_for_source(
    settings: &AppSettings,
    binding_id: &str,
    source: &str,
) -> ShortcutActivation {
    let setting = if source == crate::mic_button::SOURCE {
        crate::mic_button::activation(settings)
    } else if binding_id == crate::dictation_modes::EVERYDAY_BINDING {
        settings.everyday_shortcut_activation
    } else {
        settings.shortcut_activation
    };
    let is_button = source == crate::floating_mic::SOURCE || source == crate::mic_button::SOURCE;
    if is_button && setting == ShortcutActivation::HoldOrDoubleTap {
        ShortcutActivation::HoldOrToggle
    } else {
        setting
    }
}

/// Handle a shortcut event from either implementation.
///
/// This function contains the shared logic for:
/// - Looking up the action in ACTION_MAP
/// - Handling the cancel binding (only fires when recording)
/// - Routing transcribe bindings to the coordinator, which applies the
///   configured activation mode (toggle / push-to-talk / hold-or-toggle)
///
/// # Arguments
/// * `app` - The Tauri app handle
/// * `binding_id` - The ID of the binding (e.g., "transcribe", "cancel")
/// * `hotkey_string` - The string representation of the hotkey
/// * `is_pressed` - Whether this is a key press (true) or release (false)
pub fn handle_shortcut_event(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    is_pressed: bool,
) {
    // Aesplin: Everyday Dictation's shortcut when it is off, or pressed as
    // part of the Ctrl + Windows chord (see `dictation_modes`). Its edges keep
    // Everyday's activation even when routed to the Medical shortcut.
    let pressed_binding = binding_id;
    let Some(binding_id) = crate::dictation_modes::route(app, binding_id, is_pressed) else {
        return;
    };

    let settings = get_settings(app);

    // Transcribe bindings are handled by the coordinator.
    if is_transcribe_binding(binding_id) {
        if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
            coordinator.send_input(
                binding_id,
                hotkey_string,
                is_pressed,
                activation_for_source(&settings, pressed_binding, hotkey_string),
                std::time::Duration::from_millis(settings.hold_threshold_ms),
            );
        } else {
            warn!("TranscriptionCoordinator is not initialized");
        }
        return;
    }

    let Some(action) = ACTION_MAP.get(binding_id) else {
        warn!(
            "No action defined in ACTION_MAP for shortcut ID '{}'. Shortcut: '{}', Pressed: {}",
            binding_id, hotkey_string, is_pressed
        );
        return;
    };

    // Cancel binding: only fires when recording and key is pressed
    if binding_id == "cancel" {
        let audio_manager = app.state::<Arc<AudioRecordingManager>>();
        if audio_manager.is_recording() && is_pressed {
            action.start(app, binding_id, hotkey_string);
        }
        return;
    }

    // Remaining bindings (e.g. "test") use simple start/stop on press/release.
    if is_pressed {
        action.start(app, binding_id, hotkey_string);
    } else {
        action.stop(app, binding_id, hotkey_string);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(shortcut: ShortcutActivation, mic_button: ShortcutActivation) -> AppSettings {
        AppSettings {
            shortcut_activation: shortcut,
            mic_button_activation: mic_button,
            ..crate::settings::get_default_settings()
        }
    }

    #[test]
    fn buttons_toggle_on_a_single_click_when_the_keyboard_double_taps() {
        let mode = ShortcutActivation::HoldOrDoubleTap;
        let s = settings(mode, mode);
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::floating_mic::SOURCE),
            ShortcutActivation::HoldOrToggle
        );
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::mic_button::SOURCE),
            ShortcutActivation::HoldOrToggle
        );
        assert_eq!(activation_for_source(&s, "transcribe", "ctrl+win"), mode);
        // The floating microphone follows any other shortcut choice.
        let s = settings(ShortcutActivation::PushToTalk, mode);
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::floating_mic::SOURCE),
            ShortcutActivation::PushToTalk
        );
    }

    #[test]
    fn the_microphone_button_has_its_own_setting() {
        // Shortcut toggles, microphone button is held.
        let s = settings(ShortcutActivation::Toggle, ShortcutActivation::PushToTalk);
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::mic_button::SOURCE),
            ShortcutActivation::PushToTalk
        );
        assert_eq!(
            activation_for_source(&s, "transcribe", "ctrl+win"),
            ShortcutActivation::Toggle
        );
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::floating_mic::SOURCE),
            ShortcutActivation::Toggle
        );
    }

    #[test]
    fn the_microphone_button_defaults_to_hold_or_tap_once() {
        assert_eq!(
            crate::settings::get_default_settings().mic_button_activation,
            ShortcutActivation::HoldOrToggle
        );
    }

    #[test]
    fn the_everyday_shortcut_has_its_own_setting() {
        // AJ's choice: Medical toggles, Everyday is held.
        let s = AppSettings {
            everyday_shortcut_activation: ShortcutActivation::PushToTalk,
            ..settings(ShortcutActivation::Toggle, ShortcutActivation::HoldOrToggle)
        };
        let everyday = crate::dictation_modes::EVERYDAY_BINDING;
        assert_eq!(
            activation_for_source(&s, everyday, "ctrl+shift+win"),
            ShortcutActivation::PushToTalk
        );
        assert_eq!(
            activation_for_source(&s, "transcribe", "ctrl+win"),
            ShortcutActivation::Toggle
        );
        // The floating microphone follows Medical Dictation's shortcut.
        assert_eq!(
            activation_for_source(&s, "transcribe", crate::floating_mic::SOURCE),
            ShortcutActivation::Toggle
        );
        // The microphone button keeps its own setting, whichever dictation
        // it starts.
        assert_eq!(
            activation_for_source(&s, everyday, crate::mic_button::SOURCE),
            ShortcutActivation::HoldOrToggle
        );
    }
}
