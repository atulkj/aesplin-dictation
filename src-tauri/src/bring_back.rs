//! Bring back a discarded dictation, or try a failed one again.
//!
//! - A recording that is discarded, while listening or while it is being
//!   written, or that couldn't be written, is held in memory: one of either
//!   mode, for `HOLD_FOR` after it was dictated. The next one replaces it. It
//!   goes on quit, on Delete all history, and once it has been written.
//! - The audio is never saved, logged or sent to a window. The menu gets only
//!   its mode and time.
//! - Bringing it back runs the same code as a dictation that has just stopped
//!   (`TranscribeAction::stop`), from its audio to the paste, with its own
//!   mode's model and History rules. It waits for nothing: the coordinator
//!   takes it only when no dictation is in progress, and then holds back the
//!   next one as it would for any dictation.
//! - A recording discarded within its first second of speech isn't held, nor
//!   is a tap of the shortcut by mistake. Nor is one with over `LONGEST` of
//!   speech, which would be about 115 MB.
//! - Esc is left to the app in use. It used to discard the dictation, and
//!   never reached the EMR. A discard shortcut other than Esc still works.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use log::warn;
use tauri::{AppHandle, Manager};

use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::card::{self, Card, CardButton, CardText, Message};
use crate::dictation_modes::{self, DictationMode};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::paste_last::{self, MenuEntry};
use crate::settings::AppSettings;
use crate::tray;
use crate::tray_i18n::TrayStrings;
use crate::TranscriptionCoordinator;

/// The menu item's id.
pub const MENU_ID: &str = "bring_back_recording";
/// How bringing one back names itself to `TranscribeAction::stop`.
pub const SOURCE: &str = "bring-back";

/// How long a recording is held.
const HOLD_FOR: Duration = Duration::from_secs(10 * 60);
/// How long the "Discarded" card stays.
const CARD_FOR: Duration = Duration::from_secs(10);
const SHORTEST: usize = WHISPER_SAMPLE_RATE as usize;
const LONGEST: usize = 30 * 60 * WHISPER_SAMPLE_RATE as usize;

/// No `Debug` or `Serialize`, so the audio can't be logged or sent by accident.
pub struct Recording {
    samples: Vec<f32>,
    mode: DictationMode,
    /// Too short to be a dictation, whatever its samples were padded to.
    slip: bool,
    since: Instant,
    /// When it was dictated, such as "2:14 PM".
    time: String,
}

impl Recording {
    /// A recording that has just stopped, after `recorded`.
    pub fn new(samples: Vec<f32>, mode: DictationMode, recorded: Duration) -> Self {
        Self {
            slip: samples.len() < SHORTEST || recorded < card::SHORTEST_DICTATION,
            samples,
            mode,
            since: Instant::now(),
            time: chrono::Local::now().format("%-I:%M %p").to_string(),
        }
    }

    fn expired(&self, now: Instant) -> bool {
        now.duration_since(self.since) >= HOLD_FOR
    }
}

static HELD: Mutex<Option<Recording>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Recording>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts `recording` in `held` if it is worth holding, and says whether it did.
/// One that is too short leaves an earlier one alone.
fn replace(held: &mut Option<Recording>, recording: Recording, now: Instant) -> bool {
    if recording.slip {
        return false;
    }
    *held = Some(recording).filter(|r| r.samples.len() <= LONGEST && !r.expired(now));
    held.is_some()
}

fn hold(app: &AppHandle, recording: Recording) -> bool {
    let left = HOLD_FOR.saturating_sub(recording.since.elapsed());
    let kept = {
        let mut held = held();
        !paste_last::was_forgotten(recording.since) && replace(&mut held, recording, Instant::now())
    };
    if kept {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(left).await;
            // A newer recording has its own timer.
            if held().take_if(|r| r.expired(Instant::now())).is_some() {
                tray::update_tray_menu(&app);
            }
        });
    }
    tray::update_tray_menu(app);
    kept
}

/// Holds a discarded dictation, and offers it on the card.
pub fn discard(app: &AppHandle, recording: Recording) {
    let message = match recording.mode {
        DictationMode::Medical => Message::DiscardedMedical,
        DictationMode::Everyday => Message::DiscardedEveryday,
    };
    if hold(app, recording) {
        let card = Card {
            text: CardText::Message(message),
            button: Some(CardButton::BringBack),
        };
        card::show(app, card, Some(CARD_FOR));
    }
}

/// Drops the held recording now.
pub fn forget(app: &AppHandle) {
    *held() = None;
    tray::update_tray_menu(app);
}

/// What the menu shows, or `None` when nothing is held.
pub fn menu_entry() -> Option<MenuEntry> {
    held()
        .as_ref()
        .filter(|r| !r.expired(Instant::now()))
        .map(|r| (r.mode, r.time.clone()))
}

pub fn menu_label(strings: &TrayStrings, (mode, time): &MenuEntry) -> String {
    let label = match mode {
        DictationMode::Medical => &strings.bring_back_medical,
        DictationMode::Everyday => &strings.bring_back_everyday,
    };
    label.replace("{time}", time)
}

/// Asks for the held recording to be written, from the menu or the card.
/// Returns at once.
pub fn request(app: &AppHandle) {
    let Some((mode, _)) = menu_entry() else {
        raise(app, NoticeCode::NothingHeld);
        return;
    };
    let binding = dictation_modes::binding_for(mode);
    // Everyday Dictation may have been turned off since.
    if !dictation_modes::accepts(app, binding) {
        raise(app, NoticeCode::NoModelSelected);
        return;
    }
    let app = app.clone();
    // Not on this thread: giving the app its cursor back takes a moment.
    std::thread::spawn(move || {
        if !paste_last::return_to_app(&app) {
            raise(&app, NoticeCode::BringBackNeedsClick);
        } else if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
            coordinator.bring_back(binding);
        }
    });
}

fn raise(app: &AppHandle, code: NoticeCode) {
    notices::raise(app, Notice::new(code, NoticeSource::Dictation));
}

/// The coordinator has let it go ahead: hands over the recording, and says so
/// on the card. `None` if it has gone since.
pub fn begin(app: &AppHandle, binding_id: &str) -> Option<Recording> {
    card::dictation_starting(app);
    // The floating microphone shows this mode, and the text gets its rules.
    dictation_modes::begin(app, binding_id);
    let recording = held().take_if(|r| dictation_modes::binding_for(r.mode) == binding_id)?;
    let card = Card {
        text: CardText::Message(Message::WritingItNow),
        button: None,
    };
    card::show(app, card, None);
    Some(recording)
}

/// A recording while it is being written. Dropping it before it is `done` or
/// has `failed` means the dictation was discarded.
pub struct Writing {
    app: AppHandle,
    recording: Option<Recording>,
}

impl Writing {
    pub fn new(app: &AppHandle, recording: Recording) -> Self {
        Self {
            app: app.clone(),
            recording: Some(recording),
        }
    }

    pub fn samples(&self) -> &[f32] {
        self.recording.as_ref().map_or(&[], |r| &r.samples)
    }

    /// When it was dictated.
    pub fn since(&self) -> Instant {
        self.recording
            .as_ref()
            .map_or_else(Instant::now, |r| r.since)
    }

    /// Its text is ready, or it had none.
    pub fn done(mut self) {
        self.recording = None;
        self.close_card();
    }

    fn close_card(&self) {
        card::close_if(&self.app, |text| {
            text == CardText::Message(Message::WritingItNow)
        });
    }

    /// Call before raising the notice, whose card then offers to try again.
    pub fn failed(mut self) {
        if let Some(recording) = self.recording.take() {
            if !hold(&self.app, recording) {
                warn!("A dictation that failed was too long to try again");
            }
        }
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(recording) = self.recording.take() {
            self.close_card();
            discard(&self.app, recording);
        }
    }
}

/// Takes the discard shortcut away if it is still Esc, Handy's default. Any
/// other was chosen by the person, and is kept. Returns whether it changed.
pub fn give_back_esc(settings: &mut AppSettings) -> bool {
    let is_esc = settings.bindings.get("cancel").is_some_and(|binding| {
        ["escape", "esc"].contains(&binding.current_binding.to_ascii_lowercase().as_str())
    });
    if is_esc {
        settings.bindings.remove("cancel");
    }
    is_esc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(seconds: usize, since: Instant) -> Recording {
        Recording {
            samples: vec![0.5; seconds * WHISPER_SAMPLE_RATE as usize],
            mode: DictationMode::Medical,
            slip: seconds < 1,
            since,
            time: "2:14 PM".into(),
        }
    }

    fn seconds(held: &Option<Recording>) -> Option<usize> {
        held.as_ref()
            .map(|r| r.samples.len() / WHISPER_SAMPLE_RATE as usize)
    }

    #[test]
    fn the_next_recording_replaces_the_last_unless_it_is_too_short() {
        let now = Instant::now();
        let mut held = None;
        for (length, kept, then_held) in [
            (0, false, None),
            (5, true, Some(5)),
            (0, false, Some(5)),
            (1, true, Some(1)),
            (30 * 60, true, Some(30 * 60)),
            // Too long: gone, and never mistaken for an earlier one.
            (30 * 60 + 1, false, None),
        ] {
            assert_eq!(replace(&mut held, recording(length, now), now), kept);
            assert_eq!(seconds(&held), then_held, "{length} s");
        }
    }

    #[test]
    fn ten_minutes_count_from_the_dictation() {
        let dictated = Instant::now();
        for (minutes, kept) in [(0, true), (9, true), (10, false), (60, false)] {
            // Discarded again while being brought back.
            let now = dictated + Duration::from_secs(minutes * 60);
            let mut held = None;
            let again = recording(5, dictated);
            assert_eq!(replace(&mut held, again, now), kept, "{minutes} min");
        }
    }

    #[test]
    fn the_menu_shows_the_mode_and_time() {
        let strings = crate::tray_i18n::get_tray_translations(Some("en".into()));
        for (mode, expected) in [
            (
                DictationMode::Medical,
                "Bring Back Last Recording (Medical, 2:14 PM)",
            ),
            (
                DictationMode::Everyday,
                "Bring Back Last Recording (Everyday, 2:14 PM)",
            ),
        ] {
            assert_eq!(menu_label(&strings, &(mode, "2:14 PM".into())), expected);
        }
    }

    #[test]
    fn esc_is_given_back_but_a_chosen_shortcut_is_kept() {
        assert!(!crate::settings::get_default_settings()
            .bindings
            .contains_key("cancel"));
        for (shortcut, kept) in [
            ("escape", false),
            ("Escape", false),
            ("esc", false),
            ("f10", true),
            ("ctrl+escape", true),
        ] {
            let mut settings = crate::settings::get_default_settings();
            let mut binding = settings.bindings["transcribe"].clone();
            binding.id = "cancel".into();
            binding.current_binding = shortcut.into();
            settings.bindings.insert("cancel".into(), binding);
            assert_eq!(give_back_esc(&mut settings), !kept, "{shortcut}");
            assert_eq!(settings.bindings.contains_key("cancel"), kept, "{shortcut}");
        }
    }
}
