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
    /// The one bit of that byte that is set while the button is down.
    pub mask: u8,
    /// Shown in Settings ("PowerMic III").
    pub device_name: String,
}

impl MicButtonBinding {
    fn is_pressed(&self, report: &[u8]) -> Option<bool> {
        report
            .get(self.byte_index as usize)
            .map(|byte| byte & self.mask != 0)
    }
}

/// Generic desktop keyboards and mice are never dictation buttons, and
/// learning from them would pick up ordinary typing.
fn is_ordinary_input_device(usage_page: u16, usage: u16) -> bool {
    usage_page == 0x01 && matches!(usage, 0x02 | 0x06)
}

/// How long learning waits for a press and release.
const LEARN_TIMEOUT: Duration = Duration::from_secs(15);
/// Devices opened at once while learning.
const LEARN_MAX_DEVICES: usize = 48;
/// Largest input report read.
const REPORT_BUFFER: usize = 256;

/// Finds the single bit that goes on and off while the user presses and
/// releases a button, ignoring devices whose reports change in other ways
/// (trackballs, level meters).
#[derive(Default)]
struct Learner {
    /// Per device: the last report with no candidate press.
    baselines: Vec<Option<Vec<u8>>>,
    /// Per device: the bit that turned on (byte, mask, the byte's value
    /// while pressed), waiting for it to turn off.
    candidates: Vec<Option<(usize, u8, u8)>>,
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

    /// Feeds one report from one device. Returns `(byte, mask)` once a single
    /// bit has gone on and back off.
    fn feed(&mut self, device: usize, report: &[u8]) -> Option<(usize, u8)> {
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

        if let Some((byte, mask, pressed_value)) = self.candidates[device] {
            if report[byte] == pressed_value {
                // Still held (other bytes may change meanwhile).
                return None;
            }
            if report[byte] == pressed_value & !mask {
                // Exactly that bit went back off: learned.
                return Some((byte, mask));
            }
            // The byte changed some other way: it was noise, not a button.
            self.candidates[device] = None;
            self.baselines[device] = Some(report.to_vec());
            return None;
        }

        match single_bit_change(&baseline, report) {
            // Pressed: one bit newly on, nothing else changed.
            Some((byte, mask, true)) => {
                self.candidates[device] = Some((byte, mask, report[byte]));
                None
            }
            // The first report seen was already the pressed state (devices
            // that only report on change): this release identifies the bit.
            Some((byte, mask, false)) if baseline_is_first => Some((byte, mask)),
            _ => {
                // Noise (or nothing changed): follow it.
                self.baselines[device] = Some(report.to_vec());
                None
            }
        }
    }
}

/// If `after` differs from `before` in exactly one bit, that bit's byte,
/// mask, and whether it turned on.
fn single_bit_change(before: &[u8], after: &[u8]) -> Option<(usize, u8, bool)> {
    let mut change = None;
    for (index, (old, new)) in before.iter().zip(after).enumerate() {
        let diff = old ^ new;
        if diff == 0 {
            continue;
        }
        if change.is_some() || diff.count_ones() != 1 {
            return None;
        }
        change = Some((index, diff, new & diff != 0));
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
            "Learned microphone button: {} byte {} mask {:#04x}",
            binding.device_name, binding.byte_index, binding.mask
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
        if is_ordinary_input_device(info.usage_page(), info.usage()) {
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
                if let Some((byte, mask)) = learner.feed(index, &buf[..len]) {
                    return Ok(Some(MicButtonBinding {
                        byte_index: byte as u32,
                        mask,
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
        }
    }

    #[test]
    fn learns_a_press_and_release() {
        let mut learner = Learner::new(1);
        assert_eq!(learner.feed(0, &[0, 0, 0]), None); // idle baseline
        assert_eq!(learner.feed(0, &[0, 0x04, 0]), None); // pressed
        assert_eq!(learner.feed(0, &[0, 0x04, 0]), None); // still held
        assert_eq!(learner.feed(0, &[0, 0, 0]), Some((1, 0x04))); // released
    }

    #[test]
    fn learns_when_the_first_report_is_the_press() {
        // Devices that only report on change: the press is the first report.
        let mut learner = Learner::new(1);
        assert_eq!(learner.feed(0, &[0x01, 0x10]), None);
        assert_eq!(learner.feed(0, &[0x01, 0x00]), Some((1, 0x10)));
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
        assert_eq!(learner.feed(1, &[0, 0]), Some((0, 0x02)));
    }

    #[test]
    fn a_second_change_while_held_does_not_confuse_learning() {
        let mut learner = Learner::new(1);
        learner.feed(0, &[0, 0]);
        learner.feed(0, &[0x08, 0]);
        // Something else moves while the button is held.
        assert_eq!(learner.feed(0, &[0x08, 0x55]), None);
        assert_eq!(learner.feed(0, &[0x00, 0x55]), Some((0, 0x08)));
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
        assert_eq!(learner.feed(0, &[0x00, 0x00]), Some((0, 0x40)));
    }

    #[test]
    fn single_bit_change_rules() {
        assert_eq!(single_bit_change(&[0, 0], &[0, 0]), None);
        assert_eq!(single_bit_change(&[0, 0], &[0, 1]), Some((1, 1, true)));
        assert_eq!(single_bit_change(&[0, 3], &[0, 1]), Some((1, 2, false)));
        assert_eq!(single_bit_change(&[0, 0], &[1, 1]), None);
        assert_eq!(single_bit_change(&[0, 0], &[0, 3]), None);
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
