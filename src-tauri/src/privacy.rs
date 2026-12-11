//! Aesplin: what a dictation leaves behind on this PC.
//!
//! - `keep_dictations` decides whether a dictation keeps its text and audio in
//!   History, only its text, or nothing at all. With nothing kept, no audio
//!   file is written and no History row is saved, even when transcription
//!   fails. A portable copy keeps nothing by default, since it carries its
//!   unencrypted data folder wherever the USB stick goes.
//! - `delete_all_history` empties History and the recordings folder now.
//! - On Windows, text Aesplin puts on the clipboard is marked so that it stays
//!   out of clipboard history (Win+V) and cloud clipboard sync. It is not
//!   hidden from clipboard monitors, which remote-desktop and Citrix clients
//!   use to carry a paste into the remote session.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};

use crate::managers::history::HistoryManager;
use crate::settings::{get_settings, write_settings};

/// What a dictation keeps in History.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeepDictations {
    TextAndAudio,
    TextOnly,
    Nothing,
}

impl KeepDictations {
    /// Whether to write the dictation's audio file.
    pub fn audio(self) -> bool {
        self == Self::TextAndAudio
    }
}

/// Text but not audio, which is the more identifying of the two; nothing at
/// all on a portable copy.
pub fn default_keep_dictations() -> KeepDictations {
    if crate::portable::is_portable() {
        KeepDictations::Nothing
    } else {
        KeepDictations::TextOnly
    }
}

pub fn keep_dictations(app: &AppHandle) -> KeepDictations {
    get_settings(app).keep_dictations
}

/// Sets what each dictation keeps in History.
#[tauri::command]
#[specta::specta]
pub fn change_keep_dictations_setting(app: AppHandle, keep: KeepDictations) {
    let mut settings = get_settings(&app);
    settings.keep_dictations = keep;
    write_settings(&app, settings);
}

/// Deletes every History entry and every file in the recordings folder.
#[tauri::command]
#[specta::specta]
pub async fn delete_all_history(
    history_manager: State<'_, Arc<HistoryManager>>,
) -> Result<(), String> {
    history_manager.delete_all().map_err(|e| e.to_string())
}

/// Puts `text` on the clipboard, kept out of clipboard history and cloud sync.
#[cfg(target_os = "windows")]
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    use arboard::SetExtWindows;

    arboard::Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard
                .set()
                .exclude_from_history()
                .exclude_from_cloud()
                .text(text)
        })
        .map_err(|e| format!("Failed to write to clipboard: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_and_audio_writes_audio() {
        assert!(KeepDictations::TextAndAudio.audio());
        assert!(!KeepDictations::TextOnly.audio());
        assert!(!KeepDictations::Nothing.audio());
    }

    #[test]
    fn an_installed_copy_keeps_text_but_not_audio() {
        // Tests never run as a portable copy.
        assert_eq!(default_keep_dictations(), KeepDictations::TextOnly);
    }

    #[test]
    fn settings_saved_before_this_option_get_the_default() {
        let raw = serde_json::json!({ "bindings": {} });
        let settings: crate::settings::AppSettings = serde_json::from_value(raw).unwrap();
        assert_eq!(settings.keep_dictations, default_keep_dictations());
    }
}
