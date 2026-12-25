//! TEMPORARY, never merged: drives the real app on a real Mac desktop and
//! writes what happened, with times, to a results file. The checks are those of
//! the Windows self-test, under the same names, so the two can be compared.
//!
//! It runs only when `AESPLIN_SELFTEST` names a folder, which
//! `scripts/ci/selftest/run.sh` prepares:
//! - `box.json`: what the text box in another process (`box.swift`) holds, where
//!   its cursor is, and whether that window is in front, written by that process.
//! - `speech/*.wav`: a made-up note, spoken by the Mac's own voices.
//! - `results.txt`: `PASS | check | detail`, `FAIL | ...` or `INFO | ...`.
//! - `shots/`: screenshots, taken by `run.sh` when asked.
//!
//! Each check starts from a clean state and has a time limit, so one that fails
//! or hangs doesn't stop the rest. The app exits with 0 only if all passed.

use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::bring_back::{self, Recording};
use crate::card::{self, CardButton, CardText, Message};
use crate::dictation_modes::DictationMode;
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::paste_last;
use crate::tray::{self, TrayIconState};

#[path = "selftest/os_mac.rs"]
mod os;

const FOLDER: &str = "AESPLIN_SELFTEST";
/// The app always exits by then, whatever hangs.
const OVERALL_LIMIT: Duration = Duration::from_secs(16 * 60);

const MIC_TITLE: &str = "Aesplin Dictation microphone";
const CARD_TITLE: &str = "Aesplin Dictation message";
const DOT_TITLE: &str = "Aesplin Dictation cursor dot";

/// `MODEL_ID` in `src/aesplin/strings.ts`.
const MEDICAL_MODEL: &str = "handy-computer/medasr-gguf/medasr-Q8_0.gguf";

/// The floating microphone's and the dot's colours.
const BLUE: [u8; 3] = [0x1f, 0x6f, 0xd1];
const GREY: [u8; 3] = [0x7b, 0x86, 0x94];
const RED: [u8; 3] = [0xdc, 0x26, 0x26];
const AMBER: [u8; 3] = [0xd9, 0x77, 0x06];

const OLD_CLIPBOARD: &str = "what the doctor had copied before \u{e9}\u{b5}";
const CHEST_PAIN: &str = "The chest pain.";
/// Its odd words are looked for in the logs afterwards (`run.sh`).
const LINES: &str =
    "Zebrafinch: EF \u{2265} 55 %.\n\u{c9}tat normal, \u{b5} = 3.\n\nPlan: caf\u{e9} quagmire";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    fn middle(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

/// What `box.swift` writes, 25 times a second.
#[derive(Clone, Debug, Deserialize)]
struct BoxState {
    /// Goes up with every write.
    n: u64,
    form: isize,
    #[serde(rename = "box")]
    text_box: isize,
    text: String,
    foreground: bool,
    /// How often the window has stopped being the active one.
    deactivated: u64,
    /// Left, top, right and bottom of its cursor.
    caret: [i32; 4],
}

type Outcome = Result<String, String>;

struct Test {
    app: AppHandle,
    folder: PathBuf,
    started: Instant,
    results: Mutex<()>,
    passed: AtomicUsize,
    failed: AtomicUsize,
}

/// Starts the self-test if it was asked for. Called at the end of setup.
pub fn start(app: &AppHandle) {
    let Some(folder) = std::env::var_os(FOLDER).map(PathBuf::from) else {
        return;
    };
    let test = Arc::new(Test {
        app: app.clone(),
        folder,
        started: Instant::now(),
        results: Mutex::new(()),
        passed: AtomicUsize::new(0),
        failed: AtomicUsize::new(0),
    });
    let watched = Arc::clone(&test);
    std::thread::spawn(move || {
        sleep(OVERALL_LIMIT);
        watched.report("finishes in time", Err("the overall limit passed".into()));
        watched.exit();
    });
    std::thread::spawn(move || {
        if catch_unwind(AssertUnwindSafe(|| test.run_all())).is_err() {
            test.report("the self-test itself", Err("it panicked".into()));
        }
        // Its worker process ends with the app, so this is only a courtesy.
        let app = test.app.clone();
        let _ = test.limited(20, move |_| {
            let _ = app.state::<Arc<TranscriptionManager>>().unload_model();
            Ok(())
        });
        test.exit();
    });
}

fn ms(duration: Duration) -> String {
    format!("{} ms", duration.as_millis())
}

/// Checks until `ready` gives something, and says how long that took.
fn wait<T>(limit_ms: u64, mut ready: impl FnMut() -> Option<T>) -> Option<(T, Duration)> {
    let start = Instant::now();
    loop {
        if let Some(found) = ready() {
            return Some((found, start.elapsed()));
        }
        if start.elapsed() > Duration::from_millis(limit_ms) {
            return None;
        }
        sleep(Duration::from_millis(2));
    }
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
}

/// Waits for a place on the screen to take a colour.
fn becomes((x, y): (i32, i32), colour: [u8; 3], limit_ms: u64) -> Result<Duration, String> {
    wait(limit_ms, || near(os::pixel(x, y), colour).then_some(()))
        .map(|(_, took)| took)
        .ok_or_else(|| {
            format!(
                "the screen at {x},{y} is {:02x?}, not {colour:02x?}",
                os::pixel(x, y)
            )
        })
}

fn ensure(ok: bool, otherwise: impl Into<String>) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| otherwise.into())
}

fn recording(samples: &[f32]) -> Recording {
    Recording::new(
        samples.to_vec(),
        DictationMode::Medical,
        Duration::from_secs(5),
    )
}

/// The words a listener would need to get right.
fn understood(text: &str) -> Result<(), String> {
    let lower = text.to_lowercase();
    ensure(!text.trim().is_empty(), "no text")?;
    ensure(!text.contains(['{', '}']), format!("braces in {text:?}"))?;
    ensure(
        lower.contains("ischemic") || lower.contains("apixaban"),
        format!("neither \"ischemic\" nor \"apixaban\" in {text:?}"),
    )
}

/// Lets go of the keys however a check ends.
struct Keys;
impl Drop for Keys {
    fn drop(&mut self) {
        for key in [os::V, os::SHIFT, os::ALT] {
            if os::is_down(key) {
                os::key(key, false);
            }
        }
    }
}

// --- Reporting -------------------------------------------------------------

impl Test {
    fn line(&self, kind: &str, name: &str, detail: &str) {
        let _one = self.results.lock().unwrap_or_else(|e| e.into_inner());
        let detail = detail.replace('\r', "\\r").replace('\n', "\\n");
        let at = self.started.elapsed().as_secs_f32();
        let line = format!("{kind} | {name} | {detail} [at {at:.1} s]\n");
        print!("{line}");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.folder.join("results.txt"));
        if let Ok(mut file) = file {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn info(&self, name: &str, detail: impl AsRef<str>) {
        self.line("INFO", name, detail.as_ref());
    }

    fn report(&self, name: &str, outcome: Outcome) -> bool {
        let ok = outcome.is_ok();
        let (count, kind) = if ok {
            (&self.passed, "PASS")
        } else {
            (&self.failed, "FAIL")
        };
        count.fetch_add(1, Ordering::SeqCst);
        self.line(kind, name, &outcome.unwrap_or_else(|e| e));
        ok
    }

    /// Runs `work` on a thread of its own, for at most `limit` seconds.
    fn limited<T: Send + 'static>(
        self: &Arc<Self>,
        limit: u64,
        work: impl FnOnce(&Arc<Self>) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (sender, done) = mpsc::channel();
        let test = Arc::clone(self);
        std::thread::spawn(move || {
            os::use_real_pixels();
            let result = catch_unwind(AssertUnwindSafe(|| work(&test)));
            let _ = sender.send(result.unwrap_or_else(|panic| {
                let message = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
                Err(format!("panicked: {}", message.unwrap_or_default()))
            }));
        });
        done.recv_timeout(Duration::from_secs(limit))
            .unwrap_or_else(|e| match e {
                RecvTimeoutError::Timeout => Err(format!(
                    "still not finished after {limit} s (it may disturb the next checks)"
                )),
                RecvTimeoutError::Disconnected => Err("the check's thread died".into()),
            })
    }

    /// One check, from a clean state.
    fn check(
        self: &Arc<Self>,
        name: &str,
        limit: u64,
        work: impl FnOnce(&Arc<Self>) -> Outcome + Send + 'static,
    ) -> bool {
        let outcome = self.limited(limit, |test| {
            test.reset()?;
            work(test)
        });
        self.report(name, outcome)
    }

    fn exit(&self) -> ! {
        let (passed, failed) = (
            self.passed.load(Ordering::SeqCst),
            self.failed.load(Ordering::SeqCst),
        );
        self.line(
            "SUMMARY",
            "app",
            &format!("{passed} passed, {failed} failed"),
        );
        // Lets the settings file and the log reach the disk.
        sleep(Duration::from_secs(1));
        std::process::exit(if failed == 0 && passed > 0 { 0 } else { 1 });
    }

    /// Asks `run.sh` for a picture of the whole screen.
    fn shot(&self, name: &str) {
        if std::env::var_os("AESPLIN_SELFTEST_MENUS").is_some() {
            return;
        }
        let (request, asking) = (self.folder.join("shot.req"), self.folder.join("shot.tmp"));
        let picture = self.folder.join("shots").join(format!("{name}.png"));
        let asked = std::fs::write(&asking, picture.display().to_string())
            .and_then(|()| std::fs::rename(&asking, &request));
        if asked.is_err() || wait(10_000, || (!request.exists()).then_some(())).is_none() {
            self.info("screenshot", format!("{name} was not taken"));
            let _ = std::fs::remove_file(&request);
        }
    }

    // --- The text box ------------------------------------------------------

    /// The latest that the other process has written.
    fn state(&self) -> Result<BoxState, String> {
        let file = self.folder.join("box.json");
        wait(10_000, || {
            serde_json::from_slice(&std::fs::read(&file).ok()?).ok()
        })
        .map(|(state, _)| state)
        .ok_or_else(|| "box.json can't be read: is the text box running?".into())
    }

    /// The next one that it writes from now on.
    fn fresh_state(&self) -> Result<BoxState, String> {
        let before = self.state()?.n;
        wait(5000, || self.state().ok().filter(|s| s.n > before + 1))
            .map(|(state, _)| state)
            .ok_or_else(|| "the text box's process stopped answering".into())
    }

    fn fill_box(&self, text: &str) -> Result<BoxState, String> {
        let state = self.state()?;
        // A Mac that was only just started takes a while.
        wait(15_000, || os::set_text(state.text_box, text).then_some(()))
            .ok_or("the text box didn't take its starting text")?;
        wait(3000, || {
            self.state().ok().filter(|state| state.text == text)
        })
        .map(|(state, _)| state)
        .ok_or_else(|| "the text box didn't show its starting text".into())
    }

    /// The box holds this, as seen by us and by its own process.
    fn box_holds(&self, expected: &str) -> Result<(), String> {
        let state = self.fresh_state()?;
        let seen = os::text(state.text_box).unwrap_or_default();
        ensure(
            seen == expected && state.text == expected,
            format!(
                "the box holds {seen:?} (its process says {:?}), not {expected:?}",
                state.text
            ),
        )
    }

    /// The box's window is in front, and never stopped being since `before`.
    fn front_kept(&self, before: &BoxState) -> Result<(), String> {
        let state = self.fresh_state()?;
        let front = os::foreground();
        ensure(
            front == state.form && state.foreground,
            format!("another window is in front: {}", os::describe(front)),
        )?;
        ensure(
            state.deactivated == before.deactivated,
            "the box's window lost the front for a moment",
        )
    }

    /// Nothing in progress, held or shown; the box empty and in front.
    fn reset(&self) -> Result<(), String> {
        drop(Keys);
        let app = &self.app;
        if tray::dictation_in_progress(app) {
            tray::set_tray_state(app, TrayIconState::Idle);
        }
        paste_last::forget(app);
        bring_back::forget(app);
        notices::clear(app, NoticeSource::Dictation);
        card::close(app);
        os::move_pointer(3, 3);
        let state = self.state()?;
        let in_front = wait(15_000, || {
            if os::foreground() == state.form {
                return Some(());
            }
            os::focus(state.form);
            sleep(Duration::from_millis(50));
            None
        });
        ensure(
            in_front.is_some(),
            format!(
                "couldn't bring the text box to the front; in front is {}",
                os::describe(os::foreground())
            ),
        )?;
        self.fill_box("")?;
        ensure(
            wait(3000, || {
                os::visible_window(CARD_TITLE).is_none().then_some(())
            })
            .is_some(),
            "the card from the last check never closed",
        )
    }

    // --- The app's own log -------------------------------------------------

    fn log_lines(&self, containing: &str) -> Vec<String> {
        let Ok(folder) = crate::portable::app_log_dir(&self.app) else {
            return Vec::new();
        };
        let log = folder.join(format!("{}.log", crate::privacy::LOG_NAME));
        std::fs::read(log)
            .map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .lines()
                    .filter(|line| line.contains(containing))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    // --- Pasting -----------------------------------------------------------

    /// Holds `text`, runs `trigger`, and expects the box to go from `before`
    /// to `expected` once, the old clipboard back, and the box still in front.
    fn pastes(
        &self,
        before: &str,
        text: &str,
        expected: &str,
        trigger: impl FnOnce(&AppHandle),
    ) -> Outcome {
        os::write_clipboard(OLD_CLIPBOARD)?;
        let state = self.fill_box(before)?;
        paste_last::hold(
            &self.app,
            text.into(),
            DictationMode::Medical,
            Instant::now(),
        );
        self.arrives(&state, expected, 8000, trigger)
    }

    fn arrives(
        &self,
        state: &BoxState,
        expected: &str,
        limit_ms: u64,
        trigger: impl FnOnce(&AppHandle),
    ) -> Outcome {
        let quiet = Duration::from_millis(1500);
        let mut sequence = os::clipboard_sequence();
        let start = Instant::now();
        trigger(&self.app);
        let (mut text_after, mut clipboard_after) = (None, None);
        loop {
            if os::clipboard_sequence() != sequence {
                sequence = os::clipboard_sequence();
                clipboard_after = Some(start.elapsed());
            }
            // A busy app takes its time to say what it holds.
            if text_after.is_none() && os::text(state.text_box).as_deref() == Some(expected) {
                text_after = Some(start.elapsed());
            }
            let now = start.elapsed();
            // Until everything has settled, so that a second paste is seen.
            let last = text_after.map(|at| clipboard_after.map_or(at, |c: Duration| c.max(at)));
            if last.is_some_and(|last| now > last + quiet) || now > Duration::from_millis(limit_ms)
            {
                break;
            }
            sleep(Duration::from_millis(2));
        }
        let Some(text_after) = text_after else {
            return Err(format!(
                "after {limit_ms} ms the box holds {:?}, not {expected:?}; notice: {:?}",
                os::text(state.text_box).unwrap_or_default(),
                notices::tray_headline(&self.app).map(|n| n.code),
            ));
        };
        self.box_holds(expected)?;
        let clipboard = os::read_clipboard()?;
        ensure(
            clipboard == OLD_CLIPBOARD,
            format!("the text went in, but the clipboard now holds {clipboard:?}"),
        )?;
        self.front_kept(state)?;
        Ok(format!(
            "text in after {}; old clipboard {}",
            ms(text_after),
            clipboard_after.map_or("never touched".into(), |at| format!(
                "back after {}",
                ms(at)
            ))
        ))
    }

    /// Runs `trigger` and expects nothing at all to happen.
    fn stays(&self, before: &str, trigger: impl FnOnce(&AppHandle)) -> Outcome {
        let state = self.fill_box(before)?;
        let sequence = os::clipboard_sequence();
        trigger(&self.app);
        // Longer than the 2 seconds that it waits for keys to be let go.
        sleep(Duration::from_millis(2500));
        self.box_holds(before)?;
        ensure(
            os::clipboard_sequence() == sequence,
            "nothing went in, but the clipboard was touched",
        )?;
        self.front_kept(&state)?;
        Ok("nothing went in and the clipboard was left alone".into())
    }

    fn paste_method(&self, method: &str) -> Result<(), String> {
        crate::shortcut::change_paste_method_setting(self.app.clone(), method.into())
    }
}

// --- The checks ------------------------------------------------------------

impl Test {
    fn run_all(self: &Arc<Self>) {
        self.limited(120, |test| {
            test.starts();
            Ok(())
        })
        .unwrap_or_else(|e| {
            self.report("the app starts", Err(e));
        });
        // Only the menus, again and again.
        if let Ok(rounds) = std::env::var("AESPLIN_SELFTEST_MENUS") {
            for _ in 0..rounds.parse().unwrap_or(1) {
                self.check("menu on the floating microphone", 40, microphone_menu);
                self.check("menu bar icon", 40, menu_bar_icon);
                self.check("a menu is open when the text is ready", 40, menu_when_ready);
            }
            return;
        }
        self.check("settings: Words moved", 20, words_moved);
        self.check("log: the old log is deleted", 20, old_log_deleted);
        self.pasting();
        self.check("shortcut: Option+Shift+V", 40, shortcut);
        self.check("paste last: nothing held", 30, |test| {
            test.stays("Seen for", |app| {
                paste_last::forget(app);
                paste_last::paste(app, false);
            })
        });
        self.check("paste last: while recording", 40, while_recording);
        self.check("shortcut: V let go after Shift and Option", 40, late_v);
        self.check(
            "menu on the floating microphone: the app stays in front",
            40,
            microphone_menu,
        );
        self.check("menu bar icon: the app stays in front", 40, menu_bar_icon);
        self.check(
            "a menu is open when the text is ready: closed first",
            40,
            menu_when_ready,
        );
        self.check(
            "own window in front: nothing typed into it",
            40,
            own_window_in_front,
        );
        self.check(
            "paste last, Direct: stops when another window comes to the front",
            40,
            direct_stops,
        );
        self.check("delete all: also one still being written", 20, |test| {
            let dictated = Instant::now();
            sleep(Duration::from_millis(20));
            paste_last::forget(&test.app);
            paste_last::hold(
                &test.app,
                CHEST_PAIN.into(),
                DictationMode::Medical,
                dictated,
            );
            ensure(paste_last::menu_entry().is_none(), "it was held again")?;
            Ok("not held".into())
        });
        self.lights();
        self.card_checks();
        self.real_model();
    }

    /// Everything that the app's own page starts after launch.
    fn starts(self: &Arc<Self>) {
        let (width, height) = os::screen_size();
        self.info(
            "machine",
            format!(
                "macOS {}, screen {width}x{height}, {} processors; in front at launch: {}",
                tauri_plugin_os::version(),
                std::thread::available_parallelism().map_or(0, |n| n.get()),
                os::describe(os::foreground())
            ),
        );
        let app = &self.app;
        let typing = || app.try_state::<crate::input::EnigoState>().is_some();
        let shortcuts = || {
            app.try_state::<crate::commands::ShortcutsInitialized>()
                .is_some()
        };
        let ready = wait(60_000, || (typing() && shortcuts()).then_some(()));
        self.report(
            "start: the page starts typing and shortcuts",
            ready
                .map(|(_, took)| format!("ready {} after setup", ms(took)))
                .ok_or_else(|| {
                    format!("after 60 s: typing {}, shortcuts {}", typing(), shortcuts())
                }),
        );
        // So that the rest can still be checked.
        let _ = crate::commands::initialize_enigo(app.clone());
        let _ = crate::commands::initialize_shortcuts(app.clone());
        let mic = wait(30_000, || os::visible_window(MIC_TITLE));
        self.report(
            "start: the floating microphone shows",
            mic.map(|(window, took)| format!("{} after that, {:?}", ms(took), os::rect(window)))
                .ok_or_else(|| "no visible microphone window after 30 s".into()),
        );
        // Its page needs a moment more to draw.
        sleep(Duration::from_secs(3));
        self.shot("01-started");
    }

    fn pasting(self: &Arc<Self>) {
        for (method, setting) in [
            ("Command-V, the first paste since launch", "ctrl_v"),
            ("Command-V", "ctrl_v"),
            ("Direct", "direct"),
        ] {
            self.check(
                &format!("paste last, {method}: mid-sentence"),
                40,
                move |test| {
                    test.paste_method(setting)?;
                    test.pastes("Seen for", CHEST_PAIN, "Seen for the chest pain. ", |app| {
                        paste_last::paste(app, false)
                    })
                },
            );
            self.check(
                &format!("paste last, {method}: lines and accents"),
                40,
                move |test| {
                    test.paste_method(setting)?;
                    test.pastes("", LINES, &format!("{LINES} "), |app| {
                        paste_last::paste(app, false)
                    })
                },
            );
        }
        self.shot("02-pasted-lines-direct");
        let _ = self.paste_method("ctrl_v");
        self.check(
            "paste last, Command-V: into an app that is busy",
            40,
            |test| {
                let busy = test.folder.join("busy");
                std::fs::write(&busy, "800").map_err(|e| e.to_string())?;
                let pasted =
                    test.pastes("Seen for", CHEST_PAIN, "Seen for the chest pain. ", |app| {
                        paste_last::paste(app, false)
                    });
                let _ = std::fs::remove_file(busy);
                pasted
            },
        );
        self.check(
            "paste last, Command-V: a clipboard program reads it first, and the app is slow",
            40,
            |test| {
                let busy = test.folder.join("busy");
                std::fs::write(&busy, "700").map_err(|e| e.to_string())?;
                let read = Arc::new(AtomicU64::new(0));
                let reads = Arc::clone(&read);
                let pasted =
                    test.pastes("Seen for", CHEST_PAIN, "Seen for the chest pain. ", |app| {
                        let (sequence, start) = (os::clipboard_sequence(), Instant::now());
                        std::thread::spawn(move || {
                            wait(5000, || {
                                (os::clipboard_sequence() != sequence).then_some(())
                            });
                            sleep(Duration::from_millis(20));
                            let _ = std::process::Command::new("pbpaste").output();
                            reads.store(start.elapsed().as_millis() as u64, Ordering::SeqCst);
                        });
                        paste_last::paste(app, false)
                    });
                let _ = std::fs::remove_file(busy);
                pasted.map(|pasted| {
                    format!("read by it by {} ms; {pasted}", read.load(Ordering::SeqCst))
                })
            },
        );
        for (name, busy_ms) in [
            ("an app that is busy for 10 s", 10_000),
            ("an app that is busy for 19 s", 19_000),
        ] {
            self.check(&format!("paste last, Command-V: {name}"), 60, move |test| {
                let busy = test.folder.join("busy");
                std::fs::write(&busy, busy_ms.to_string()).map_err(|e| e.to_string())?;
                let outcome = busy_for(test, &busy, busy_ms);
                let _ = std::fs::remove_file(busy);
                outcome
            });
        }
        self.info(
            "how the text before the cursor was read",
            format!("{:?}", self.log_lines("Text before the cursor gives")),
        );
    }

    /// The microphone, the dot and the "No sound" card through one dictation.
    fn lights(self: &Arc<Self>) {
        let finished = self.limited(90, |test| {
            test.reset()?;
            lights(test)?;
            Ok(())
        });
        if let Err(e) = finished {
            self.report("lights: the whole sequence", Err(e));
        }
        let _ = self.limited(20, |test| test.reset());
    }

    fn card_checks(self: &Arc<Self>) {
        self.check("recording pill: turned on and off", 30, pill);
        self.check(
            "record button: no mouse or keyboard is learned from",
            20,
            |_| button_devices(),
        );
        self.check("card: Paste Again from its command", 60, |test| {
            paste_again(test, |test, _| {
                card::press_card_button(test.app.clone(), CardButton::PasteAgain);
                Ok(())
            })
        });
        self.check("card: Paste Again with the mouse", 60, |test| {
            paste_again(test, |test, window| {
                let (x, y) = test.main_button(window)?;
                ensure(os::click(x, y), "the Mac refused the click")
            })
        });
    }

    /// Where the card's blue button is on the screen.
    fn main_button(&self, card: isize) -> Result<(i32, i32), String> {
        let answer = self.ask_card(
            "(() => { const r = document.querySelector('.fc-main').getBoundingClientRect(); \
             return [r.left + r.width / 2, r.top + r.height / 2]; })()",
        )?;
        let [x, y]: [f64; 2] =
            serde_json::from_str(&answer).map_err(|e| format!("{answer}: {e}"))?;
        let corner = os::rect(card);
        Ok((corner.left + x as i32, corner.top + y as i32))
    }

    /// Runs a line of JavaScript in the card's page.
    fn ask_card(&self, script: &str) -> Result<String, String> {
        let window = self
            .app
            .get_webview_window("floating_card")
            .ok_or("there is no card window")?;
        let (sender, answer) = mpsc::channel();
        window
            .eval_with_callback(script, move |answer| {
                let _ = sender.send(answer);
            })
            .map_err(|e| e.to_string())?;
        answer
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "the card's page didn't answer".into())
    }
}

fn words_moved(test: &Arc<Test>) -> Outcome {
    let settings = crate::settings::get_settings(&test.app);
    let judge = |words: &[String], pairs: &serde_json::Value| -> Result<(), String> {
        ensure(words.is_empty(), format!("Words still holds {words:?}"))?;
        for word in ["dapagliflozin", "hypertension"] {
            let moved =
                pairs.as_array().into_iter().flatten().any(|pair| {
                    pair["to"] == word && pair["from"] == "" && pair["enabled"] == false
                });
            ensure(moved, format!("{word} isn't waiting in Auto Text: {pairs}"))?;
        }
        Ok(())
    };
    let pairs = serde_json::to_value(&settings.replacements).map_err(|e| e.to_string())?;
    judge(&settings.custom_words, &pairs)?;
    ensure(
        !settings.bindings.contains_key("cancel"),
        "Esc is still the discard shortcut",
    )?;
    // And in the file, which is saved a moment after a change.
    let file = crate::portable::resolve_app_data(&test.app, crate::settings::SETTINGS_STORE_PATH)
        .map_err(|e| e.to_string())?;
    let mut last = String::new();
    wait(5000, || {
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
        let saved = &saved["settings"];
        let words: Vec<String> = serde_json::from_value(saved["custom_words"].clone()).ok()?;
        judge(&words, &saved["replacements"])
            .map_err(|e| last = e)
            .ok()
    })
    .map(|_| "both words wait in Auto Text, switched off, and Words is empty, also on disk".into())
    .ok_or(format!(
        "right in memory, but in {}: {last}",
        file.display()
    ))
}

fn old_log_deleted(test: &Arc<Test>) -> Outcome {
    let folder = crate::portable::app_log_dir(&test.app).map_err(|e| e.to_string())?;
    // Or the old logs were never where the app looks.
    let seeded = std::env::var("AESPLIN_SELFTEST_LOGS").unwrap_or_default();
    ensure(
        folder == PathBuf::from(&seeded),
        format!(
            "the old logs were put in {seeded}, but the app uses {}",
            folder.display()
        ),
    )?;
    let names: Vec<String> = std::fs::read_dir(&folder)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect();
    ensure(
        !names.iter().any(|name| name.starts_with("handy")),
        format!("still there: {names:?}"),
    )?;
    ensure(
        names.iter().any(|name| name == "aesplin.log"),
        format!("no new log either: {names:?}"),
    )?;
    Ok(format!("{} now holds {names:?}", folder.display()))
}

/// The keys as a doctor presses them, held for half a second.
fn shortcut(test: &Arc<Test>) -> Outcome {
    const HEARD: &str = "handy-keys event: binding=paste_last_dictation";
    let heard_before = test.log_lines(HEARD).len();
    test.paste_method("ctrl_v")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let state = test.fill_box("Seen for")?;
    paste_last::hold(
        &test.app,
        CHEST_PAIN.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    let _keys = Keys;
    for (key, down) in [
        (os::ALT, true),
        (os::SHIFT, true),
        (os::V, true),
        (os::V, false),
    ] {
        ensure(os::key(key, down), "the Mac refused the injected key")?;
        sleep(Duration::from_millis(30));
    }
    sleep(Duration::from_millis(500));
    let held = (os::is_down(os::ALT), os::is_down(os::SHIFT));
    let while_held = os::text(state.text_box).unwrap_or_default();
    ensure(
        while_held == "Seen for",
        format!("with the keys still down the box already holds {while_held:?}"),
    )?;
    ensure(
        held == (true, true),
        format!("Option and Shift didn't stay down: {held:?}"),
    )?;
    let heard = test.log_lines(HEARD).len().saturating_sub(heard_before);
    ensure(
        heard > 0,
        "the shortcut listener never saw the injected keys, so this check says nothing about \
         the shortcut itself",
    )?;
    let outcome = test.arrives(&state, "Seen for the chest pain. ", 5000, |_| {
        os::key(os::SHIFT, false);
        os::key(os::ALT, false);
    })?;
    sleep(Duration::from_millis(1500));
    test.box_holds("Seen for the chest pain. ")?;
    Ok(format!(
        "nothing while held; counted from letting go: {outcome}; \
         {heard} shortcut events in the log"
    ))
}

/// Real keyboards repeat a held key, which the injected ones don't, so this
/// presses V again as a repeat would.
fn late_v(test: &Arc<Test>) -> Outcome {
    os::write_clipboard(OLD_CLIPBOARD)?;
    let state = test.fill_box("Seen for")?;
    paste_last::hold(
        &test.app,
        CHEST_PAIN.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    let _keys = Keys;
    for (key, down) in [(os::ALT, true), (os::SHIFT, true), (os::V, true)] {
        os::key(key, down);
        sleep(Duration::from_millis(30));
    }
    os::key(os::SHIFT, false);
    os::key(os::ALT, false);
    for _ in 0..10 {
        os::key(os::V, true);
        sleep(Duration::from_millis(33));
    }
    os::key(os::V, false);
    sleep(Duration::from_millis(1500));
    let holds = os::text(state.text_box).unwrap_or_default();
    ensure(
        holds.to_lowercase().matches("chest pain").count() == 1,
        format!("pasted more or less than once: {holds:?}"),
    )?;
    Ok(format!("pasted once; the box holds {holds:?}"))
}

/// Right-click on the floating microphone, then Paste Last Dictation.
fn microphone_menu(test: &Arc<Test>) -> Outcome {
    let corner = os::rect(os::visible_window(MIC_TITLE).ok_or("no floating microphone")?);
    paste_from_menu(test, "02b-microphone-menu", || {
        os::right_click(corner.left + 30, corner.top + 26)
    })
}

/// A dictation ends while the microphone's menu is open, as in `actions`.
fn menu_when_ready(test: &Arc<Test>) -> Outcome {
    os::write_clipboard(OLD_CLIPBOARD)?;
    let _ = test.fill_box("Seen for")?;
    let corner = os::rect(os::visible_window(MIC_TITLE).ok_or("no floating microphone")?);
    os::right_click(corner.left + 30, corner.top + 26);
    wait(3000, os::open_menu).ok_or("no menu after 3 s")?;
    sleep(Duration::from_millis(400));
    let state = test.fresh_state()?;
    let watched = watch_menu(test);
    let left = Arc::new(Mutex::new(None));
    let told = left.clone();
    let pasted = test.arrives(&state, "Seen for the chest pain. ", 5000, |app| {
        let app = app.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            let closed = paste_last::leave_menu(&app);
            *told.lock().unwrap() = Some((closed, start.elapsed()));
            if closed {
                let text = crate::caret_context::fit_to_caret(CHEST_PAIN.into());
                let _ = crate::utils::paste(text, app);
            }
        });
    });
    test.info(
        "after the text was ready",
        watched.join().unwrap_or_default(),
    );
    let open = os::open_menu().is_some();
    if open {
        os::key(os::ESCAPE, true);
        os::key(os::ESCAPE, false);
        sleep(Duration::from_millis(500));
    }
    let left = left.lock().unwrap().take();
    let pasted = pasted.map_err(|e| format!("{e}; closing the menu: {left:?}"))?;
    ensure(!open, "the menu is still open")?;
    Ok(format!("closing the menu: {left:?}; {pasted}"))
}

/// The same from the icon in the menu bar, which has the same menu.
fn menu_bar_icon(test: &Arc<Test>) -> Outcome {
    let icon = test
        .app
        .state::<tauri::tray::TrayIcon>()
        .rect()
        .map_err(|e| e.to_string())?
        .ok_or("no icon in the menu bar")?;
    test.info(
        "menu bar icon",
        format!("{icon:?}; {:?}", os::menu_bar_icons()),
    );
    let scale = test
        .app
        .primary_monitor()
        .ok()
        .flatten()
        .map_or(1.0, |monitor| monitor.scale_factor());
    let at = icon.position.to_logical::<f64>(scale);
    let size = icon.size.to_logical::<f64>(scale);
    let (x, y) = (
        (at.x + size.width / 2.0) as i32,
        (at.y + size.height / 2.0) as i32,
    );
    paste_from_menu(test, "02c-menu-bar-menu", || {
        os::click(x, y);
    })
}

fn paste_from_menu(test: &Arc<Test>, name: &'static str, open: impl FnOnce()) -> Outcome {
    let outcome = choose_paste(test, name, open);
    // A menu left open would hold up the whole app, and every later check.
    for _ in 0..3 {
        if os::open_menu().is_none() {
            break;
        }
        os::key(os::ESCAPE, true);
        os::key(os::ESCAPE, false);
        sleep(Duration::from_millis(300));
    }
    outcome
}

/// What changes in the 1.5 s after an item is chosen: the menu's window, the
/// main thread, the box's window and text, and the clipboard.
fn watch_menu(test: &Arc<Test>) -> std::thread::JoinHandle<String> {
    let test = test.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        let (mut before, mut seen) = (Vec::new(), Vec::new());
        while start.elapsed() < Duration::from_millis(1500) {
            let state = test.state().ok();
            let now = vec![
                format!("menu {}", os::open_menu().is_some()),
                format!("main thread {}", os::main_thread_mode()),
                format!("keyboard {:?}", os::keyboard_process()),
                format!("box key {:?}", state.as_ref().map(|s| s.foreground)),
                format!("clipboard {}", os::clipboard_sequence()),
                format!("text {:?}", state.map(|s| s.text)),
            ];
            for (at, what) in now.iter().enumerate() {
                if before.get(at) != Some(what) {
                    seen.push(format!("{} {what}", ms(start.elapsed())));
                }
            }
            before = now;
            sleep(Duration::from_millis(3));
        }
        seen.join("; ")
    })
}

fn choose_paste(test: &Arc<Test>, name: &'static str, open: impl FnOnce()) -> Outcome {
    os::write_clipboard(OLD_CLIPBOARD)?;
    let _ = test.fill_box("Seen for")?;
    paste_last::hold(
        &test.app,
        CHEST_PAIN.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    // As when a dictation ends.
    tray::update_tray_menu(&test.app);
    sleep(Duration::from_millis(300));
    open();
    let (menu, took) = wait(3000, os::open_menu).ok_or_else(|| {
        test.shot(&format!("{name}-missing"));
        format!(
            "no menu after 3 s; the app's windows: {}",
            os::own_windows()
        )
    })?;
    sleep(Duration::from_millis(400));
    test.shot(name);
    // Any open menu has the keyboard on a Mac, so the app stays in front but its
    // window isn't the key one until the menu closes.
    let state = test.fresh_state()?;
    let front = os::foreground();
    ensure(
        front == state.form,
        format!("another app is in front: {}", os::describe(front)),
    )?;
    // The first item that can be chosen, below the version and a line.
    let watched = watch_menu(test);
    let pasted = test.arrives(&state, "Seen for the chest pain. ", 5000, |_| {
        os::click(menu.left + 60, menu.top + 50);
    });
    test.info(
        "after the click in the menu",
        watched.join().unwrap_or_default(),
    );
    let pasted = pasted?;
    ensure(os::open_menu().is_none(), "the menu is still open")?;
    Ok(format!(
        "menu after {}; counted from the click: {pasted}",
        ms(took)
    ))
}

/// With Aesplin's own window in front there is nothing to paste into.
fn own_window_in_front(test: &Arc<Test>) -> Outcome {
    let _ = test.fill_box("Seen for")?;
    paste_last::hold(
        &test.app,
        CHEST_PAIN.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    crate::show_main_window(&test.app);
    let me = std::process::id() as isize;
    wait(5000, || (os::foreground() == me).then_some(()))
        .ok_or_else(|| format!("in front instead: {}", os::describe(os::foreground())))?;
    sleep(Duration::from_millis(500));
    test.shot("02d-own-window");
    paste_last::paste(&test.app, true);
    sleep(Duration::from_millis(2500));
    let notice = notices::tray_headline(&test.app).map(|notice| notice.code);
    if let Some(window) = test.app.get_webview_window("main") {
        let _ = window.hide();
    }
    test.box_holds("Seen for")?;
    test.reset()?;
    Ok(format!("nothing was typed; it says {notice:?}"))
}

/// The window that comes to the front here is Aesplin's own.
fn direct_stops(test: &Arc<Test>) -> Outcome {
    let long = "One two three four five. ".repeat(40);
    test.paste_method("direct")?;
    let _ = test.fill_box("")?;
    paste_last::hold(
        &test.app,
        long.clone(),
        DictationMode::Medical,
        Instant::now(),
    );
    paste_last::paste(&test.app, false);
    let typing = wait(5000, || {
        test.state().ok().filter(|state| !state.text.is_empty())
    });
    crate::show_main_window(&test.app);
    sleep(Duration::from_millis(1500));
    let typed = test.fresh_state()?.text;
    sleep(Duration::from_millis(700));
    let later = test.fresh_state()?.text;
    let notice = notices::tray_headline(&test.app).map(|notice| notice.code);
    if let Some(window) = test.app.get_webview_window("main") {
        let _ = window.hide();
    }
    test.paste_method("ctrl_v")?;
    test.reset()?;
    ensure(typing.is_some(), "nothing was typed")?;
    ensure(
        typed == later && typed.len() < long.len() && long.starts_with(&typed),
        format!(
            "{} then {} of {} characters",
            typed.len(),
            later.len(),
            long.len()
        ),
    )?;
    Ok(format!(
        "{} of {} characters were typed; it says {notice:?}",
        typed.len(),
        long.len()
    ))
}

fn while_recording(test: &Arc<Test>) -> Outcome {
    os::write_clipboard(OLD_CLIPBOARD)?;
    let nothing = test.stays("Seen for", |app| {
        paste_last::hold(
            app,
            CHEST_PAIN.into(),
            DictationMode::Medical,
            Instant::now(),
        );
        tray::set_tray_state(app, TrayIconState::Recording);
        paste_last::paste(app, false);
    });
    tray::set_tray_state(&test.app, TrayIconState::Idle);
    nothing?;
    // Nor late, and it was there to paste.
    sleep(Duration::from_millis(500));
    test.box_holds("Seen for")?;
    let state = test.state()?;
    let after = test.arrives(&state, "Seen for the chest pain. ", 5000, |app| {
        paste_last::paste(app, false)
    })?;
    Ok(format!("nothing went in; once idle: {after}"))
}

fn lights(test: &Arc<Test>) -> Result<(), String> {
    let app = &test.app;
    let mic = os::visible_window(MIC_TITLE).ok_or("no floating microphone")?;
    let corner = os::rect(mic);
    // On the round button, left of its picture.
    let button = (corner.left + 30, corner.top + 26);
    let colour = |name: &str, at: (i32, i32), colour: [u8; 3], limit: u64| {
        test.report(name, becomes(at, colour, limit).map(ms));
    };
    let front = |name: &str, before: &BoxState| {
        test.report(
            name,
            test.front_kept(before)
                .map(|()| "the text box kept it".into()),
        );
    };
    let shown = |code: CardText| {
        os::visible_window(CARD_TITLE)
            .filter(|_| card::current_card().is_some_and(|card| card.text == code))
    };

    let before = test.fill_box("one\ntwo\nSeen for ")?;
    // Its colour under the mouse stays after the menu, until the mouse passes.
    os::move_pointer(corner.left + 30, corner.top + 26);
    os::move_pointer(3, 3);
    colour("lights, idle: microphone blue", button, BLUE, 5000);
    test.report(
        "lights, idle: no dot",
        os::visible_window(DOT_TITLE)
            .is_none()
            .then(|| "none".into())
            .ok_or_else(|| "there is a dot".into()),
    );
    test.shot("03-idle");

    let caret = test.state().ok().map(|state| {
        let [left, top, right, bottom] = state.caret;
        Rect {
            left,
            top,
            right,
            bottom,
        }
    });
    let recording = Instant::now();
    tray::set_tray_state(app, TrayIconState::Recording);
    let nobody: crate::audio_toolkit::audio::LevelCallback = Arc::new(|_| {});
    let hear = crate::mic_light::watch(app, &nobody);
    let dot = wait(3000, || os::visible_window(DOT_TITLE));
    let place = dot.map(|(window, _)| os::rect(window));
    test.report(
        "lights, recording: dot beside the cursor",
        match (dot, place, caret) {
            (Some((_, took)), Some(dot), Some(caret)) => {
                // Up and right of the cursor, by its own rules at most this far.
                let reach = 12;
                let beside = (0..=reach).contains(&(dot.left - caret.right))
                    && (dot.bottom - caret.top).abs() <= reach;
                ensure(beside, format!("cursor {caret:?}, dot {dot:?}"))
                    .map(|()| format!("after {}; cursor {caret:?}, dot {dot:?}", ms(took)))
            }
            (None, ..) => Err(format!("no dot after 3 s; cursor {caret:?}")),
            _ => Err("the box says nothing of its cursor".into()),
        },
    );
    let dot_middle = place.map(Rect::middle);
    let dot_colour = |name: &str, wanted: [u8; 3]| match dot_middle {
        Some(at) => colour(name, at, wanted, 3000),
        None => {
            test.report(name, Err("there was no dot".into()));
        }
    };
    colour("lights, recording: microphone grey", button, GREY, 3000);
    dot_colour("lights, recording: dot grey", GREY);
    front("lights, recording: the app in front", &before);
    test.shot("04-recording-no-sound-yet");

    let no_sound = CardText::Message(Message::NoSound);
    let seen = wait(9000, || shown(no_sound)).map(|_| recording.elapsed());
    test.report(
        "lights, no sound: the card shows after 4 s",
        match seen {
            Some(at) if at >= Duration::from_millis(3900) => Ok(format!(
                "{} after the start; it says {}",
                ms(at),
                test.ask_card("document.body.innerText")
                    .unwrap_or_else(|e| e)
            )),
            Some(at) => Err(format!("too soon, after {}", ms(at))),
            None => Err(format!(
                "no visible card after 13 s; the app thinks {:?}",
                card::current_card()
            )),
        },
    );
    colour("lights, no sound: microphone grey", button, GREY, 2000);
    front("lights, no sound: the app in front", &before);
    sleep(Duration::from_millis(300));
    test.shot("05-no-sound-card");

    hear(vec![0.5; 16]);
    colour("lights, sound: microphone red", button, RED, 3000);
    dot_colour("lights, sound: dot red", RED);
    test.report(
        "lights, sound: the card closes",
        wait(3000, || {
            os::visible_window(CARD_TITLE).is_none().then_some(())
        })
        .map(|(_, took)| format!("within {} of looking", ms(took)))
        .ok_or_else(|| "it is still there after 3 s".into()),
    );
    test.shot("06-listening");

    crate::mic_light::microphone_failed(app);
    colour("lights, unplugged: microphone grey", button, GREY, 3000);
    test.report(
        "lights, unplugged: the card says so",
        wait(5000, || {
            shown(CardText::Notice(NoticeCode::MicrophoneStopped))
        })
        .map(|(_, took)| format!("after {}", ms(took)))
        .ok_or_else(|| format!("the app thinks {:?}", card::current_card())),
    );
    front("lights, unplugged: the app in front", &before);
    sleep(Duration::from_millis(300));
    test.shot("06b-microphone-stopped");
    notices::clear(app, NoticeSource::Dictation);

    tray::set_tray_state(app, TrayIconState::Transcribing);
    colour("lights, writing: microphone amber", button, AMBER, 3000);
    dot_colour("lights, writing: dot amber", AMBER);
    test.shot("07-writing");

    tray::set_tray_state(app, TrayIconState::Idle);
    test.report(
        "lights, done: the dot goes",
        wait(3000, || {
            os::visible_window(DOT_TITLE).is_none().then_some(())
        })
        .map(|(_, took)| format!("after {}", ms(took)))
        .ok_or_else(|| "it is still there after 3 s".into()),
    );
    colour("lights, done: microphone blue", button, BLUE, 3000);
    test.report(
        "lights, done: no card",
        ensure(os::visible_window(CARD_TITLE).is_none(), "there is a card").map(|()| "none".into()),
    );
    front("lights: the app in front all along", &before);
    test.report(
        "lights: nothing typed",
        test.box_holds("one\ntwo\nSeen for ")
            .map(|()| "the box is unchanged".into()),
    );
    test.shot("08-done");
    Ok(())
}

/// The card says so after 8 seconds. The next text waits for the app to be free,
/// for 8 seconds more, and never goes in twice. Paste Again then works.
fn busy_for(test: &Arc<Test>, busy: &std::path::Path, busy_ms: u64) -> Outcome {
    os::write_clipboard(OLD_CLIPBOARD)?;
    let state = test.fill_box("Seen for")?;
    let hold = || {
        paste_last::hold(
            &test.app,
            CHEST_PAIN.into(),
            DictationMode::Medical,
            Instant::now(),
        )
    };
    hold();
    let start = Instant::now();
    paste_last::paste(&test.app, false);
    sleep(Duration::from_secs(1));
    let (app, (sender, next)) = (test.app.clone(), mpsc::channel());
    std::thread::spawn(move || {
        let went = crate::utils::paste("The next text.".into(), app);
        let _ = sender.send((went.is_ok(), start.elapsed()));
    });
    wait(10_000, || os::visible_window(CARD_TITLE))
        .ok_or_else(|| format!("no visible card; the app thinks {:?}", card::current_card()))?;
    let card_after = start.elapsed();
    let current = card::current_card();
    ensure(
        current.is_some_and(|card| card.text == CardText::Notice(NoticeCode::PasteFailed)),
        format!("the wrong card: {current:?}"),
    )?;
    let clipboard = os::read_clipboard().unwrap_or_default();
    ensure(
        clipboard.is_empty(),
        format!("the clipboard holds {clipboard:?}"),
    )?;
    std::fs::remove_file(busy).map_err(|e| e.to_string())?;
    let (next_went, next_after) = next
        .recv_timeout(Duration::from_secs(20))
        .map_err(|_| "the next text is still waiting")?;
    ensure(
        next_went == (busy_ms < 16_000),
        format!("next text sent: {next_went}, after {}", ms(next_after)),
    )?;
    let paste_again =
        |app: &AppHandle| card::press_card_button(app.clone(), CardButton::PasteAgain);
    let again = if next_went {
        let free = Duration::from_millis(busy_ms + 1500);
        sleep(free.saturating_sub(start.elapsed()) + Duration::from_millis(1500));
        test.box_holds("Seen forThe next text. ")?;
        os::write_clipboard(OLD_CLIPBOARD)?;
        let then = "Seen forThe next text. The chest pain. ";
        test.arrives(&state, then, 6000, paste_again)?
    } else {
        // Asked for while the app is still busy, so its text can't be read. It gets
        // to the first keys for it when it is free, and the clipboard is empty.
        let then = "Seen forThe chest pain. ";
        paste_again(&test.app);
        let (_, after) = wait(10_000, || {
            (os::text(state.text_box).as_deref() == Some(then)).then_some(())
        })
        .ok_or_else(|| format!("the box holds {:?}", os::text(state.text_box)))?;
        sleep(Duration::from_millis(1700));
        test.box_holds(then)?;
        test.front_kept(&state)?;
        format!("text in once, after {}", ms(after))
    };
    Ok(format!(
        "card after {}; next text {} after {}; then Paste Again: {again}",
        ms(card_after),
        if next_went { "in once," } else { "refused" },
        ms(next_after)
    ))
}

/// Handy's recording pill, off by default, turned on and off in Settings.
fn pill(test: &Arc<Test>) -> Outcome {
    const TITLE: &str = "Recording";
    let style =
        |style: &str| crate::shortcut::change_overlay_style_setting(test.app.clone(), style.into());
    let state = test.fill_box("Seen for")?;
    crate::utils::show_recording_overlay(&test.app);
    sleep(Duration::from_millis(500));
    ensure(os::visible_window(TITLE).is_none(), "it shows while off")?;
    style("minimal")?;
    crate::utils::show_recording_overlay(&test.app);
    let shown = wait(3000, || os::visible_window(TITLE));
    sleep(Duration::from_millis(700));
    test.shot("03-pill");
    crate::utils::hide_recording_overlay(&test.app);
    let hidden = wait(3000, || os::visible_window(TITLE).is_none().then_some(()));
    style("none")?;
    let (window, took) = shown.ok_or("turned on, it doesn't show")?;
    let (_, gone) = hidden.ok_or("it doesn't go away")?;
    test.front_kept(&state)?;
    Ok(format!(
        "shown after {}, {:?}; gone after {}",
        ms(took),
        os::rect(window),
        ms(gone)
    ))
}

/// The USB devices here, and which of them would be listened to for a record button.
fn button_devices() -> Outcome {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let mut said = Vec::new();
    let mut ordinary = 0;
    for info in api.device_list() {
        let uses: Vec<_> = api
            .device_list()
            .filter(|other| other.path() == info.path())
            .map(|other| (other.usage_page(), other.usage()))
            .collect();
        let this = (info.usage_page(), info.usage());
        let opened = crate::mic_button::use_to_open(info.vendor_id(), &uses) == Some(this);
        let mouse_or_keyboard = uses
            .iter()
            .any(|&(page, usage)| page == 1 && matches!(usage, 2 | 6));
        ordinary += u32::from(opened && mouse_or_keyboard);
        said.push(format!(
            "{:?} {:04x}:{:04x} {this:?}{}",
            info.product_string().unwrap_or("?"),
            info.vendor_id(),
            info.product_id(),
            if opened { " LISTENED TO" } else { "" }
        ));
    }
    let said = said.join("; ");
    ensure(
        ordinary == 0,
        format!("a mouse or keyboard is listened to: {said}"),
    )?;
    Ok(said)
}

/// A paste that failed: its card, and `press` on its Paste Again.
fn paste_again(
    test: &Arc<Test>,
    press: impl FnOnce(&Arc<Test>, isize) -> Result<(), String>,
) -> Outcome {
    test.paste_method("ctrl_v")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let state = test.fill_box("Seen for")?;
    paste_last::hold(
        &test.app,
        CHEST_PAIN.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    notices::raise(
        &test.app,
        Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
    );
    let (window, took) = wait(8000, || os::visible_window(CARD_TITLE))
        .ok_or_else(|| format!("no visible card; the app thinks {:?}", card::current_card()))?;
    let current = card::current_card();
    ensure(
        current.is_some_and(|card| {
            card.text == CardText::Notice(NoticeCode::PasteFailed)
                && card.button == Some(CardButton::PasteAgain)
        }),
        format!("the wrong card: {current:?}"),
    )?;
    test.front_kept(&state)?;
    // Drawn, and still: a click must not land on a card that is moving.
    sleep(Duration::from_millis(500));
    let says = test.ask_card("document.body.innerText")?;
    test.shot("09-paste-failed-card");
    let mut pressed = Ok(());
    let after = test.arrives(&state, "Seen for the chest pain. ", 6000, |_| {
        pressed = press(test, window)
    });
    pressed?;
    let after = after?;
    wait(3000, || {
        os::visible_window(CARD_TITLE).is_none().then_some(())
    })
    .ok_or("the text went in, but the card is still there")?;
    Ok(format!(
        "card after {}, saying {says}; counted from the press: {after}; card closed",
        ms(took)
    ))
}

// --- The real model ---------------------------------------------------------

/// What one dictation gave.
struct Written {
    text: String,
    total: Duration,
    /// From the app's log.
    transcribing: String,
}

impl Test {
    fn real_model(self: &Arc<Self>) {
        let downloaded = self.limited(8 * 60, |test| {
            let start = Instant::now();
            let app = &test.app;
            let models = app.state::<Arc<crate::managers::model::ModelManager>>();
            let model = models
                .get_model_info(MEDICAL_MODEL)
                .ok_or("the app doesn't know its medical model")?;
            if model.is_downloaded {
                return Ok("it was already there".into());
            }
            tauri::async_runtime::block_on(crate::commands::models::download_model(
                app.clone(),
                app.state(),
                MEDICAL_MODEL.into(),
            ))?;
            let bytes = models
                .get_model_path(MEDICAL_MODEL)
                .and_then(|path| Ok(std::fs::metadata(path)?.len()))
                .map_err(|e| e.to_string())?;
            Ok(format!("{bytes} bytes in {}", ms(start.elapsed())))
        });
        if !self.report("model: downloads", downloaded) {
            self.info(
                "model: downloads, from the log",
                format!("{:?}", self.log_lines("ownload")),
            );
        }
        let loaded = self.limited(180, |test| {
            let start = Instant::now();
            crate::commands::models::switch_active_model(&test.app, MEDICAL_MODEL)?;
            let backend = test
                .app
                .state::<Arc<TranscriptionManager>>()
                .current_backend();
            Ok(format!("{} on {backend:?}", ms(start.elapsed())))
        });
        if !self.report("model: loads", loaded) {
            for name in ["real dictation", "discard while writing"] {
                self.report(name, Err("not tried: there is no model".into()));
            }
            return;
        }
        let _ = self.paste_method("ctrl_v");
        let Some(samples) = self.dictations() else {
            self.report(
                "discard while writing",
                Err("not tried: there is no speech".into()),
            );
            return;
        };
        self.discarding(&samples);
    }

    /// The spoken note in each voice and speed until one is understood, then
    /// that one twice more. Returns its sound, or the last one's if none was.
    fn dictations(self: &Arc<Self>) -> Option<Vec<f32>> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.folder.join("speech"))
            .map(|files| files.flatten().map(|file| file.path()).collect())
            .unwrap_or_default();
        files.retain(|file| file.extension().is_some_and(|e| e == "wav"));
        files.sort();
        let mut heard = Vec::new();
        let mut last = None;
        for file in &files {
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            let samples = match crate::audio_toolkit::read_wav_samples(file) {
                Ok(samples) => samples,
                Err(e) => {
                    self.info("speech file", format!("{name} can't be read: {e}"));
                    continue;
                }
            };
            // Half a second of quiet around it, as in a real recording.
            let quiet = vec![0.0; 8000];
            let samples = [&quiet[..], &samples, &quiet].concat();
            let seconds = samples.len() as f32 / 16_000.0;
            self.info("speech file", format!("{name}: {seconds:.1} s"));

            let attempt = |via_card| {
                let samples = samples.clone();
                self.limited(150, move |test| {
                    test.reset()?;
                    let written = dictate(test, &samples, via_card)?;
                    Ok((understood(&written.text), written))
                })
                .and_then(|(judged, w)| {
                    let detail = format!(
                        "{name}, {seconds:.1} s of speech: text in {} after asking, of which \
                         transcribing {}; text: {:?}",
                        ms(w.total),
                        w.transcribing,
                        w.text
                    );
                    judged.map(|()| detail.clone()).map_err(|e| {
                        if e.contains(&format!("{:?}", w.text)) {
                            format!("{e} ({detail})")
                        } else {
                            format!("{e}: {detail}")
                        }
                    })
                })
            };
            match attempt(true) {
                Ok(detail) => {
                    self.report("real dictation, run 1 (Bring Back on the card)", Ok(detail));
                    self.shot("10-real-dictation");
                    self.report("real dictation, run 2", attempt(false));
                    self.report("real dictation, run 3", attempt(false));
                    return Some(samples);
                }
                Err(e) => {
                    self.info("real dictation, not understood", &e);
                    heard.push(e);
                }
            }
            last = Some(samples);
        }
        self.report(
            "real dictation",
            Err(format!(
                "none of {} speech files worked: {heard:?}",
                files.len()
            )),
        );
        last
    }

    /// Discarded while it is being written: never lost, never half pasted.
    fn discarding(self: &Arc<Self>, samples: &[f32]) {
        // Four times over, so that it is still being written when discarded.
        let long = samples.repeat(4);
        for (delay, name) in [
            (100, "discard while writing, after 100 ms"),
            (400, "discard while writing, after 400 ms"),
            (1000, "discard while writing, after 1000 ms"),
        ] {
            let long = long.clone();
            self.check(name, 240, move |test| discard_after(test, &long, delay));
        }
    }
}

/// Discards `samples` and brings them back, as after a dictation discarded by
/// mistake.
fn dictate(test: &Arc<Test>, samples: &[f32], via_card: bool) -> Result<Written, String> {
    const TRANSCRIBED: &str = "Transcription completed in";
    let app = &test.app;
    let state = test.fill_box("")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let transcribed_before = test.log_lines(TRANSCRIBED).len();
    bring_back::discard(app, recording(samples));
    if via_card {
        wait(8000, || os::visible_window(CARD_TITLE)).ok_or("no Discarded card")?;
        sleep(Duration::from_millis(300));
        test.info(
            "the Discarded card",
            test.ask_card("document.body.innerText")
                .unwrap_or_else(|e| e),
        );
        test.shot("10-discarded-card");
    }
    let start = Instant::now();
    if via_card {
        card::press_card_button(app.clone(), CardButton::BringBack);
    } else {
        bring_back::request(app);
    }
    let text = wait(120_000, || {
        os::text(state.text_box).filter(|text| !text.is_empty())
    });
    let Some((text, _)) = text else {
        return Err(format!(
            "no text after 2 minutes; notice {:?}, card {:?}, still held {}",
            notices::tray_headline(app),
            card::current_card(),
            bring_back::menu_entry().is_some()
        ));
    };
    let total = start.elapsed();
    settled(test, Duration::from_millis(1700))?;
    test.box_holds(&text)?;
    test.front_kept(&state)?;
    let clipboard = os::read_clipboard()?;
    ensure(
        clipboard == OLD_CLIPBOARD,
        format!("the clipboard now holds {clipboard:?}"),
    )?;
    ensure(
        bring_back::menu_entry().is_none(),
        "it was written, but is still held",
    )?;
    let lines = test.log_lines(TRANSCRIBED);
    let transcribing = lines
        .get(transcribed_before..)
        .and_then(|new| new.last())
        .and_then(|line| line.split(TRANSCRIBED).nth(1))
        .and_then(|rest| rest.split(':').next())
        .map_or("not in the log".into(), |time| time.trim().to_string());
    Ok(Written {
        text,
        total,
        transcribing,
    })
}

/// Waits until no dictation has been in progress for `quiet`.
fn settled(test: &Arc<Test>, quiet: Duration) -> Result<(), String> {
    let mut idle_since = Instant::now();
    wait(120_000, || {
        if tray::dictation_in_progress(&test.app) {
            idle_since = Instant::now();
        }
        (idle_since.elapsed() >= quiet).then_some(())
    })
    .map(|_| ())
    .ok_or_else(|| "a dictation was still in progress after 2 minutes".into())
}

fn discard_after(test: &Arc<Test>, samples: &[f32], delay: u64) -> Outcome {
    let app = &test.app;
    let state = test.fill_box("")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    bring_back::discard(app, recording(samples));
    sleep(Duration::from_millis(300));
    let start = Instant::now();
    bring_back::request(app);
    wait(5000, || tray::dictation_in_progress(app).then_some(()));
    sleep(Duration::from_millis(delay));
    let taken = bring_back::menu_entry().is_none();
    let writing = tray::dictation_in_progress(app);
    crate::utils::cancel_current_operation(app);
    let cancelling = Instant::now();

    let box_text = || os::text(state.text_box).unwrap_or_default();
    let ended = wait(60_000, || {
        (bring_back::menu_entry().is_some() || !box_text().is_empty()).then_some(())
    })
    .map(|_| cancelling.elapsed());
    settled(test, Duration::from_millis(3000))?;
    let (held, text) = (bring_back::menu_entry().is_some(), box_text());
    if !held && !text.is_empty() && !(taken && writing) {
        return Err(format!(
            "it wasn't being written yet, and went in: {text:?}"
        ));
    }
    ensure(
        held || !text.is_empty(),
        "LOST: neither held nor pasted a minute after the discard",
    )?;
    if !text.is_empty() {
        let both = if held {
            " and it is ALSO still held"
        } else {
            ""
        };
        let told = format!("it had already gone in when discarded{both}: {text:?}");
        // After 100 ms it can't have been; later that is a fair ending.
        return if held || delay == 100 {
            Err(told)
        } else {
            Ok(told)
        };
    }
    ensure(
        taken && writing,
        "it was held and nothing went in, but it wasn't being written yet when discarded",
    )?;
    let clipboard = os::read_clipboard()?;
    ensure(
        clipboard == OLD_CLIPBOARD,
        format!("nothing went in, but the clipboard holds {clipboard:?}"),
    )?;
    let start_again = Instant::now();
    bring_back::request(app);
    let (text, _) = wait(120_000, || {
        os::text(state.text_box).filter(|text| !text.is_empty())
    })
    .ok_or("held again and nothing went in, but bringing it back gave no text")?;
    let again = start_again.elapsed();
    settled(test, Duration::from_millis(1700))?;
    test.box_holds(&text)?;
    Ok(format!(
        "discarded {} after asking, held again {} later, nothing went in; then brought back in {} \
         ({:.0} s of speech)",
        ms(cancelling - start),
        ended.map_or("?".into(), ms),
        ms(again),
        samples.len() as f32 / 16_000.0
    ))
}

#[cfg(test)]
mod tests {
    /// The settings `run.sh` puts in place are ones the app reads whole, and
    /// still need their Words moved.
    #[test]
    fn the_seeded_settings_are_read_as_meant() {
        let seed = include_str!("../../scripts/ci/selftest/settings_store.json");
        let store: serde_json::Value = serde_json::from_str(seed).unwrap();
        let stored = store["settings"].clone();
        assert_eq!(stored["custom_words"].as_array().unwrap().len(), 2);
        let settings = crate::settings::settings_from_stored(stored);
        assert!(settings.onboarding_completed && settings.floating_mic && settings.cursor_dot);
        assert!(settings.append_trailing_space);
        assert!(settings.custom_words.is_empty());
        assert_eq!(settings.replacements.len(), 2);
        assert_eq!(settings.overlay_style, crate::settings::OverlayStyle::None);
        assert_eq!(settings.log_level, crate::settings::LogLevel::Debug);
        assert!(!settings.bindings.contains_key("cancel"));
    }
}
