//! TEMPORARY, never merged: teaches words on a real Windows desktop, through the
//! app's own page, and dictates them. Writes what happened, with times, to a
//! results file. Made from the self-test of the second typist. Only made-up
//! notes, spoken by Windows' own voices. A PC in the cloud has no microphone, so
//! the lesson gets its recordings from `said` below, and a dictation is brought
//! back as one that was discarded.

use std::collections::VecDeque;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::bring_back::{self, Recording};
use crate::card;
use crate::dictation_modes::{self, DictationMode, EVERYDAY_MODELS};
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, NoticeSource};
use crate::paste_last;
use crate::second_typist;
use crate::taught_words;
use crate::tray::{self, TrayIconState};

#[cfg(windows)]
mod os;
#[cfg(not(windows))]
#[path = "selftest/os_stub.rs"]
mod os;

const FOLDER: &str = "AESPLIN_SELFTEST";
/// The app always exits by then, whatever hangs.
const OVERALL_LIMIT: Duration = Duration::from_secs(28 * 60);

const MIC_TITLE: &str = "Aesplin Dictation microphone";
const CARD_TITLE: &str = "Aesplin Dictation message";

/// `MODEL_ID` in `src/aesplin/strings.ts`.
const MEDICAL_MODEL: &str = "handy-computer/medasr-gguf/medasr-Q8_0.gguf";

const OLD_CLIPBOARD: &str = "what the doctor had copied before \u{e9}\u{b5}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// What `box.ps1` writes, 25 times a second.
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

fn ensure(ok: bool, otherwise: impl Into<String>) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| otherwise.into())
}

/// Text as a Windows text box holds it.
fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

// --- What is said in a lesson ------------------------------------------------

/// The next recordings of a lesson, instead of the microphone's.
static SAID: Mutex<VecDeque<Vec<f32>>> = Mutex::new(VecDeque::new());
/// When the last was handed over, and how long each took until the page asked
/// for the next.
static HANDED: Mutex<Option<Instant>> = Mutex::new(None);
static TOOK: Mutex<Vec<Duration>> = Mutex::new(Vec::new());

/// Called where a lesson opens the microphone. `None`: open it.
pub fn said(hears: &Channel<()>) -> Option<Vec<f32>> {
    let samples = SAID.lock().unwrap().pop_front()?;
    if let Some(handed) = HANDED.lock().unwrap().take() {
        TOOK.lock().unwrap().push(handed.elapsed());
    }
    let _ = hears.send(());
    // So that the page can be seen while it listens.
    sleep(Duration::from_millis(1500));
    *HANDED.lock().unwrap() = Some(Instant::now());
    Some(samples)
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

    /// Asks `box.ps1` for a picture of the whole screen.
    fn shot(&self, name: &str) {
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
        .ok_or_else(|| "box.json can't be read: is box.ps1 running?".into())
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
        ensure(
            os::set_text(state.text_box, &crlf(text)),
            "the text box didn't take its starting text",
        )?;
        wait(3000, || {
            self.state().ok().filter(|state| state.text == crlf(text))
        })
        .map(|(state, _)| state)
        .ok_or_else(|| "the text box didn't show its starting text".into())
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
        let app = &self.app;
        if tray::dictation_in_progress(app) {
            tray::set_tray_state(app, TrayIconState::Idle);
        }
        paste_last::forget(app);
        bring_back::forget(app);
        notices::clear(app, NoticeSource::Dictation);
        second_typist::forget(app);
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

    // --- Taught words --------------------------------------------------------

    fn run_all(self: &Arc<Self>) {
        self.limited(120, |test| {
            test.starts();
            Ok(())
        })
        .unwrap_or_else(|e| {
            self.report("the app starts", Err(e));
        });
        for (name, model) in [
            ("MedASR", MEDICAL_MODEL),
            ("Cohere Transcribe 2 Light", EVERYDAY_MODELS[0]),
        ] {
            let done = self.limited(5 * 60, move |test| download(test, model));
            if !self.report(&format!("{name} downloads"), done) {
                return;
            }
        }
        let loaded = self.limited(180, |test| {
            let start = Instant::now();
            // The app may be loading it by itself already.
            let load = || crate::commands::models::switch_active_model(&test.app, MEDICAL_MODEL);
            wait(60_000, || load().ok()).map_or_else(load, |_| Ok(()))?;
            wait(120_000, || second_typist::is_loaded().then_some(()))
                .ok_or("the second typist wasn't loaded after 2 minutes")?;
            Ok(format!("after {}", ms(start.elapsed())))
        });
        if !self.report("both models load", loaded) {
            return;
        }
        // As in Settings, where Everyday Dictation is turned on.
        let on = dictation_modes::change_everyday_model_setting(
            self.app.clone(),
            EVERYDAY_MODELS[0].to_string(),
        );
        let on = on.map(|()| EVERYDAY_MODELS[0].to_string());
        if !self.report("Everyday Dictation is turned on", on) {
            return;
        }
        let list = std::fs::read_to_string(self.folder.join("speech/list.txt"));
        let list: Vec<Vec<String>> = list
            .unwrap_or_default()
            .lines()
            .map(|line| line.split('|').map(str::to_string).collect())
            .collect();
        for note in &list {
            let [voice, mode, file, before, want] = &note[..] else {
                continue;
            };
            let dictation = match mode.as_str() {
                "medical" | "date" => DictationMode::Medical,
                _ => DictationMode::Everyday,
            };
            let file = self.folder.join("speech").join(file);
            let (before, wanted) = (
                before.clone(),
                format!("{before} {want}").trim_start().to_string(),
            );
            let date = mode == "date";
            let name = format!("{mode}, {voice}: {wanted:?}");
            self.check(&name, 60, move |test| {
                let samples = crate::audio_toolkit::read_wav_samples(&file)
                    .map_err(|e| format!("can't be read: {e}"))?;
                let quiet = vec![0.0; 8000];
                let samples = [&quiet[..], &samples, &quiet].concat();
                let written = dictate(test, &samples, dictation, &before)?;
                if date {
                    // How many are right is counted afterwards, not a check.
                    sleep(Duration::from_secs(4));
                    let right = written.text.starts_with(&wanted);
                    let list = serde_json::to_string(&second_typist::words_to_check());
                    return Ok(format!(
                        "DATE {}: {:?} in {}; the card lists {}",
                        if right { "right" } else { "WRONG" },
                        written.text,
                        ms(written.total),
                        list.unwrap_or_default()
                    ));
                }
                ensure(
                    written.text.starts_with(&wanted),
                    format!("it typed {:?}", written.text),
                )?;
                Ok(format!("{:?} in {}", written.text, ms(written.total)))
            });
        }
        self.shot("02-the-last");
        let files = |mode: &str| -> Vec<PathBuf> {
            list.iter()
                .filter(|note| note.len() == 5 && note[1] == mode)
                .map(|note| self.folder.join("speech").join(&note[2]))
                .collect()
        };
        let (dates, plain) = (files("date"), files("medical"));
        let note = plain[0].clone();
        self.check(
            "comparing the two fails, and MedASR's text still goes in",
            120,
            move |test| {
                let quiet = vec![0.0; 8000];
                let samples = crate::audio_toolkit::read_wav_samples(&note)
                    .map(|samples| [&quiet[..], &samples, &quiet].concat())
                    .map_err(|e| e.to_string())?;
                let before = test.log_lines("Comparing the two typists").len();
                second_typist::SELFTEST_FAIL.store(true, Ordering::SeqCst);
                let written = dictate(test, &samples, DictationMode::Medical, "The patient has");
                second_typist::SELFTEST_FAIL.store(false, Ordering::SeqCst);
                let written = written?;
                let logged = test.log_lines("Comparing the two typists").len() - before;
                ensure(
                    logged > 0,
                    "the comparison didn't fail, so nothing was tried",
                )?;
                ensure(
                    written
                        .text
                        .starts_with("The patient has mild shortness of breath."),
                    format!("it typed {:?}", written.text),
                )?;
                // And the next one is as usual.
                let next = dictate(test, &samples, DictationMode::Medical, "The patient has")?;
                ensure(
                    next.text == written.text,
                    format!("the next one typed {:?}", next.text),
                )?;
                Ok(format!(
                    "{:?} in {}, failed {logged} time(s); the next dictation typed the same",
                    written.text,
                    ms(written.total)
                ))
            },
        );
        self.check(
            "the card goes when the next dictation starts",
            300,
            move |test| card_goes(test, &dates, &plain[0]),
        );
    }

    /// Everything that the app's own page starts after launch.
    fn starts(self: &Arc<Self>) {
        let (width, height) = os::screen_size();
        self.info(
            "machine",
            format!(
                "Windows {}, screen {width}x{height}, {} processors; in front at launch: {}",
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

    /// Runs a line of JavaScript in a window's page.
    fn ask(&self, window: &str, script: &str) -> Result<String, String> {
        let window = self
            .app
            .get_webview_window(window)
            .ok_or("there is no such window")?;
        let (sender, answer) = mpsc::channel();
        window
            .eval_with_callback(script, move |answer| {
                let _ = sender.send(answer);
            })
            .map_err(|e| e.to_string())?;
        answer
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "the page didn't answer".into())
    }

    /// Clicks the button with this text or label, once it can be clicked.
    fn press(&self, button: &str) -> Result<(), String> {
        let script = format!(
            "(() => {{ const b = [...document.querySelectorAll('button')].find((b) => \
             (b.innerText.trim() === {button:?} || b.getAttribute('aria-label') === {button:?}) \
             && !b.disabled); if (!b) return 'no'; b.click(); return 'yes'; }})()"
        );
        wait(10_000, || {
            let pressed = self
                .ask("main", &script)
                .is_ok_and(|answer| answer.contains("yes"));
            if !pressed {
                sleep(Duration::from_millis(100));
            }
            pressed.then_some(())
        })
        .map(|_| ())
        .ok_or_else(|| format!("there is no button {button:?} to press; {}", self.page()))
    }

    /// What the main window says.
    fn page(&self) -> String {
        let text = self.ask("main", "document.body.innerText");
        text.unwrap_or_else(|e| e)
    }

    /// Waits until the page says `text`.
    fn page_says(&self, text: &str, limit_ms: u64) -> Result<Duration, String> {
        wait(limit_ms, || {
            // Headings are shown in capitals.
            let says = self.page().to_lowercase().contains(&text.to_lowercase());
            if !says {
                sleep(Duration::from_millis(50));
            }
            says.then_some(())
        })
        .map(|(_, took)| took)
        .ok_or_else(|| format!("the page doesn't say {text:?}: {}", self.page()))
    }

    /// Opens the main window at Auto Text.
    fn open_auto_text(&self) -> Result<(), String> {
        let window = self.app.get_webview_window("main");
        let window = window.ok_or("there is no main window")?;
        window.show().map_err(|e| e.to_string())?;
        window.set_focus().map_err(|e| e.to_string())?;
        sleep(Duration::from_millis(500));
        self.press("Auto Text")?;
        self.page_says("Teach a word by voice", 5000).map(|_| ())
    }

    fn close_main_window(&self) {
        if let Some(window) = self.app.get_webview_window("main") {
            let _ = window.hide();
        }
    }

    fn type_word(&self, word: &str) -> Result<(), String> {
        let script = format!(
            "(() => {{ const i = document.querySelector('input[aria-label^=\"Type the word\"]'); \
             if (!i) return 'no'; \
             Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, {word:?}); \
             i.dispatchEvent(new Event('input', {{ bubbles: true }})); return 'yes'; }})()"
        );
        let answer = self.ask("main", &script)?;
        ensure(
            answer.contains("yes"),
            format!("no box to type in: {}", self.page()),
        )
    }
}

/// This PC has none, and the page says so.
fn no_microphone(test: &Arc<Test>, word: &str) -> Outcome {
    test.open_auto_text()?;
    test.shot("10-auto-text");
    test.type_word(word)?;
    test.press("Teach")?;
    let took = test.page_says("The microphone couldn't be opened.", 20_000);
    test.shot("11-no-microphone");
    let took = took?;
    test.press("Cancel")?;
    test.page_says("Type the word, then say it", 5000)?;
    test.close_main_window();
    Ok(format!("the page said so after {}", ms(took)))
}

fn teach(test: &Arc<Test>, word: &str, files: &[String], shots: Option<String>) -> Outcome {
    let mut said = VecDeque::new();
    for file in files {
        let file = test.folder.join("speech").join(file);
        said.push_back(crate::audio_toolkit::read_wav_samples(file).map_err(|e| e.to_string())?);
    }
    *SAID.lock().unwrap() = said;
    *HANDED.lock().unwrap() = None;
    TOOK.lock().unwrap().clear();
    test.open_auto_text()?;
    test.type_word(word)?;
    test.press("Teach")?;
    if let Some(voice) = &shots {
        for (shot, text) in [("12-lesson", "1 of 4"), ("13-sentence", "3 of 4")] {
            test.page_says(text, 30_000)?;
            test.page_says("Speak now", 5000)?;
            test.shot(&format!("{shot}-{voice}"));
        }
    }
    let done = test.page_says("in a dictation to try it.", 60_000);
    let last = HANDED.lock().unwrap().take().map(|handed| handed.elapsed());
    if let Some(voice) = &shots {
        test.shot(&format!("14-done-{voice}"));
    }
    done?;
    let took: Vec<String> = TOOK
        .lock()
        .unwrap()
        .iter()
        .copied()
        .chain(last)
        .map(ms)
        .collect();
    let left = SAID.lock().unwrap().len();
    test.close_main_window();
    // The last two are only asked for if it sounded different each time.
    ensure(left <= 2, format!("{left} recordings weren't asked for"))?;
    Ok(format!(
        "{} recordings; from the end of one to the next (0.6 s of it a pause), and to Done: {}",
        files.len() - left,
        took.join(", ")
    ))
}

fn forget(test: &Arc<Test>, word: &str) -> Outcome {
    test.open_auto_text()?;
    test.press(&format!("Forget \u{201c}{word}\u{201d}"))?;
    let label = format!("Forget \u{201c}{word}\u{201d}");
    let gone = wait(10_000, || {
        let script = format!(
            "[...document.querySelectorAll('button')].some((b) => b.getAttribute('aria-label') === {label:?})"
        );
        test.ask("main", &script)
            .is_ok_and(|answer| answer == "false")
            .then_some(())
    });
    test.close_main_window();
    gone.map(|(_, took)| format!("it is off the list after {}", ms(took)))
        .ok_or_else(|| "it is still on the list".into())
}

/// The list's own file.
fn on_disk(test: &Arc<Test>, words: &[String]) -> Outcome {
    let file = crate::portable::resolve_app_data(&test.app, "taught_words.json");
    let file = file.map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let list: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let list = list.as_array().ok_or("not a list")?;
    let texts: Vec<&str> = list
        .iter()
        .filter_map(|word| word["text"].as_str())
        .collect();
    ensure(texts == words, format!("it holds {texts:?}"))?;
    Ok(format!("{} bytes for {} words", bytes.len(), words.len()))
}

fn download(test: &Arc<Test>, id: &str) -> Outcome {
    let start = Instant::now();
    let app = &test.app;
    let models = app.state::<Arc<crate::managers::model::ModelManager>>();
    let model = models
        .get_model_info(id)
        .ok_or("the app doesn't know this model")?;
    if model.is_downloaded {
        return Ok("it was already there".into());
    }
    tauri::async_runtime::block_on(crate::commands::models::download_model(
        app.clone(),
        app.state(),
        id.into(),
    ))?;
    let bytes = models
        .get_model_path(id)
        .and_then(|path| Ok(std::fs::metadata(path)?.len()))
        .map_err(|e| e.to_string())?;
    Ok(format!("{bytes} bytes in {}", ms(start.elapsed())))
}

/// What one dictation gave.
struct Written {
    text: String,
    total: Duration,
    /// From the app's log.
    transcribing: String,
}

/// Discards `samples` and brings them back, as after a dictation discarded by
/// mistake.
fn dictate(
    test: &Arc<Test>,
    samples: &[f32],
    mode: DictationMode,
    before: &str,
) -> Result<Written, String> {
    const TRANSCRIBED: &str = "Transcription completed in";
    let app = &test.app;
    let state = test.fill_box(before)?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let transcribed_before = test.log_lines(TRANSCRIBED).len();
    let recording = Recording::new(samples.to_vec(), mode, Duration::from_secs(5));
    bring_back::discard(app, recording);
    let start = Instant::now();
    bring_back::request(app);
    let text = wait(50_000, || {
        os::text(state.text_box).filter(|text| text != before)
    });
    let Some((text, _)) = text else {
        return Err(format!(
            "no text after 50 s; notice {:?}, card {:?}, still held {}",
            notices::tray_headline(app).map(|n| n.code),
            card::current_card(),
            bring_back::menu_entry().is_some()
        ));
    };
    let total = start.elapsed();
    settled(test, Duration::from_millis(700))?;
    test.front_kept(&state)?;
    old_text_is_back()?;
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

/// A card is up, the next dictation starts, and the card goes at once.
fn card_goes(test: &Arc<Test>, dates: &[PathBuf], plain: &PathBuf) -> Outcome {
    let read = |file: &PathBuf| {
        let quiet = vec![0.0; 8000];
        crate::audio_toolkit::read_wav_samples(file)
            .map(|samples| [&quiet[..], &samples, &quiet].concat())
            .map_err(|e| e.to_string())
    };
    for file in dates {
        dictate(test, &read(file)?, DictationMode::Medical, "")?;
        if wait(6000, || os::visible_window(CARD_TITLE)).is_none() {
            continue;
        }
        sleep(Duration::from_secs(2));
        test.shot("03-card");
        let listed = second_typist::words_to_check().len();
        let next = Recording::new(read(plain)?, DictationMode::Medical, Duration::from_secs(5));
        bring_back::discard(&test.app, next);
        ensure(
            !second_typist::words_to_check().is_empty(),
            "the list was gone before the next dictation",
        )?;
        bring_back::request(&test.app);
        let (_, took) = wait(1500, || {
            (os::visible_window(CARD_TITLE).is_none() && second_typist::words_to_check().is_empty())
                .then_some(())
        })
        .ok_or("the card is still there 1.5 s later")?;
        settled(test, Duration::from_millis(700))?;
        test.shot("04-next-dictation");
        return Ok(format!(
            "{listed} places were listed; gone {} after the start",
            ms(took)
        ));
    }
    Err("no dictation gave a card".into())
}

/// What was copied before comes back once the text went in.
fn old_text_is_back() -> Result<Duration, String> {
    wait(12_000, || {
        sleep(Duration::from_millis(50));
        os::read_clipboard()
            .ok()
            .filter(|text| text == OLD_CLIPBOARD)
    })
    .map(|(_, took)| took)
    .ok_or_else(|| format!("the clipboard still holds {:?}", os::read_clipboard()))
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
