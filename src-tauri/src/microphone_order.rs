//! Aesplin: the doctor's microphones, in order.
//!
//! Rules:
//! - Aesplin uses the first microphone on the list that is plugged in, and
//!   the Windows default when none is. An empty list, as on a new install,
//!   means the Windows default.
//! - Unplugging a microphone never changes the list, so plugging it back in
//!   makes it the choice again at the next dictation.
//! - A listed microphone is matched by its exact name first. Failing that,
//!   Windows' port number is ignored: "Microphone (2- SpeechMike III)" is
//!   "Microphone (SpeechMike III)" in another USB socket. Nothing looser.
//! - One that is plugged in but won't open is passed over for the next.
//! - The microphone never changes during a dictation: a change to the list
//!   made meanwhile applies to the next one.
//!
//! `AppSettings::microphones` is the list. `selected_microphone`, Handy's
//! single choice, is always its first item, so Handy's code that reads it,
//! and an older version opened later, see the first choice.

use crate::managers::audio::AudioRecordingManager;
use crate::settings::{get_settings, write_settings, AppSettings};
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fmt::Display;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// Listed microphones that were plugged in but wouldn't open the last time
/// one was opened, so the window doesn't say they are in use.
static WOULD_NOT_OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// "Microphone (2- SpeechMike III)" without the "2- ".
fn without_port(name: &str) -> String {
    for (bracket, _) in name.match_indices('(') {
        let (before, inside) = name.split_at(bracket + 1);
        let after_digits = inside.trim_start_matches(|c: char| c.is_ascii_digit());
        if after_digits.len() < inside.len() {
            if let Some(rest) = after_digits.strip_prefix("- ") {
                return format!("{before}{rest}");
            }
        }
    }
    name.to_string()
}

/// For each listed microphone, which of the plugged-in `devices` it is.
/// The first that is `Some` is the one to use. A device is matched once.
fn plugged_in(listed: &[String], devices: &[String]) -> Vec<Option<usize>> {
    let mut found = vec![None; listed.len()];
    let matches: [fn(&str, &str) -> bool; 2] =
        [|a, b| a == b, |a, b| without_port(a) == without_port(b)];
    for same in matches {
        for (i, name) in listed.iter().enumerate() {
            if found[i].is_none() {
                found[i] = (0..devices.len())
                    .find(|d| !found.contains(&Some(*d)) && same(name, &devices[*d]));
            }
        }
    }
    found
}

/// A microphone to try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Its name on the list, and the recorder's ID for it. `None` for both
    /// is the Windows default.
    pub name: Option<String>,
    pub device: Option<String>,
    /// Nothing on the list comes before it.
    pub top: bool,
}

/// The microphones to try, in order, ending with the Windows default.
/// `devices` are the plugged-in ones' names and IDs.
pub fn choices(listed: &[String], devices: Vec<(String, String)>) -> Vec<Choice> {
    let (names, ids): (Vec<_>, Vec<_>) = devices.into_iter().unzip();
    let mut choices: Vec<Choice> = plugged_in(listed, &names)
        .into_iter()
        .enumerate()
        .filter_map(|(rank, device)| {
            Some(Choice {
                name: Some(listed[rank].clone()),
                device: Some(ids[device?].clone()),
                top: rank == 0,
            })
        })
        .collect();
    choices.push(Choice {
        name: None,
        device: None,
        top: listed.is_empty(),
    });
    choices
}

/// Opens the first of `choices` that will open. Fails only when none does.
pub fn open_first<T, E: Display>(
    choices: &[Choice],
    open: impl Fn(Option<String>) -> Result<T, E>,
) -> Result<(T, Choice), E> {
    let mut passed_over = Vec::new();
    let mut choices = choices.iter().peekable();
    loop {
        let choice = choices.next().expect("ends with the Windows default");
        match open(choice.device.clone()) {
            Ok(microphone) => {
                *WOULD_NOT_OPEN.lock().unwrap() = passed_over;
                return Ok((microphone, choice.clone()));
            }
            Err(error) if choices.peek().is_none() => return Err(error),
            Err(error) => {
                warn!(
                    "Microphone {:?} won't open ({error}); trying the next",
                    choice.name
                );
                passed_over.extend(choice.name.clone());
            }
        }
    }
}

/// Saves `names` as the list: no blanks, repeats or "default".
fn set_list(settings: &mut AppSettings, names: Vec<String>) {
    settings.microphones.clear();
    for name in names {
        let blank = name.trim().is_empty() || name.eq_ignore_ascii_case("default");
        if !blank && !settings.microphones.contains(&name) {
            settings.microphones.push(name);
        }
    }
    settings.selected_microphone = settings.microphones.first().cloned();
}

/// Handy's dropdown (the setup screen's) puts its choice first. "Default"
/// there means the Windows default, which is first only on an empty list.
pub fn put_first(settings: &mut AppSettings, name: String) {
    let mut names = Vec::new();
    if !name.eq_ignore_ascii_case("default") {
        names.push(name);
        names.append(&mut settings.microphones);
    }
    set_list(settings, names);
}

/// A microphone chosen before there was a list, or by an older version since,
/// becomes a list of one. Returns whether anything changed.
pub fn migrate(settings: &mut AppSettings) -> bool {
    if !settings.microphones.is_empty() {
        return false;
    }
    let selected = settings.selected_microphone.iter().cloned().collect();
    set_list(settings, selected);
    !settings.microphones.is_empty()
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum MicrophoneState {
    /// The next dictation uses it.
    InUse,
    PluggedIn,
    NotPluggedIn,
    /// Plugged in, but the last dictation couldn't open it.
    WouldNotOpen,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ListedMicrophone {
    pub name: String,
    /// `None` when Windows couldn't say what is plugged in.
    pub state: Option<MicrophoneState>,
}

/// The list as the window shows it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct MicrophoneOrder {
    pub listed: Vec<ListedMicrophone>,
    /// The Windows default: "not plugged in" when there is no microphone.
    pub windows_default: Option<MicrophoneState>,
    /// Plugged in and not on the list. `None` when Windows couldn't say.
    pub can_add: Option<Vec<String>>,
}

/// `devices` are the plugged-in ones, `None` when Windows couldn't say.
fn describe(
    listed: &[String],
    devices: Option<Vec<String>>,
    would_not_open: &[String],
) -> MicrophoneOrder {
    let Some(devices) = devices else {
        let unknown = |name: &String| ListedMicrophone {
            name: name.clone(),
            state: None,
        };
        return MicrophoneOrder {
            listed: listed.iter().map(unknown).collect(),
            windows_default: None,
            can_add: None,
        };
    };

    let found = plugged_in(listed, &devices);
    // The first that is plugged in and opens is in use; the rest wait.
    let mut next = MicrophoneState::InUse;
    let mut states = Vec::new();
    for (name, device) in listed.iter().zip(&found) {
        let state = if device.is_none() {
            MicrophoneState::NotPluggedIn
        } else if would_not_open.contains(name) {
            MicrophoneState::WouldNotOpen
        } else {
            std::mem::replace(&mut next, MicrophoneState::PluggedIn)
        };
        states.push(ListedMicrophone {
            name: name.clone(),
            state: Some(state),
        });
    }
    let mut can_add: Vec<String> = Vec::new();
    for (d, name) in devices.iter().enumerate() {
        if !found.contains(&Some(d)) && !listed.contains(name) && !can_add.contains(name) {
            can_add.push(name.clone());
        }
    }
    MicrophoneOrder {
        listed: states,
        windows_default: Some(if devices.is_empty() {
            MicrophoneState::NotPluggedIn
        } else {
            next
        }),
        can_add: Some(can_add),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_microphone_order(app: AppHandle) -> Result<MicrophoneOrder, String> {
    // Listing devices can stall, so keep it off the main thread.
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let devices = handy_recorder::list_input_devices()
            .map_err(|e| warn!("Failed to list microphones: {e}"))
            .ok()
            .map(|devices| {
                let microphones = devices.into_iter().filter(|d| !d.is_monitor);
                microphones.map(|d| d.name).collect()
            });
        debug!("microphone list: enumerate={:?}", started.elapsed());
        let would_not_open = WOULD_NOT_OPEN.lock().unwrap().clone();
        describe(&get_settings(&app).microphones, devices, &would_not_open)
    })
    .await
    .map_err(|e| format!("audio task join failed: {e}"))
}

#[tauri::command]
#[specta::specta]
pub async fn change_microphone_order(
    app: AppHandle,
    microphones: Vec<String>,
) -> Result<(), String> {
    let mut settings = get_settings(&app);
    set_list(&mut settings, microphones);
    write_settings(&app, settings);
    WOULD_NOT_OPEN.lock().unwrap().clear();

    // May reopen the microphone, so keep it off the main thread.
    let manager = app.state::<Arc<AudioRecordingManager>>().inner().clone();
    tokio::task::spawn_blocking(move || manager.update_selected_device())
        .await
        .map_err(|e| format!("audio task join failed: {e}"))?
        .map_err(|e| format!("Failed to change microphone: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    const MIKE: &str = "Microphone (SpeechMike III)";
    const MIKE_2: &str = "Microphone (2- SpeechMike III)";
    const HEADSET: &str = "Headset (Jabra Evolve2)";
    const LAPTOP: &str = "Microphone Array (Realtek(R) Audio)";

    #[test]
    fn the_first_plugged_in_microphone_is_used() {
        // (the list, what is plugged in, the one used)
        let cases: &[(&[&str], &[&str], Option<&str>)] = &[
            (&[MIKE, HEADSET], &[LAPTOP, HEADSET, MIKE], Some(MIKE)),
            // Unplugged, and plugged back in.
            (&[MIKE, HEADSET], &[LAPTOP, HEADSET], Some(HEADSET)),
            (&[MIKE, HEADSET], &[MIKE, LAPTOP, HEADSET], Some(MIKE)),
            // Nothing listed is plugged in, nothing is listed, no devices.
            (&[MIKE, HEADSET], &[LAPTOP], None),
            (&[], &[LAPTOP, MIKE], None),
            (&[MIKE], &[], None),
            // Another USB socket, either way round.
            (&[MIKE], &[LAPTOP, MIKE_2], Some(MIKE_2)),
            (&[MIKE_2], &[MIKE], Some(MIKE)),
            (
                &[MIKE_2],
                &["Microphone (13- SpeechMike III)"],
                Some("Microphone (13- SpeechMike III)"),
            ),
            // Two of the same: the exact name wins.
            (&[MIKE_2], &[MIKE, MIKE_2], Some(MIKE_2)),
            (&[MIKE_2, MIKE], &[MIKE], Some(MIKE)),
            // Nothing looser.
            (&[MIKE], &["Microphone (SpeechMike IV)"], None),
            (&[MIKE], &["microphone (speechmike iii)"], None),
            (&[MIKE], &["Headset (SpeechMike III)"], None),
            (&[MIKE], &["Microphone (2-SpeechMike III)"], None),
            (&["Microphone (3M Mic)"], &["Microphone (M Mic)"], None),
            // A repeat changes nothing.
            (&[MIKE, MIKE, HEADSET], &[HEADSET, MIKE], Some(MIKE)),
        ];
        for (listed, plugged, used) in cases {
            let devices = plugged.iter().map(|n| (n.to_string(), n.to_string()));
            let choices = choices(&names(listed), devices.collect());
            assert_eq!(
                choices[0].device.as_deref(),
                *used,
                "{listed:?} {plugged:?}"
            );
            assert_eq!(choices.last().unwrap().device, None);
        }
    }

    #[test]
    fn only_the_first_on_the_list_is_the_top_choice() {
        let device = |name: &str| (name.to_string(), format!("id of {name}"));
        let top = |listed: &[&str], devices| choices(&names(listed), devices)[0].top;
        assert!(top(&[MIKE, HEADSET], vec![device(MIKE), device(HEADSET)]));
        assert!(!top(&[MIKE, HEADSET], vec![device(HEADSET)]));
        assert!(!top(&[MIKE], vec![]));
        assert!(top(&[], vec![device(MIKE)]));
    }

    #[test]
    fn a_microphone_that_wont_open_is_passed_over_once() {
        let devices = [MIKE, HEADSET].map(|n| (n.to_string(), n.to_string()));
        let choices = choices(&names(&[MIKE, HEADSET]), devices.to_vec());
        let tried = Mutex::new(Vec::new());
        let open_only = |works: Option<&'static str>, default_works: bool| {
            tried.lock().unwrap().clear();
            let tried = &tried;
            open_first(&choices, move |device| {
                tried.lock().unwrap().push(device.clone());
                let ok = match &device {
                    Some(name) => works == Some(name.as_str()),
                    None => default_works,
                };
                if ok {
                    Ok(())
                } else {
                    Err(format!("{device:?} is busy"))
                }
            })
            .map(|(_, choice)| choice.name)
        };

        assert_eq!(open_only(Some(MIKE), true), Ok(Some(MIKE.to_string())));
        assert_eq!(tried.lock().unwrap().len(), 1);
        assert_eq!(
            open_only(Some(HEADSET), true),
            Ok(Some(HEADSET.to_string()))
        );
        assert_eq!(*WOULD_NOT_OPEN.lock().unwrap(), names(&[MIKE]));
        assert_eq!(open_only(None, true), Ok(None));
        assert_eq!(*WOULD_NOT_OPEN.lock().unwrap(), names(&[MIKE, HEADSET]));
        assert_eq!(open_only(None, false), Err("None is busy".to_string()));
        assert_eq!(tried.lock().unwrap().len(), 3);
    }

    #[test]
    fn the_window_is_told_what_is_in_use() {
        use MicrophoneState::*;
        // Plugged in, wouldn't open -> SpeechMike, headset, Windows default,
        // and what can be added.
        type Case<'a> = (
            &'a [&'a str],
            &'a [&'a str],
            [MicrophoneState; 3],
            &'a [&'a str],
        );
        let cases: &[Case] = &[
            (&[MIKE, HEADSET], &[], [InUse, PluggedIn, PluggedIn], &[]),
            (
                &[LAPTOP, HEADSET],
                &[],
                [NotPluggedIn, InUse, PluggedIn],
                &[LAPTOP],
            ),
            (
                &[LAPTOP, LAPTOP],
                &[],
                [NotPluggedIn, NotPluggedIn, InUse],
                &[LAPTOP],
            ),
            (
                &[MIKE_2, HEADSET],
                &[MIKE],
                [WouldNotOpen, InUse, PluggedIn],
                &[],
            ),
            // Unplugged since it wouldn't open: say that instead.
            (&[HEADSET], &[MIKE], [NotPluggedIn, InUse, PluggedIn], &[]),
            (&[], &[], [NotPluggedIn, NotPluggedIn, NotPluggedIn], &[]),
        ];
        let listed = names(&[MIKE, HEADSET]);
        for (plugged, would_not_open, states, can_add) in cases {
            let order = describe(&listed, Some(names(plugged)), &names(would_not_open));
            let got = order.listed.iter().map(|m| m.state);
            let got: Vec<_> = got.chain([order.windows_default]).collect();
            assert_eq!(got, states.map(Some), "{plugged:?} {would_not_open:?}");
            assert_eq!(order.can_add, Some(names(can_add)));
        }

        let empty = describe(&[], Some(names(&[LAPTOP])), &[]);
        assert_eq!(empty.windows_default, Some(InUse));

        // Windows couldn't say: claim nothing.
        let unknown = describe(&listed, None, &[]);
        assert!(unknown.listed.iter().all(|m| m.state.is_none()));
        assert_eq!((unknown.windows_default, unknown.can_add), (None, None));
    }

    #[test]
    fn the_first_item_is_always_handys_selected_microphone() {
        let mut settings = get_default_settings();
        let mut check = |change: &dyn Fn(&mut AppSettings), expected: &[&str]| {
            change(&mut settings);
            assert_eq!(settings.microphones, names(expected));
            assert_eq!(
                settings.selected_microphone.as_deref(),
                expected.first().copied()
            );
        };
        check(
            &|s| set_list(s, names(&[MIKE, "", "default", HEADSET, MIKE])),
            &[MIKE, HEADSET],
        );
        check(&|s| put_first(s, LAPTOP.into()), &[LAPTOP, MIKE, HEADSET]);
        check(&|s| put_first(s, HEADSET.into()), &[HEADSET, LAPTOP, MIKE]);
        check(&|s| put_first(s, "default".into()), &[]);
        check(&|s| put_first(s, MIKE.into()), &[MIKE]);
        check(&|s| set_list(s, vec![]), &[]);
    }

    #[test]
    fn an_earlier_single_choice_becomes_a_list_of_one() {
        // (selected before, the list before, the list after)
        let cases: &[(Option<&str>, &[&str], &[&str])] = &[
            (Some(MIKE), &[], &[MIKE]),
            (None, &[], &[]),
            (Some("default"), &[], &[]),
            (Some("Default"), &[], &[]),
            (Some(MIKE), &[MIKE, HEADSET], &[MIKE, HEADSET]),
        ];
        for (selected, before, after) in cases {
            let mut settings = get_default_settings();
            settings.selected_microphone = selected.map(String::from);
            settings.microphones = names(before);
            assert_eq!(migrate(&mut settings), before != after, "{selected:?}");
            assert_eq!(settings.microphones, names(after));
            assert_eq!(
                settings.selected_microphone.as_deref(),
                after.first().copied()
            );
        }
    }
}
