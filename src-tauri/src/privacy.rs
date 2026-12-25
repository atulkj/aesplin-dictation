//! Aesplin: what a dictation leaves behind on this PC.
//!
//! - Each dictation mode decides whether its dictations keep their text and
//!   audio in History, only their text, or nothing at all:
//!   `medical_keep_dictations` for Medical Dictation and `keep_dictations`
//!   (the one setting before there were two modes) for Everyday Dictation.
//!   With nothing kept, no audio file is written and no History row is saved,
//!   even when transcription fails. Medical Dictation keeps nothing by
//!   default, on every copy, since its dictations are about patients. Everyday
//!   Dictation keeps text only, or nothing on a portable copy, since that
//!   carries its unencrypted data folder wherever the USB stick goes.
//! - The last dictation, of either mode, is held in memory for 10 minutes and
//!   never saved, so that it can be pasted again (see `paste_last`). So is the
//!   recording of a dictation that was discarded or couldn't be written, so
//!   that it can be brought back (see `bring_back`).
//! - `delete_all_history` forgets both, and empties History and the
//!   recordings folder now.
//! - On Windows, text Aesplin puts on the clipboard is marked so that it stays
//!   out of clipboard history (Win+V) and cloud clipboard sync. It is not
//!   hidden from clipboard monitors, which remote-desktop and Citrix clients
//!   use to carry a paste into the remote session.
//! - Dictated text goes only into the app at the cursor. Handy can also send
//!   it to a cloud AI service (post-processing), a program in the hooks
//!   folder, or an external paste script. Aesplin has no setting for any of
//!   them, and `TEXT_STAYS_LOCAL` keeps all three off even if the settings
//!   file is edited by hand.
//! - Dictated text stays out of the log. The typing library logs every
//!   character it types, so its lines below a warning are dropped. Logs from
//!   before that (`OLD_LOG_NAME`) may hold dictations and are deleted at start.
//! - A portable copy that can't create its `Data` folder (a read-only folder
//!   or stick) stops with a message, instead of quietly using the PC's own
//!   storage and settings, where dictations would be kept by that copy's
//!   rules (`stop_portable_without_data`).

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};

use crate::dictation_modes::DictationMode;
use crate::managers::history::HistoryManager;
use crate::settings::{get_settings, write_settings, AppSettings, PasteMethod};

/// Dictated text never goes to a cloud service or another program: Handy's
/// AI post-processing, transcription hook and external paste script are off.
pub const TEXT_STAYS_LOCAL: bool = true;

/// The log target of the library behind the Direct paste method. At debug
/// level, which Aesplin's log file keeps, it logs every character it types.
pub const TYPING_LIBRARY: &str = "enigo";
/// The log file, without its extension.
pub const LOG_NAME: &str = "aesplin";
/// The log file up to 0.5.0, which may hold text typed with Direct.
const OLD_LOG_NAME: &str = "handy";

/// Deletes the logs that may hold dictated text.
pub fn delete_old_logs(app: &AppHandle) {
    if let Ok(dir) = crate::portable::app_log_dir(app) {
        delete_logs_named(&dir, OLD_LOG_NAME);
    }
}

/// Deletes `name.log` and its rotated copies (`name_<date>.log`) in `dir`.
fn delete_logs_named(dir: &Path, name: &str) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    for path in files.flatten().map(|file| file.path()) {
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let rest = file_name.strip_prefix(name);
        if rest.is_some_and(|rest| rest.starts_with(['.', '_']) && rest.contains(".log")) {
            if let Err(e) = std::fs::remove_file(&path) {
                log::warn!("Could not delete an old log: {e}");
            }
        }
    }
}

/// A dictation's audio file, deleted unless a History entry takes it: History
/// would never show or delete one without an entry.
pub struct UnsavedAudio(pub Option<std::path::PathBuf>);

impl Drop for UnsavedAudio {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Switches off, in settings just read, the Handy features that would pass
/// dictated text on. Not saved, so nothing in the settings file changes.
pub fn keep_text_local(settings: &mut AppSettings) {
    if !TEXT_STAYS_LOCAL {
        return;
    }
    settings.post_process_enabled = false;
    if settings.paste_method == PasteMethod::ExternalScript {
        settings.paste_method = PasteMethod::CtrlV;
    }
}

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

/// Stops a portable copy that can't create its `Data` folder, before anything
/// is read or saved. Called from `portable::init`, before Tauri starts, so
/// the message is a plain Windows message box.
pub fn stop_portable_without_data(data_dir: &Path, error: &std::io::Error) -> ! {
    let message = format!(
        "Aesplin Dictation can't start from this folder.\n\n\
         This is a portable copy, but it can't create its Data folder at {} ({error}).\n\n\
         Move the Aesplin Dictation folder somewhere you can save files, such as \
         Documents or a USB stick that isn't write-protected, then start it again. \
         Nothing was saved on this PC.",
        data_dir.display()
    );
    eprintln!("[portable] {message}");
    #[cfg(target_os = "windows")]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        // SAFETY: both strings outlive the call, and no owner window is needed.
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(message),
                &HSTRING::from("Aesplin Dictation"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    std::process::exit(1);
}

/// Everyday Dictation's default: text but not audio, which is the more
/// identifying of the two; nothing at all on a portable copy.
pub fn default_keep_dictations() -> KeepDictations {
    if crate::portable::is_portable() {
        KeepDictations::Nothing
    } else {
        KeepDictations::TextOnly
    }
}

/// Medical Dictation's default, also for installs from before the modes had
/// their own setting: nothing.
pub fn default_medical_keep_dictations() -> KeepDictations {
    KeepDictations::Nothing
}

/// What a dictation in `mode` keeps in History.
pub fn keep_dictations(settings: &AppSettings, mode: DictationMode) -> KeepDictations {
    match mode {
        DictationMode::Medical => settings.medical_keep_dictations,
        DictationMode::Everyday => settings.keep_dictations,
    }
}

/// Sets what each dictation in `mode` keeps in History.
#[tauri::command]
#[specta::specta]
pub fn change_keep_dictations_setting(app: AppHandle, mode: DictationMode, keep: KeepDictations) {
    let mut settings = get_settings(&app);
    match mode {
        DictationMode::Medical => settings.medical_keep_dictations = keep,
        DictationMode::Everyday => settings.keep_dictations = keep,
    }
    write_settings(&app, settings);
}

/// Deletes every History entry and every file in the recordings folder, and
/// forgets the last dictation and the last discarded recording.
#[tauri::command]
#[specta::specta]
pub async fn delete_all_history(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
) -> Result<(), String> {
    // First, so that they are gone even if deleting History fails.
    crate::paste_last::forget(&app);
    crate::bring_back::forget(&app);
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

/// Puts `text` on this Mac's clipboard, kept out of clipboard history and off
/// the doctor's other Apple devices.
#[cfg(target_os = "macos")]
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardContentsOptions, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    /// What clipboard histories look for before they keep a copy, as agreed on
    /// nspasteboard.org. macOS's own looks for the second.
    const DO_NOT_KEEP: [&str; 2] = [
        "org.nspasteboard.TransientType",
        "org.nspasteboard.ConcealedType",
    ];
    let clipboard = NSPasteboard::generalPasteboard();
    clipboard.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    for mark in DO_NOT_KEEP {
        clipboard.setString_forType(&NSString::new(), &NSString::from_str(mark));
    }
    // SAFETY: the type's name is a constant.
    let written =
        clipboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    written
        .then_some(())
        .ok_or_else(|| "Failed to write to clipboard".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_old_logs_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let cases = [
            ("handy.log", false),
            ("handy_2026-12-14_10-00-00.log", false),
            ("aesplin.log", true),
            ("handy-notes.txt", true),
            ("handyman.log", true),
        ];
        for (name, _) in cases {
            std::fs::write(dir.path().join(name), "text").unwrap();
        }
        delete_logs_named(dir.path(), OLD_LOG_NAME);
        for (name, kept) in cases {
            assert_eq!(dir.path().join(name).exists(), kept, "{name}");
        }
    }

    #[test]
    fn dictated_text_is_never_passed_on() {
        // A settings file edited by hand to turn Handy's features back on.
        let mut settings = AppSettings {
            post_process_enabled: true,
            paste_method: PasteMethod::ExternalScript,
            ..crate::settings::get_default_settings()
        };
        keep_text_local(&mut settings);
        assert!(!settings.post_process_enabled);
        assert_eq!(settings.paste_method, PasteMethod::CtrlV);

        // Aesplin's own paste methods are left as chosen.
        for method in [
            PasteMethod::CtrlV,
            PasteMethod::ShiftInsert,
            PasteMethod::Direct,
        ] {
            let mut settings = AppSettings {
                paste_method: method,
                ..crate::settings::get_default_settings()
            };
            keep_text_local(&mut settings);
            assert_eq!(settings.paste_method, method);
        }
    }

    #[test]
    fn only_text_and_audio_writes_audio() {
        assert!(KeepDictations::TextAndAudio.audio());
        assert!(!KeepDictations::TextOnly.audio());
        assert!(!KeepDictations::Nothing.audio());
    }

    #[test]
    fn an_installed_copy_keeps_everyday_text_but_not_audio() {
        // Tests never run as a portable copy.
        assert_eq!(default_keep_dictations(), KeepDictations::TextOnly);
    }

    #[test]
    fn settings_saved_before_this_option_get_the_defaults() {
        let raw = serde_json::json!({ "bindings": {} });
        let settings: AppSettings = serde_json::from_value(raw).unwrap();
        assert_eq!(settings.keep_dictations, default_keep_dictations());
        assert_eq!(settings.medical_keep_dictations, KeepDictations::Nothing);
    }

    #[test]
    fn medical_keeps_nothing_after_an_update_while_everyday_keeps_its_choice() {
        // A store from v0.3.0, when one setting covered both modes.
        let raw = serde_json::json!({ "bindings": {}, "keep_dictations": "text_and_audio" });
        let settings: AppSettings = serde_json::from_value(raw).unwrap();
        assert_eq!(
            keep_dictations(&settings, DictationMode::Medical),
            KeepDictations::Nothing
        );
        assert_eq!(
            keep_dictations(&settings, DictationMode::Everyday),
            KeepDictations::TextAndAudio
        );
    }

    #[test]
    fn each_mode_reads_its_own_setting() {
        let mut settings = crate::settings::get_default_settings();
        settings.medical_keep_dictations = KeepDictations::TextOnly;
        settings.keep_dictations = KeepDictations::Nothing;
        assert_eq!(
            keep_dictations(&settings, DictationMode::Medical),
            KeepDictations::TextOnly
        );
        assert_eq!(
            keep_dictations(&settings, DictationMode::Everyday),
            KeepDictations::Nothing
        );
    }
}
