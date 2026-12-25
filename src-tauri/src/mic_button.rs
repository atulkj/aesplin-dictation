//! The record button on a dictation microphone (Nuance PowerMic, Philips
//! SpeechMike, Olympus and similar) as a second way to dictate.
//!
//! These microphones report their buttons as USB HID reports, and their
//! layouts differ by model and firmware. Rather than hard-coding layouts,
//! the button is *learned*: the user presses and releases it once, and the
//! single bit that went on and off is remembered (device, byte, bit). From
//! then on that bit drives dictation like the keyboard shortcut, with its own
//! hold-to-talk or tap-to-toggle setting (`mic_button_activation`).
//!
//! A slide switch (SpeechMike Premium Air SMP4010 and other "INT" slider
//! SpeechMikes, which have REC, STOP, PLAY and rewind positions and no record
//! button) reports its position as one bit that stays on while the switch
//! sits there, so sliding from STOP to REC turns one bit off and another on
//! in the same report. It is learned by sliding to REC and back, and then
//! always works like holding a button: REC starts, sliding away stops.
//!
//! Microphones that are set up to send a keystroke instead (for example a
//! SpeechMike configured in Philips SpeechControl) need none of this: their
//! keystroke is simply chosen as the shortcut.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::settings::{get_settings, write_settings};

/// How presses of the dictation-mic button name themselves to the shortcut handler.
pub const SOURCE: &str = "mic-button";

/// A learned microphone button: which device, and which bit of its input
/// report is the button.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct MicButtonBinding {
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    /// Byte offset in the input report, as hidapi returns it.
    pub byte_index: u32,
    /// The one bit of that byte that is set while the button is down (or
    /// while a slide switch is at REC).
    pub mask: u8,
    /// Shown in Settings ("PowerMic III").
    pub device_name: String,
    /// The bit is a slide switch's REC position, not a button.
    #[serde(default)]
    pub slider: bool,
}

impl MicButtonBinding {
    fn is_pressed(&self, report: &[u8]) -> Option<bool> {
        report
            .get(self.byte_index as usize)
            .map(|byte| byte & self.mask != 0)
    }
}

/// SpeechMikes and the PowerMic 4 send other 9-byte reports besides button
/// events: wireless status (0x94) and motion (0x9E, picked up or laid down).
/// Their later bytes mean something else, so they are not button states.
fn is_status_report(vendor_id: u16, product_id: u16, report: &[u8]) -> bool {
    let speechmike_protocol = vendor_id == 0x0911 || (vendor_id, product_id) == (0x0554, 0x0064);
    speechmike_protocol && matches!(report.first(), Some(0x94 | 0x9e))
}

/// A slide switch stays where it is put, so it always works like holding a
/// button; a real button has its own `mic_button_activation`.
pub fn activation(settings: &crate::settings::AppSettings) -> crate::settings::ShortcutActivation {
    if settings.mic_button.as_ref().is_some_and(|b| b.slider) {
        crate::settings::ShortcutActivation::PushToTalk
    } else {
        settings.mic_button_activation
    }
}

/// Generic desktop keyboards and mice are never dictation buttons, and
/// learning from them would pick up ordinary typing.
fn is_ordinary_input_device(usage_page: u16, usage: u16) -> bool {
    usage_page == 0x01 && matches!(usage, 0x01 | 0x02 | 0x06)
}

/// Philips and Nuance. Some of their microphones are also a mouse.
const DICTATION_MICROPHONE_MAKERS: [u16; 2] = [0x0911, 0x0554];

/// Which of a device's uses (usage page and usage) to open while learning, if any.
/// To Windows each use is a device of its own. A Mac lists one device once for each
/// use, and opening any of them hears the whole device. So a mouse there is left
/// out altogether, or a click would be learned.
pub fn use_to_open(vendor_id: u16, uses: &[(u16, u16)]) -> Option<(u16, u16)> {
    let is_ordinary = |&(page, usage): &(u16, u16)| is_ordinary_input_device(page, usage);
    if uses.iter().any(is_ordinary) && !DICTATION_MICROPHONE_MAKERS.contains(&vendor_id) {
        return None;
    }
    uses.iter().copied().find(|this| !is_ordinary(this))
}

/// How long learning waits for a press and release.
const LEARN_TIMEOUT: Duration = Duration::from_secs(15);
/// Devices opened at once while learning.
const LEARN_MAX_DEVICES: usize = 48;
/// Largest input report read.
const REPORT_BUFFER: usize = 256;
/// Changed reports written to the log while learning, so a microphone that
/// does not learn can be looked into from its log.
const LEARN_LOG_LINES: usize = 200;

/// The bit that turned on (a press, or a slide switch arriving at a
/// position), waiting to go back off.
#[derive(Clone, Copy)]
struct Candidate {
    byte: usize,
    mask: u8,
    /// The byte's value while pressed.
    pressed: u8,
    /// The byte's value before: what it returns to on release.
    before: u8,
    slider: bool,
}

/// What learning found: the byte, the bit, and whether it is a slide switch.
type Learned = (usize, u8, bool);

/// Finds the single bit that goes on and off while the user presses and
/// releases a button (or slides a switch to REC and back), ignoring devices
/// whose reports change in other ways (trackballs, level meters).
#[derive(Default)]
struct Learner {
    /// Per device: the last report with no candidate press.
    baselines: Vec<Option<Vec<u8>>>,
    /// Per device: the bit that turned on, waiting for it to turn off.
    candidates: Vec<Option<Candidate>>,
    /// Per device: the baseline is still the first report ever seen.
    baseline_is_first: Vec<bool>,
}

impl Learner {
    fn new(devices: usize) -> Self {
        Self {
            baselines: vec![None; devices],
            candidates: vec![None; devices],
            baseline_is_first: vec![false; devices],
        }
    }

    /// Feeds one report from one device. Returns what was learned once a
    /// single bit has gone on and back off.
    fn feed(&mut self, device: usize, report: &[u8]) -> Option<Learned> {
        let Some(baseline) = self.baselines[device].clone() else {
            self.baselines[device] = Some(report.to_vec());
            self.baseline_is_first[device] = true;
            return None;
        };
        let baseline_is_first = std::mem::replace(&mut self.baseline_is_first[device], false);
        if baseline.len() != report.len() {
            self.baselines[device] = Some(report.to_vec());
            self.candidates[device] = None;
            return None;
        }

        if let Some(c) = self.candidates[device] {
            if report[c.byte] == c.pressed {
                // Still held (other bytes may change meanwhile).
                return None;
            }
            if report[c.byte] == c.before {
                // Released, or the switch slid straight back: learned.
                return Some((c.byte, c.mask, c.slider));
            }
            // The byte changed some other way: it was noise, not a button.
            self.candidates[device] = None;
            self.baselines[device] = Some(report.to_vec());
            return None;
        }

        match one_change(&baseline, report) {
            // Pressed, or a switch slid to a position: one bit newly on
            // (and, for a switch, the old position's bit off), nothing else.
            Some((byte, on, off)) if on != 0 && !(baseline_is_first && off != 0) => {
                self.candidates[device] = Some(Candidate {
                    byte,
                    mask: on,
                    pressed: report[byte],
                    before: baseline[byte],
                    slider: off != 0,
                });
                None
            }
            // The first report seen was already the pressed state (devices
            // that only report on change): this release, or the switch
            // sliding back to where it started, identifies the bit.
            Some((byte, on, off)) if baseline_is_first && off != 0 => Some((byte, off, on != 0)),
            _ => {
                // Noise (or nothing changed): follow it.
                self.baselines[device] = Some(report.to_vec());
                None
            }
        }
    }
}

/// If `after` differs from `before` in one byte only, by at most one bit
/// turning on and at most one bit turning off, that byte and the two bits
/// (`on`, `off`; zero when none). Both at once is a slide switch moving.
fn one_change(before: &[u8], after: &[u8]) -> Option<(usize, u8, u8)> {
    let mut change = None;
    for (index, (old, new)) in before.iter().zip(after).enumerate() {
        if old == new {
            continue;
        }
        let (on, off) = (new & !old, old & !new);
        if change.is_some() || on.count_ones() > 1 || off.count_ones() > 1 {
            return None;
        }
        change = Some((index, on, off));
    }
    change
}

/// Turns the button's reports into press and release edges.
struct EdgeDetector {
    pressed: bool,
}

impl EdgeDetector {
    fn new() -> Self {
        Self { pressed: false }
    }

    fn feed(&mut self, binding: &MicButtonBinding, report: &[u8]) -> Option<bool> {
        let now = binding.is_pressed(report)?;
        if now == self.pressed {
            return None;
        }
        self.pressed = now;
        Some(now)
    }
}

/// Managed state: which listener thread is current, and whether learning
/// is running (the listener pauses meanwhile).
pub struct MicButtonState {
    generation: AtomicU64,
    learning: Arc<AtomicBool>,
    cancel_learning: Arc<AtomicBool>,
}

impl MicButtonState {
    pub fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            learning: Arc::new(AtomicBool::new(false)),
            cancel_learning: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn device_name(manufacturer: Option<&str>, product: Option<&str>, vid: u16, pid: u16) -> String {
    match (manufacturer.map(str::trim), product.map(str::trim)) {
        (_, Some(product)) if !product.is_empty() => product.to_string(),
        (Some(manufacturer), _) if !manufacturer.is_empty() => manufacturer.to_string(),
        _ => format!("USB device {vid:04x}:{pid:04x}"),
    }
}

/// Starts (or restarts) the listener for the saved button, if any.
pub fn restart_listener(app: &AppHandle) {
    let Some(state) = app.try_state::<MicButtonState>() else {
        return;
    };
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let Some(binding) = get_settings(app).mic_button else {
        return;
    };
    let app = app.clone();
    let learning = Arc::clone(&state.learning);
    let _ = thread::Builder::new()
        .name("mic-button".into())
        .spawn(move || listen(app, binding, generation, learning));
}

fn is_current(app: &AppHandle, generation: u64) -> bool {
    app.try_state::<MicButtonState>()
        .is_some_and(|s| s.generation.load(Ordering::SeqCst) == generation)
}

/// Reads the button until the binding changes; reconnects when the
/// microphone is unplugged and plugged back in.
fn listen(app: AppHandle, binding: MicButtonBinding, generation: u64, learning: Arc<AtomicBool>) {
    info!(
        "Listening for the microphone button on {} ({:04x}:{:04x})",
        binding.device_name, binding.vendor_id, binding.product_id
    );
    let mut announced_missing = false;
    while is_current(&app, generation) {
        match open_bound_device(&binding) {
            Ok(device) => {
                announced_missing = false;
                read_button(&app, &binding, &device, generation, &learning);
            }
            Err(e) => {
                if !announced_missing {
                    debug!("Microphone button device not available: {e}");
                    announced_missing = true;
                }
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
    debug!("Microphone button listener {generation} stopped");
}

fn open_bound_device(binding: &MicButtonBinding) -> Result<hidapi::HidDevice, String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    // Prefer the exact collection learned; Linux hidraw may not report usages.
    let mut fallback = None;
    for info in api.device_list() {
        if info.vendor_id() != binding.vendor_id || info.product_id() != binding.product_id {
            continue;
        }
        if info.usage_page() == binding.usage_page && info.usage() == binding.usage {
            return info.open_device(&api).map_err(|e| e.to_string());
        }
        if fallback.is_none() && !is_ordinary_input_device(info.usage_page(), info.usage()) {
            fallback = Some(info.path().to_owned());
        }
    }
    match fallback {
        Some(path) => api.open_path(&path).map_err(|e| e.to_string()),
        None => Err("not connected".into()),
    }
}

fn read_button(
    app: &AppHandle,
    binding: &MicButtonBinding,
    device: &hidapi::HidDevice,
    generation: u64,
    learning: &AtomicBool,
) {
    let mut edges = EdgeDetector::new();
    let mut buf = [0u8; REPORT_BUFFER];
    // The dictation the button starts (see `dictation_modes`). A release goes
    // to the same one, even if the setting changed while it was held.
    let mut binding_id = crate::dictation_modes::mic_button_binding(app);
    while is_current(app, generation) {
        let len = match device.read_timeout(&mut buf, 250) {
            Ok(len) => len,
            Err(e) => {
                warn!("Microphone button read failed (unplugged?): {e}");
                // A press without its release would leave dictation running.
                if edges.pressed {
                    crate::shortcut::handler::handle_shortcut_event(app, binding_id, SOURCE, false);
                }
                return;
            }
        };
        if len == 0 || learning.load(Ordering::SeqCst) {
            continue;
        }
        if is_status_report(binding.vendor_id, binding.product_id, &buf[..len]) {
            continue;
        }
        if let Some(pressed) = edges.feed(binding, &buf[..len]) {
            debug!("Microphone button {}", if pressed { "down" } else { "up" });
            if pressed {
                binding_id = crate::dictation_modes::mic_button_binding(app);
            }
            crate::shortcut::handler::handle_shortcut_event(app, binding_id, SOURCE, pressed);
        }
    }
}

/// Waits for the user to press and release a microphone button, and saves
/// it. `Ok(None)`: nothing was pressed in time, or learning was cancelled.
pub fn learn(app: &AppHandle) -> Result<Option<MicButtonBinding>, String> {
    let state = app
        .try_state::<MicButtonState>()
        .ok_or("Microphone button support is not ready")?;
    if state.learning.swap(true, Ordering::SeqCst) {
        return Err("Already waiting for a button".into());
    }
    state.cancel_learning.store(false, Ordering::SeqCst);
    let result = learn_inner(&state.cancel_learning);
    state.learning.store(false, Ordering::SeqCst);

    if let Ok(Some(binding)) = &result {
        info!(
            "Learned microphone {}: {} byte {} mask {:#04x}",
            if binding.slider {
                "slide switch"
            } else {
                "button"
            },
            binding.device_name,
            binding.byte_index,
            binding.mask
        );
        let mut settings = get_settings(app);
        settings.mic_button = Some(binding.clone());
        write_settings(app, settings);
        restart_listener(app);
    }
    result
}

fn learn_inner(cancel: &AtomicBool) -> Result<Option<MicButtonBinding>, String> {
    let api = hidapi::HidApi::new().map_err(|e| format!("USB devices unavailable: {e}"))?;
    let mut devices = Vec::new();
    for info in api.device_list() {
        if devices.len() >= LEARN_MAX_DEVICES {
            break;
        }
        let uses: Vec<_> = api
            .device_list()
            .filter(|other| other.path() == info.path())
            .map(|other| (other.usage_page(), other.usage()))
            .collect();
        if use_to_open(info.vendor_id(), &uses) != Some((info.usage_page(), info.usage())) {
            continue;
        }
        // Keyboards and mice the OS holds exclusively fail to open; skip them.
        let Ok(device) = info.open_device(&api) else {
            continue;
        };
        if device.set_blocking_mode(false).is_err() {
            continue;
        }
        let binding = MicButtonBinding {
            vendor_id: info.vendor_id(),
            product_id: info.product_id(),
            usage_page: info.usage_page(),
            usage: info.usage(),
            byte_index: 0,
            mask: 0,
            device_name: device_name(
                info.manufacturer_string(),
                info.product_string(),
                info.vendor_id(),
                info.product_id(),
            ),
            slider: false,
        };
        devices.push((device, binding));
    }
    debug!(
        "Learning microphone button across {} HID devices",
        devices.len()
    );
    if devices.is_empty() {
        return Err("No USB microphone buttons were found. Is the microphone plugged in?".into());
    }

    let mut learner = Learner::new(devices.len());
    let mut buf = [0u8; REPORT_BUFFER];
    let mut last_logged: Vec<Vec<u8>> = vec![Vec::new(); devices.len()];
    let mut log_lines = 0;
    let started = Instant::now();
    while started.elapsed() < LEARN_TIMEOUT {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let mut idle = true;
        for (index, (device, binding)) in devices.iter().enumerate() {
            // Drain everything queued on this device.
            while let Ok(len) = device.read(&mut buf) {
                if len == 0 {
                    break;
                }
                idle = false;
                let report = &buf[..len];
                if log_lines < LEARN_LOG_LINES && last_logged[index] != report {
                    log_lines += 1;
                    last_logged[index] = report.to_vec();
                    info!(
                        "Learning: {} ({:04x}:{:04x}, usage {:04x}:{:04x}) sent {}",
                        binding.device_name,
                        binding.vendor_id,
                        binding.product_id,
                        binding.usage_page,
                        binding.usage,
                        hex(report)
                    );
                }
                if is_status_report(binding.vendor_id, binding.product_id, report) {
                    continue;
                }
                if let Some((byte, mask, slider)) = learner.feed(index, report) {
                    return Ok(Some(MicButtonBinding {
                        byte_index: byte as u32,
                        mask,
                        slider,
                        ..binding.clone()
                    }));
                }
            }
        }
        if idle {
            thread::sleep(Duration::from_millis(5));
        }
    }
    Ok(None)
}

/// A report as hex bytes for the log: "80 00 00 00 00 00 00 00 01".
fn hex(report: &[u8]) -> String {
    report
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn cancel_learning(app: &AppHandle) {
    if let Some(state) = app.try_state::<MicButtonState>() {
        state.cancel_learning.store(true, Ordering::SeqCst);
    }
}

pub fn forget(app: &AppHandle) {
    let mut settings = get_settings(app);
    settings.mic_button = None;
    write_settings(app, settings);
    restart_listener(app);
}

// --- Commands --------------------------------------------------------------

/// Waits up to 15 seconds for a microphone button press and release, then
/// saves it. Returns the learned button, or null if none was pressed.
#[tauri::command]
#[specta::specta]
pub async fn learn_mic_button(app: AppHandle) -> Result<Option<MicButtonBinding>, String> {
    tauri::async_runtime::spawn_blocking(move || learn(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub fn cancel_mic_button_learning(app: AppHandle) {
    cancel_learning(&app);
}

#[tauri::command]
#[specta::specta]
pub fn forget_mic_button(app: AppHandle) {
    forget(&app);
}

/// Sets how the microphone button starts and stops dictation, apart from
/// the keyboard shortcut.
#[tauri::command]
#[specta::specta]
pub fn change_mic_button_activation_setting(
    app: AppHandle,
    activation: crate::settings::ShortcutActivation,
) {
    let mut settings = get_settings(&app);
    settings.mic_button_activation = activation;
    write_settings(&app, settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(byte_index: u32, mask: u8) -> MicButtonBinding {
        MicButtonBinding {
            vendor_id: 0x0554,
            product_id: 0x1001,
            usage_page: 0xff00,
            usage: 1,
            byte_index,
            mask,
            device_name: "PowerMic".into(),
            slider: false,
        }
    }

    #[test]
    fn a_mouse_or_keyboard_is_not_learned_from() {
        const LOGITECH: u16 = 0x046d;
        const PHILIPS: u16 = 0x0911;
        const NUANCE: u16 = 0x0554;
        let (mouse, pointer, keyboard) = ((1, 2), (1, 1), (1, 6));
        let (media_keys, own) = ((0x0c, 1), (0xffa0, 1));
        for (maker, uses, expected) in [
            // On Windows, each on its own.
            (LOGITECH, vec![mouse], None),
            (LOGITECH, vec![keyboard], None),
            (PHILIPS, vec![mouse], None),
            (PHILIPS, vec![own], Some(own)),
            // On a Mac, one device with all of its uses.
            (LOGITECH, vec![mouse, pointer], None),
            (LOGITECH, vec![mouse, pointer, media_keys, own], None),
            (LOGITECH, vec![keyboard, media_keys], None),
            (PHILIPS, vec![mouse, pointer], None),
            (PHILIPS, vec![mouse, pointer, own], Some(own)),
            (NUANCE, vec![(1, 0)], Some((1, 0))),
            // Another maker's microphone.
            (0x07b4, vec![media_keys, own], Some(media_keys)),
        ] {
            assert_eq!(use_to_open(maker, &uses), expected, "{maker:04x} {uses:?}");
        }
    }

    #[test]
    fn learns_a_press_and_release() {
        let mut learner = Learner::new(1);
        assert_eq!(learner.feed(0, &[0, 0, 0]), None); // idle baseline
        assert_eq!(learner.feed(0, &[0, 0x04, 0]), None); // pressed
        assert_eq!(learner.feed(0, &[0, 0x04, 0]), None); // still held
        assert_eq!(learner.feed(0, &[0, 0, 0]), Some((1, 0x04, false))); // released
    }

    #[test]
    fn learns_when_the_first_report_is_the_press() {
        // Devices that only report on change: the press is the first report.
        let mut learner = Learner::new(1);
        assert_eq!(learner.feed(0, &[0x01, 0x10]), None);
        assert_eq!(learner.feed(0, &[0x01, 0x00]), Some((1, 0x10, false)));
    }

    #[test]
    fn ignores_noisy_devices() {
        // A trackball changing several bits at once never becomes a button.
        let mut learner = Learner::new(2);
        assert_eq!(learner.feed(0, &[0, 0, 0]), None);
        assert_eq!(learner.feed(0, &[0, 0x37, 0x81]), None);
        assert_eq!(learner.feed(0, &[0, 0x12, 0x80]), None);
        assert_eq!(learner.feed(0, &[0, 0x00, 0x00]), None);
        // Meanwhile the real button on the second device is learned.
        assert_eq!(learner.feed(1, &[0, 0]), None);
        assert_eq!(learner.feed(1, &[0x02, 0]), None);
        assert_eq!(learner.feed(1, &[0, 0]), Some((0, 0x02, false)));
    }

    #[test]
    fn a_second_change_while_held_does_not_confuse_learning() {
        let mut learner = Learner::new(1);
        learner.feed(0, &[0, 0]);
        learner.feed(0, &[0x08, 0]);
        // Something else moves while the button is held.
        assert_eq!(learner.feed(0, &[0x08, 0x55]), None);
        assert_eq!(learner.feed(0, &[0x00, 0x55]), Some((0, 0x08, false)));
    }

    #[test]
    fn a_trackball_nudge_is_not_learned_as_a_button() {
        // One bit on, then a different bit of the same byte: movement.
        let mut learner = Learner::new(1);
        learner.feed(0, &[0, 0x00]);
        assert_eq!(learner.feed(0, &[0, 0x01]), None);
        assert_eq!(learner.feed(0, &[0, 0x02]), None);
        assert_eq!(learner.feed(0, &[0, 0x00]), None);
        // A real press and release afterwards is still learned.
        assert_eq!(learner.feed(0, &[0x40, 0x00]), None);
        assert_eq!(learner.feed(0, &[0x00, 0x00]), Some((0, 0x40, false)));
    }

    #[test]
    fn one_change_rules() {
        assert_eq!(one_change(&[0, 0], &[0, 0]), None);
        assert_eq!(one_change(&[0, 0], &[0, 1]), Some((1, 1, 0)));
        assert_eq!(one_change(&[0, 3], &[0, 1]), Some((1, 0, 2)));
        // A slide switch: one bit off and another on in the same byte.
        assert_eq!(one_change(&[0, 2], &[0, 1]), Some((1, 1, 2)));
        assert_eq!(one_change(&[0, 0], &[1, 1]), None);
        assert_eq!(one_change(&[0, 0], &[0, 3]), None);
        assert_eq!(one_change(&[0, 3], &[0, 4]), None);
    }

    // SpeechMike Premium Air (SMP4010) event reports, as Google's and
    // Philips's dictation_support kit decodes them: byte 0 0x80 is a button
    // event, and byte 8 holds the switch: 0x01 REC, 0x02 STOP, 0x04 PLAY,
    // 0x10 rewind. The switch's bit is in every report.
    const AT_REC: [u8; 9] = [0x80, 0, 0, 0, 0, 0, 0, 0, 0x01];
    const AT_STOP: [u8; 9] = [0x80, 0, 0, 0, 0, 0, 0, 0, 0x02];
    const AT_PLAY: [u8; 9] = [0x80, 0, 0, 0, 0, 0, 0, 0, 0x04];

    #[test]
    fn learns_a_slide_switch_from_stop_to_rec_and_back() {
        // The switch only reports when it moves: the first report is REC.
        let mut learner = Learner::new(1);
        assert_eq!(learner.feed(0, &AT_REC), None);
        assert_eq!(learner.feed(0, &AT_STOP), Some((8, 0x01, true)));
    }

    /// A learner that has already followed the switch to STOP.
    fn learner_at_stop() -> Learner {
        let mut learner = Learner::new(1);
        let mut noise = AT_STOP;
        noise[3] = 0xff;
        learner.feed(0, &noise);
        assert_eq!(learner.feed(0, &AT_STOP), None);
        learner
    }

    #[test]
    fn learns_a_slide_switch_after_an_earlier_report() {
        let mut learner = learner_at_stop();
        assert_eq!(learner.feed(0, &AT_REC), None);
        assert_eq!(learner.feed(0, &AT_REC), None);
        assert_eq!(learner.feed(0, &AT_STOP), Some((8, 0x01, true)));
    }

    #[test]
    fn a_switch_moving_on_is_not_learned() {
        // STOP to PLAY to rewind: never back, so nothing is learned.
        let mut learner = learner_at_stop();
        assert_eq!(learner.feed(0, &AT_PLAY), None);
        let mut at_rewind = AT_PLAY;
        at_rewind[8] = 0x10;
        assert_eq!(learner.feed(0, &at_rewind), None);
    }

    #[test]
    fn a_button_pressed_with_the_switch_at_stop_is_a_button() {
        // F1 (byte 7, 0x02) while the switch sits at STOP.
        let mut learner = learner_at_stop();
        let mut f1 = AT_STOP;
        f1[7] = 0x02;
        assert_eq!(learner.feed(0, &f1), None);
        assert_eq!(learner.feed(0, &AT_STOP), Some((7, 0x02, false)));
    }

    #[test]
    fn the_switch_at_rec_is_held() {
        let mut b = binding(8, 0x01);
        b.slider = true;
        let mut edges = EdgeDetector::new();
        assert_eq!(edges.feed(&b, &AT_STOP), None);
        assert_eq!(edges.feed(&b, &AT_REC), Some(true));
        assert_eq!(edges.feed(&b, &AT_STOP), Some(false));
        assert_eq!(edges.feed(&b, &AT_PLAY), None);
    }

    #[test]
    fn speechmike_status_reports_are_not_buttons() {
        let laid_down = [0x9e, 0, 0, 0, 0, 0, 0, 0, 0x01];
        let wireless = [0x94, 0, 0, 0, 0, 0x01, 0x02, 0, 0];
        assert!(is_status_report(0x0911, 0x0c1d, &laid_down));
        assert!(is_status_report(0x0911, 0x0c1d, &wireless));
        assert!(is_status_report(0x0554, 0x0064, &laid_down));
        assert!(!is_status_report(0x0911, 0x0c1d, &AT_REC));
        // Other microphones' reports are left alone.
        assert!(!is_status_report(0x0554, 0x1001, &[0x9e, 0x04, 0]));
    }

    #[test]
    fn a_slide_switch_always_works_like_holding() {
        let mut settings = crate::settings::get_default_settings();
        settings.mic_button_activation = crate::settings::ShortcutActivation::Toggle;
        let mut b = binding(8, 0x01);
        settings.mic_button = Some(b.clone());
        assert_eq!(
            activation(&settings),
            crate::settings::ShortcutActivation::Toggle
        );
        b.slider = true;
        settings.mic_button = Some(b);
        assert_eq!(
            activation(&settings),
            crate::settings::ShortcutActivation::PushToTalk
        );
    }

    #[test]
    fn bindings_saved_before_sliders_load() {
        let saved = r#"{"vendor_id":1364,"product_id":4097,"usage_page":65280,"usage":1,
            "byte_index":1,"mask":4,"device_name":"PowerMic"}"#;
        let b: MicButtonBinding = serde_json::from_str(saved).unwrap();
        assert!(!b.slider);
    }

    #[test]
    fn edges_follow_the_learned_bit_only() {
        let b = binding(1, 0x04);
        let mut edges = EdgeDetector::new();
        assert_eq!(edges.feed(&b, &[0, 0x00]), None);
        assert_eq!(edges.feed(&b, &[0, 0x04]), Some(true));
        assert_eq!(edges.feed(&b, &[0xff, 0x05]), None); // still down
        assert_eq!(edges.feed(&b, &[0, 0x01]), Some(false));
        assert_eq!(edges.feed(&b, &[0]), None); // short report: ignored
    }

    #[test]
    fn keyboards_and_mice_are_excluded() {
        assert!(is_ordinary_input_device(0x01, 0x06));
        assert!(is_ordinary_input_device(0x01, 0x02));
        assert!(!is_ordinary_input_device(0xff00, 0x01));
        assert!(!is_ordinary_input_device(0x0c, 0x01));
    }

    #[test]
    fn device_names() {
        assert_eq!(
            device_name(Some("Nuance"), Some("PowerMic III"), 1, 2),
            "PowerMic III"
        );
        assert_eq!(device_name(Some("Philips"), Some(" "), 1, 2), "Philips");
        assert_eq!(
            device_name(None, None, 0x0554, 0x1001),
            "USB device 0554:1001"
        );
    }
}
