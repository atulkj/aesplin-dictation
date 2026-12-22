//! What the floating microphone and the cursor dot show, so the doctor can see
//! that it hears.
//!
//! - Blue is ready and amber is writing, as `tray::set_tray_state` says.
//! - Grey from the key press until real sound arrives, then red. "Real" is any
//!   sample that isn't exactly zero: a muted microphone, or one that is still
//!   starting, usually sends zeros. Loudness is never judged, so a quiet room
//!   turns it red too.
//! - While red, a ring follows the voice.
//! - Still grey after 4 seconds: the card says "No sound from the microphone.
//!   Is it muted?" Sound arriving later closes it and turns the light red.
//! - If the microphone stops while dictating, such as by being unplugged, it
//!   goes grey again and the card says so at once. Muting it later isn't
//!   noticed: the ring only stays thin.
//!
//! It only watches: nothing here can delay, stop or change a recording. Only
//! the colour and a loudness from 0 to 1 are sent, never sound, and only to
//! the floating microphone. The dot gets the colour.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{info, warn};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::audio_toolkit::audio::LevelCallback;
use crate::card::{self, Card, CardButton, CardText, Message};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::tray::TrayIconState;
use crate::{cursor_dot, floating_mic};

const NO_SOUND_AFTER: Duration = Duration::from_secs(4);
/// The ring moves at most this often; CSS smooths the steps.
const RING_EVERY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Light {
    Ready,
    GettingReady,
    NoSound,
    Listening,
    Writing,
}

/// Sent to `FloatingMic.tsx` as `mic-light`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Shown {
    /// Goes up with every dictation state, so whatever arrives late from an
    /// earlier one is ignored, here and in the window.
    turn: u64,
    light: Light,
    /// Loudness from 0 to 1, in tenths.
    level: f32,
}

struct Mic {
    shown: Shown,
    ring_moved: Option<Instant>,
}

static MIC: Mutex<Mic> = Mutex::new(Mic::new());

// Each change returns whether there is something new to show.
impl Mic {
    const fn new() -> Self {
        Self {
            shown: Shown {
                turn: 0,
                light: Light::Ready,
                level: 0.0,
            },
            ring_moved: None,
        }
    }

    fn dictation(&mut self, state: TrayIconState) -> bool {
        self.shown = Shown {
            turn: self.shown.turn + 1,
            light: match state {
                TrayIconState::Idle => Light::Ready,
                TrayIconState::Recording => Light::GettingReady,
                TrayIconState::Transcribing => Light::Writing,
            },
            level: 0.0,
        };
        true
    }

    /// Real sound arrived, this loud.
    fn sound(&mut self, turn: u64, level: f32, now: Instant) -> bool {
        let level = (level * 10.0).round() / 10.0;
        let news = match self.shown.light {
            Light::GettingReady | Light::NoSound => true,
            Light::Listening => {
                level != self.shown.level && self.ring_moved.is_none_or(|at| now - at >= RING_EVERY)
            }
            Light::Ready | Light::Writing => false,
        };
        if turn != self.shown.turn || !news {
            return false;
        }
        self.shown.light = Light::Listening;
        self.shown.level = level;
        self.ring_moved = Some(now);
        true
    }

    /// The microphone is gone. False if no dictation needed it.
    fn failed(&mut self) -> bool {
        let dictating = !matches!(self.shown.light, Light::Ready | Light::Writing);
        if dictating {
            // A new turn, so that sound still on its way doesn't turn it red.
            self.shown.turn += 1;
            self.shown.light = Light::NoSound;
            self.shown.level = 0.0;
        }
        dictating
    }

    /// `NO_SOUND_AFTER` has passed since the microphone opened.
    fn waited(&mut self, turn: u64) -> bool {
        let silent = turn == self.shown.turn && self.shown.light == Light::GettingReady;
        if silent {
            self.shown.light = Light::NoSound;
        }
        silent
    }
}

/// Makes a change and shows it. The lock is held while sending, so the window
/// gets changes in the order they were made. Sending only queues the event.
fn update(app: &AppHandle, change: impl FnOnce(&mut Mic) -> bool) {
    let mut mic = MIC.lock().unwrap_or_else(|e| e.into_inner());
    let Shown {
        turn,
        light: before,
        ..
    } = mic.shown;
    if !change(&mut mic) {
        return;
    }
    let shown = mic.shown;
    if (shown.turn, shown.light) != (turn, before) {
        cursor_dot::show(shown.light);
    }
    // The ring is not worth sending to a microphone that is switched off.
    if shown.light != before || floating_mic::is_on() {
        let _ = app.emit_to(floating_mic::LABEL, "mic-light", shown);
    }
    let no_sound = shown.light == Light::NoSound;
    if no_sound != (before == Light::NoSound) {
        no_sound_changed(app, no_sound);
    }
}

/// The one place "No sound. Is it muted?" is raised (`true`), and withdrawn
/// (`false`) when sound arrives or the dictation ends. The recording goes on.
/// Must return at once: it can run on the thread that receives the sound.
fn no_sound_changed(app: &AppHandle, no_sound: bool) {
    let text = CardText::Message(Message::NoSound);
    if no_sound {
        warn!("No sound from the microphone since the dictation started; still recording");
        let button = Some(CardButton::Microphone);
        card::show(app, Card { text, button }, None);
    } else {
        info!("Sound arrived, or the dictation ended");
        card::close_if(app, |shown| shown == text);
    }
}

/// Called by `tray::set_tray_state`, for every start, finish and cancel.
pub fn dictation_changed(app: &AppHandle, state: TrayIconState) {
    update(app, |mic| mic.dictation(state));
}

/// The open microphone failed, such as by being unplugged. Whatever is said
/// from now on is lost, so a dictation in progress says so at once.
pub fn microphone_failed(app: &AppHandle) {
    let app = app.clone();
    // Not on the recorder's thread, which is ending.
    std::thread::spawn(move || {
        let mut dictating = false;
        update(&app, |mic| {
            dictating = mic.failed();
            dictating
        });
        if dictating {
            let notice = Notice::new(NoticeCode::MicrophoneStopped, NoticeSource::Dictation);
            notices::raise_without_overlay(&app, notice);
        }
    });
}

/// The recording's level callback, which starts with its first real sound
/// (`CaptureSink`), also passed on to the floating microphone.
pub fn watch(app: &AppHandle, on_levels: &LevelCallback) -> LevelCallback {
    let turn = MIC.lock().unwrap_or_else(|e| e.into_inner()).shown.turn;
    let (app, on_levels) = (app.clone(), Arc::clone(on_levels));
    // From here, not the key press: a microphone can take a while to open.
    let waiting = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(NO_SOUND_AFTER).await;
        update(&waiting, |mic| mic.waited(turn));
    });
    Arc::new(move |levels| {
        let loudest = levels.iter().copied().fold(0.0, f32::max);
        update(&app, |mic| mic.sound(turn, loudest, Instant::now()));
        on_levels(levels);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrayIconState::{Idle, Recording, Transcribing};

    fn recording() -> (Mic, u64) {
        let mut mic = Mic::new();
        mic.dictation(Recording);
        let turn = mic.shown.turn;
        (mic, turn)
    }

    #[test]
    fn grey_until_sound_then_red_then_amber_then_blue() {
        let (mut mic, turn) = recording();
        assert_eq!(mic.shown.light, Light::GettingReady);
        // Any real sound counts, even too quiet to move the ring.
        assert!(mic.sound(turn, 0.0, Instant::now()));
        assert_eq!(mic.shown.light, Light::Listening);
        assert!(!mic.waited(turn), "4 seconds later it is still red");
        mic.dictation(Transcribing);
        assert_eq!(mic.shown.light, Light::Writing);
        mic.dictation(Idle);
        assert_eq!(mic.shown.light, Light::Ready);
    }

    #[test]
    fn a_microphone_that_stops_goes_grey_and_stays_grey() {
        let (mut mic, turn) = recording();
        mic.sound(turn, 0.5, Instant::now());
        assert!(mic.failed());
        assert_eq!(mic.shown.light, Light::NoSound);
        assert!(!mic.sound(turn, 0.5, Instant::now()), "sound on its way");
        for state in [Transcribing, Idle] {
            mic.dictation(state);
            assert!(!mic.failed(), "{state:?}");
        }
    }

    #[test]
    fn four_seconds_of_nothing_says_so_and_later_sound_still_turns_it_red() {
        let (mut mic, turn) = recording();
        assert!(mic.waited(turn));
        assert_eq!(mic.shown.light, Light::NoSound);
        assert!(mic.sound(turn, 0.4, Instant::now()));
        assert_eq!(mic.shown.light, Light::Listening);
    }

    #[test]
    fn nothing_late_from_an_earlier_dictation_counts() {
        for then in [vec![Idle], vec![Transcribing], vec![Idle, Recording]] {
            let (mut mic, old) = recording();
            mic.sound(old, 0.5, Instant::now());
            for state in then {
                mic.dictation(state);
            }
            let shown = mic.shown;
            assert!(!mic.sound(old, 0.9, Instant::now()));
            assert!(!mic.waited(old));
            assert_eq!(mic.shown, shown);
        }
    }

    #[test]
    fn sound_without_a_dictation_changes_nothing() {
        let mut mic = Mic::new();
        assert!(!mic.sound(0, 0.9, Instant::now()));
        assert!(!mic.waited(0));
        assert_eq!(mic.shown.light, Light::Ready);
    }

    #[test]
    fn the_ring_moves_only_on_a_change_and_at_most_ten_times_a_second() {
        let (mut mic, turn) = recording();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(mic.sound(turn, 0.31, at(0)));
        assert_eq!(mic.shown.level, 0.3);
        assert!(!mic.sound(turn, 0.9, at(64)), "too soon");
        assert!(!mic.sound(turn, 0.28, at(200)), "no visible change");
        assert!(mic.sound(turn, 0.9, at(232)));
        assert!(mic.sound(turn, 0.0, at(332)), "back to the thin ring");
        assert!(!mic.sound(turn, 0.0, at(1000)), "a pause sends nothing");
    }

    #[test]
    fn the_window_gets_these_names() {
        let (mic, _) = recording();
        assert_eq!(
            serde_json::to_string(&mic.shown).unwrap(),
            r#"{"turn":1,"light":"getting_ready","level":0.0}"#
        );
    }
}
