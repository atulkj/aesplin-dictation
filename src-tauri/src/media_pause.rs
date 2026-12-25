//! Aesplin: Pause Media While Dictating (Windows and macOS, off by default).
//!
//! Rules:
//! - When a dictation starts, every app that tells Windows it is playing
//!   (the apps behind the play/pause controls in Windows' volume pop-up:
//!   browsers, Spotify, most modern players) is paused, and remembered. A Mac
//!   knows of one app at a time: the one under Now Playing in Control Centre.
//! - When the dictation ends, only those apps are resumed, and only if they
//!   are still paused: media the doctor stopped during dictation stays
//!   stopped, and nothing that was already paused starts playing.
//! - Resuming waits a moment, and a dictation started in that moment cancels
//!   it, so back-to-back dictations don't make music stutter.
//! - Apps that don't report that they play keep playing. Mute While Recording
//!   covers those.
//!
//! It never presses the media play/pause key, which would start music when
//! nothing is playing. It reads only whether each app is playing, never what
//! (no titles), and logs no app names. The asking happens on one
//! background thread, so a slow player never holds up recording.

use crate::managers::audio::RecordingState;
use crate::settings::{get_settings, write_settings};
use log::debug;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::AppHandle;

const RESUME_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Started,
    Ended,
}

static WORKER: OnceLock<Sender<Event>> = OnceLock::new();

/// Called by the audio manager on every recording state change. Only sends
/// to the worker, so it is safe under the manager's locks.
pub fn state_changed(app: &AppHandle, from: &RecordingState, to: &RecordingState) {
    let event = match (from, to) {
        (RecordingState::Idle, RecordingState::Recording { .. }) => Event::Started,
        (RecordingState::Recording { .. } | RecordingState::Stopping, RecordingState::Idle) => {
            Event::Ended
        }
        _ => return,
    };
    if cfg!(target_os = "linux") {
        return;
    }
    let worker = match event {
        Event::Started => WORKER.get_or_init(|| start_worker(app.clone())),
        // No worker yet means nothing was ever paused.
        Event::Ended => match WORKER.get() {
            Some(worker) => worker,
            None => return,
        },
    };
    let _ = worker.send(event);
}

fn start_worker(app: AppHandle) -> Sender<Event> {
    let (sender, events) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("media-pause".into())
        .spawn(move || {
            let mut paused = Vec::new();
            run(events, RESUME_DELAY, |event| match event {
                Event::Started => {
                    if get_settings(&app).pause_media_while_dictating {
                        media::pause_playing(&mut paused);
                    }
                }
                Event::Ended => media::resume(&mut paused),
            });
        });
    if let Err(e) = spawned {
        debug!("Couldn't start the media pause thread: {e}");
    }
    sender
}

/// Passes `Started` straight to `act`, and `Ended` only once no dictation
/// has started for `delay`. Returns when the sender is dropped.
fn run(events: Receiver<Event>, delay: Duration, mut act: impl FnMut(Event)) {
    let mut resume_due = false;
    loop {
        let event = if resume_due {
            match events.recv_timeout(delay) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => {
                    resume_due = false;
                    act(Event::Ended);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    act(Event::Ended);
                    return;
                }
            }
        } else {
            match events.recv() {
                Ok(event) => event,
                Err(_) => return,
            }
        };
        match event {
            Event::Started => {
                resume_due = false;
                act(Event::Started);
            }
            Event::Ended => resume_due = true,
        }
    }
}

/// Turns Pause Media While Dictating on or off.
#[tauri::command]
#[specta::specta]
pub fn change_pause_media_setting(app: AppHandle, enabled: bool) {
    let mut settings = get_settings(&app);
    settings.pause_media_while_dictating = enabled;
    write_settings(&app, settings);
}

#[cfg(windows)]
mod media {
    use log::debug;
    use windows::core::{Result, HSTRING};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };

    fn sessions() -> Result<Vec<Session>> {
        Ok(Manager::RequestAsync()?
            .get()?
            .GetSessions()?
            .into_iter()
            .collect())
    }

    /// Pauses every app that is playing, adding it to `paused`.
    pub fn pause_playing(paused: &mut Vec<HSTRING>) {
        let sessions = match sessions() {
            Ok(sessions) => sessions,
            Err(e) => {
                debug!("Couldn't list media sessions: {e}");
                return;
            }
        };
        for session in sessions {
            let pause = || -> Result<Option<HSTRING>> {
                let info = session.GetPlaybackInfo()?;
                let playing = info.PlaybackStatus()? == Status::Playing
                    && info.Controls()?.IsPauseEnabled()?;
                Ok(if playing && session.TryPauseAsync()?.get()? {
                    Some(session.SourceAppUserModelId()?)
                } else {
                    None
                })
            };
            match pause() {
                Ok(Some(app)) if !paused.contains(&app) => paused.push(app),
                Ok(_) => {}
                Err(e) => debug!("Couldn't pause a media session: {e}"),
            }
        }
        debug!("Media paused for dictation in {} app(s)", paused.len());
    }

    /// Resumes the apps in `paused` that are still paused, and forgets them.
    pub fn resume(paused: &mut Vec<HSTRING>) {
        if paused.is_empty() {
            return;
        }
        let apps = std::mem::take(paused);
        let sessions = match sessions() {
            Ok(sessions) => sessions,
            Err(e) => {
                debug!("Couldn't list media sessions: {e}");
                return;
            }
        };
        for session in sessions {
            let resume = || -> Result<()> {
                if !apps.contains(&session.SourceAppUserModelId()?) {
                    return Ok(());
                }
                let info = session.GetPlaybackInfo()?;
                if info.PlaybackStatus()? == Status::Paused && info.Controls()?.IsPlayEnabled()? {
                    session.TryPlayAsync()?.get()?;
                }
                Ok(())
            };
            if let Err(e) = resume() {
                debug!("Couldn't resume a media session: {e}");
            }
        }
    }
}

/// macOS tells only Apple's own programs what is playing, so this asks through
/// one of them, `osascript`.
#[cfg(target_os = "macos")]
mod media {
    use log::debug;
    use std::process::Command;

    /// Pauses what is playing, or resumes the app named if it is still the one
    /// that would play, and says which app it told.
    const SCRIPT: &str = r#"
function run([command, paused]) {
  $.NSBundle.bundleWithPath("/System/Library/PrivateFrameworks/MediaRemote.framework").load;
  ObjC.bindFunction("MRMediaRemoteSendCommand", ["bool", ["int", "id"]]);
  const media = $.NSClassFromString("MRNowPlayingRequest");
  const player = media.localNowPlayingPlayerPath;
  if (player.isNil()) return "";
  const app = ObjC.unwrap(player.client.bundleIdentifier);
  const pause = command == "pause";
  if (media.localIsPlaying != pause || (!pause && app != paused)) return "";
  $.MRMediaRemoteSendCommand(pause ? 1 : 0, $());
  delay(0.1); // So that it is sent before this ends.
  return app;
}"#;

    fn tell(command: &str, app: &str) -> Option<String> {
        let told = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", SCRIPT, command, app])
            .output();
        match told {
            Ok(told) if told.status.success() => {
                let app = String::from_utf8_lossy(&told.stdout).trim().to_string();
                (!app.is_empty()).then_some(app)
            }
            Ok(told) => {
                debug!(
                    "Couldn't {command} media: {}",
                    String::from_utf8_lossy(&told.stderr).trim()
                );
                None
            }
            Err(e) => {
                debug!("Couldn't {command} media: {e}");
                None
            }
        }
    }

    /// Pauses the app that is playing, adding it to `paused`.
    pub fn pause_playing(paused: &mut Vec<String>) {
        if let Some(app) = tell("pause", "") {
            debug!("Media paused for dictation");
            if !paused.contains(&app) {
                paused.push(app);
            }
        }
    }

    /// Resumes the apps in `paused` that are still paused, and forgets them.
    pub fn resume(paused: &mut Vec<String>) {
        for app in std::mem::take(paused) {
            tell("resume", &app);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod media {
    pub fn pause_playing(_paused: &mut Vec<()>) {}
    pub fn resume(_paused: &mut Vec<()>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event::{Ended, Started};

    /// Sends `events`, waiting `gap` after each, and returns what `run` acted on.
    fn acted(events: &[Event], gap: Duration) -> Vec<Event> {
        let (sender, receiver) = mpsc::channel();
        let (done, results) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            run(receiver, Duration::from_millis(50), |e| {
                done.send(e).unwrap()
            })
        });
        for &event in events {
            sender.send(event).unwrap();
            std::thread::sleep(gap);
        }
        drop(sender);
        worker.join().unwrap();
        results.try_iter().collect()
    }

    #[test]
    fn pauses_then_resumes() {
        assert_eq!(acted(&[Started, Ended], Duration::ZERO), [Started, Ended]);
    }

    #[test]
    fn resumes_after_the_delay_without_waiting_for_more_events() {
        let (sender, receiver) = mpsc::channel();
        let (done, results) = mpsc::channel();
        std::thread::spawn(move || {
            run(receiver, Duration::from_millis(20), |e| {
                done.send(e).unwrap()
            })
        });
        sender.send(Started).unwrap();
        sender.send(Ended).unwrap();
        let wait = Duration::from_secs(5);
        assert_eq!(results.recv_timeout(wait), Ok(Started));
        assert_eq!(results.recv_timeout(wait), Ok(Ended));
        drop(sender);
    }

    #[test]
    fn a_quick_next_dictation_keeps_media_paused() {
        assert_eq!(
            acted(&[Started, Ended, Started], Duration::ZERO),
            [Started, Started]
        );
    }

    #[test]
    fn a_later_dictation_resumes_in_between() {
        assert_eq!(
            acted(
                &[Started, Ended, Started, Ended],
                Duration::from_millis(200)
            ),
            [Started, Ended, Started, Ended]
        );
    }

    #[test]
    fn nothing_happens_without_a_dictation() {
        assert!(acted(&[], Duration::ZERO).is_empty());
    }
}
