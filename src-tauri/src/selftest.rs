//! TEMPORARY, never merged: runs the second typist on a real Windows desktop and
//! writes what happened, with times, to a results file. Made from the self-test
//! of 22 December. Only made-up notes, spoken by Windows' own voices.

use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::bring_back::{self, Recording};
use crate::card::{self, CardButton, CardText, Message};
use crate::dictation_modes::{DictationMode, EVERYDAY_MODELS};
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, NoticeCode, NoticeSource};
use crate::paste_last;
use crate::second_typist;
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

fn recording(samples: &[f32]) -> Recording {
    Recording::new(
        samples.to_vec(),
        DictationMode::Medical,
        Duration::from_secs(5),
    )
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

    // --- The second typist -------------------------------------------------

    fn run_all(self: &Arc<Self>) {
        self.limited(120, |test| {
            test.starts();
            Ok(())
        })
        .unwrap_or_else(|e| {
            self.report("the app starts", Err(e));
        });
        self.run_first();
    }

    /// What goes in when the program in front answers Ctrl+V late: the paste
    /// alone, without any speech model.
    #[allow(dead_code)]
    fn late_pastes(self: &Arc<Self>) {
        for way in ["as it is now", "put back after 500 ms", "reliable paste"] {
            let mut settings = crate::settings::get_settings(&self.app);
            settings.paste_delay_after_ms = if way == "put back after 500 ms" {
                500
            } else {
                60
            };
            settings.reliable_paste = way == "reliable paste";
            crate::settings::write_settings(&self.app, settings);
            for late in [0u64, 50, 100, 150, 200, 300, 600, 1500] {
                let outcome = self.limited(60, move |test| {
                    test.reset()?;
                    late_paste(test, late)
                });
                self.info(
                    &format!("{way}, {late} ms late"),
                    outcome.unwrap_or_else(|e| format!("FAILED: {e}")),
                );
            }
        }
        self.report("the late pastes", Ok("measured".into()));
    }

    /// Only MedASR at first: the second typist is off and not downloaded.
    fn run_first(self: &Arc<Self>) {
        let done = self.limited(5 * 60, |test| download(test, MEDICAL_MODEL));
        if !self.report("MedASR downloads", done) {
            return;
        }
        let loaded = self.limited(180, |test| {
            let start = Instant::now();
            crate::commands::models::switch_active_model(&test.app, MEDICAL_MODEL)?;
            Ok(format!("after {}", ms(start.elapsed())))
        });
        if !self.report("MedASR loads", loaded) {
            return;
        }
        let odd = self.limited(300, |test| Ok(garbled_notes(test)));
        let odd = odd.unwrap_or_default();
        self.report(
            "short notes with a garbled word",
            ensure(!odd.is_empty(), "there are none").map(|()| format!("{}", odd.len())),
        );
        for (i, (name, samples)) in odd.into_iter().take(4).enumerate() {
            for old in [true, false] {
                let (samples, shot) = (
                    samples.clone(),
                    format!("1{i}-{}", if old { "old" } else { "new" }),
                );
                let outcome = self.limited(240, move |test| {
                    test.reset()?;
                    first_dictation(test, &samples, old, &shot)
                });
                let title = format!("{name}, first dictation after the download");
                if old {
                    // How it was before, to compare. Not a check.
                    self.info(&format!("{title}, OLD"), outcome.unwrap_or_else(|e| e));
                } else {
                    self.report(&format!("{title}, NEW"), outcome);
                }
            }
        }
    }

    #[allow(dead_code)]
    fn run_typists(self: &Arc<Self>) {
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
            crate::commands::models::switch_active_model(&test.app, MEDICAL_MODEL)?;
            let medasr = start.elapsed();
            wait(120_000, || second_typist::is_loaded().then_some(()))
                .ok_or("the second typist wasn't loaded after 2 minutes")?;
            Ok(format!(
                "MedASR after {}, the second typist after {}",
                ms(medasr),
                ms(start.elapsed())
            ))
        });
        if !self.report("both models load", loaded) {
            self.info("log", format!("{:?}", self.log_lines("typist")));
            return;
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.folder.join("speech"))
            .map(|files| files.flatten().map(|file| file.path()).collect())
            .unwrap_or_default();
        files.retain(|file| file.extension().is_some_and(|e| e == "wav"));
        files.sort();
        let mut all = Vec::new();
        let mut with_list: Option<Vec<f32>> = None;
        for file in &files {
            let name = file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let samples = match crate::audio_toolkit::read_wav_samples(file) {
                Ok(samples) => samples,
                Err(e) => {
                    self.report(&name, Err(format!("can't be read: {e}")));
                    continue;
                }
            };
            all.extend_from_slice(&samples);
            all.extend(vec![0.0; 16_000]);
            let shot = name.clone();
            let same = samples.clone();
            self.check(&name, 180, move |test| note(test, &samples, &shot));
            if with_list.is_none() && !second_typist::words_to_check().is_empty() {
                with_list = Some(same);
            }
        }
        match with_list {
            Some(samples) => {
                let same = samples.clone();
                self.check(
                    "a program that takes the text after 3 s",
                    120,
                    move |test| late_program(test, &same),
                );
                self.check("a program that doesn't take the text", 120, move |test| {
                    not_in(test, &samples)
                });
            }
            None => {
                self.report(
                    "a note with something to check",
                    Err("there is none".into()),
                );
            }
        }
        // How much longer the text takes, on one long dictation.
        for (name, on) in [
            ("long, second typist off", false),
            ("long, second typist on", true),
        ] {
            let all = all.clone();
            self.check(name, 400, move |test| {
                second_typist::change_second_typist_setting(test.app.clone(), on);
                if on {
                    wait(120_000, || second_typist::is_loaded().then_some(()))
                        .ok_or("it didn't load again")?;
                } else {
                    wait(20_000, || (!second_typist::is_loaded()).then_some(()))
                        .ok_or("it is still loaded")?;
                }
                let before = test.log_lines("The second typist").len();
                let written = dictate(test, &all)?;
                sleep(Duration::from_secs(if on { 60 } else { 1 }));
                let lines = test.log_lines("The second typist");
                Ok(format!(
                    "{:.0} s of speech: text in {}, transcribing {}; {} places listed; log: {:?}",
                    all.len() as f32 / 16_000.0,
                    ms(written.total),
                    written.transcribing,
                    second_typist::words_to_check().len(),
                    lines.get(before..).unwrap_or_default(),
                ))
            });
        }
        self.shot("30-long");
        self.check_dismiss();
    }

    /// The card's own Dismiss, pressed with the mouse.
    fn check_dismiss(self: &Arc<Self>) {
        let outcome = self.limited(60, |test| {
            let card = os::visible_window(CARD_TITLE).ok_or("no card to dismiss")?;
            let answer = test.ask_card(
                "(() => { const all = [...document.querySelectorAll('button')]; \
                 const b = all.find((b) => b.innerText.trim() === 'Dismiss'); \
                 const r = b.getBoundingClientRect(); \
                 return [r.left + r.width / 2, r.top + r.height / 2, window.devicePixelRatio]; })()",
            )?;
            let [x, y, scale]: [f64; 3] =
                serde_json::from_str(&answer).map_err(|e| format!("{answer}: {e}"))?;
            let corner = os::rect(card);
            ensure(
                os::click(
                    corner.left + (x * scale) as i32,
                    corner.top + (y * scale) as i32,
                ),
                "Windows refused the click",
            )?;
            wait(5000, || os::visible_window(CARD_TITLE).is_none().then_some(()))
                .ok_or("the card is still there")?;
            ensure(
                second_typist::words_to_check().is_empty(),
                "the list isn't empty",
            )?;
            Ok("the card closed and the list is empty".into())
        });
        self.report("Dismiss", outcome);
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

/// Never reads the clipboard while a paste is going on: `reliable_paste` would
/// take that for the program in front reading it.
fn late_paste(test: &Arc<Test>, late: u64) -> Outcome {
    const DICTATED: &str = "The dictated words.";
    let state = test.fill_box("")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    std::fs::write(test.folder.join("late.txt"), late.to_string()).map_err(|e| e.to_string())?;
    sleep(Duration::from_millis(500));
    paste_last::hold(
        &test.app,
        DICTATED.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    let start = Instant::now();
    paste_last::paste(&test.app, false);
    let text = wait(12_000, || {
        os::text(state.text_box).filter(|text| !text.is_empty())
    });
    // Until nothing has touched the clipboard for a second.
    let (mut last, mut since) = (os::clipboard_sequence(), Instant::now());
    let mut put_back = start.elapsed();
    wait(15_000, || {
        let now = os::clipboard_sequence();
        if now != last {
            (last, since) = (now, Instant::now());
            put_back = start.elapsed();
        }
        (since.elapsed() > Duration::from_secs(1)).then_some(())
    });
    let _ = std::fs::remove_file(test.folder.join("late.txt"));
    let clipboard = os::read_clipboard()?;
    let box_now = test.fresh_state()?.text;
    let what = match text.as_ref().map(|(text, _)| text.trim_end()) {
        None => "NOTHING went in".to_string(),
        Some(DICTATED) => "the dictation went in".to_string(),
        Some(OLD_CLIPBOARD) => "the OLD CLIPBOARD went in".to_string(),
        Some(other) => format!("something else went in: {other:?}"),
    };
    Ok(format!(
        "{what} after {}; clipboard last touched after {} at the latest, now {}; the box holds {:?}; notice {:?}",
        text.map_or("-".into(), |(_, took)| ms(took)),
        ms(put_back),
        if clipboard == OLD_CLIPBOARD { "the old text" } else { "NOT the old text" },
        box_now,
        notices::tray_headline(&test.app).map(|n| n.code),
    ))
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

/// The short notes in which MedASR alone writes a word that doesn't exist.
fn garbled_notes(test: &Arc<Test>) -> Vec<(String, Vec<f32>)> {
    let tm = test.app.state::<Arc<TranscriptionManager>>();
    let real = crate::garbled_words::RealWords::with([]);
    let mut files: Vec<PathBuf> = std::fs::read_dir(test.folder.join("speech"))
        .map(|files| files.flatten().map(|file| file.path()).collect())
        .unwrap_or_default();
    files.retain(|file| file.to_string_lossy().contains("-short-"));
    files.sort();
    let mut odd = Vec::new();
    for file in files {
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Ok(samples) = crate::audio_toolkit::read_wav_samples(&file) else {
            continue;
        };
        let quiet = vec![0.0; 6400];
        let samples = [&quiet[..], &samples, &quiet].concat();
        let text = tm.transcribe(samples.clone()).unwrap_or_default();
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        let found: Vec<&String> = crate::garbled_words::garbled(&words, &real)
            .into_iter()
            .map(|word| &words[word])
            .collect();
        test.info(
            &name,
            format!(
                "{:.1} s, MedASR alone: {text:?}, garbled: {found:?}",
                samples.len() as f32 / 16_000.0
            ),
        );
        if !found.is_empty() {
            odd.push((name, samples));
        }
    }
    odd
}

/// Set for what the app did before: nothing loads it after the download.
pub static OLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Switches the second typist on, downloads it, and dictates right away. The
/// first dictation must give what the second one does.
fn first_dictation(test: &Arc<Test>, samples: &[f32], old: bool, shot: &str) -> Outcome {
    const LIGHT: &str = EVERYDAY_MODELS[0];
    let app = &test.app;
    OLD.store(old, Ordering::SeqCst);
    second_typist::change_second_typist_setting(app.clone(), false);
    wait(20_000, || (!second_typist::is_loaded()).then_some(())).ok_or("it is still loaded")?;
    let models = app.state::<Arc<crate::managers::model::ModelManager>>();
    if models
        .get_model_info(LIGHT)
        .is_some_and(|model| model.is_downloaded)
    {
        wait(20_000, || models.delete_model(LIGHT).ok()).ok_or("its file can't be deleted")?;
    }
    second_typist::change_second_typist_setting(app.clone(), true);
    let downloaded = download(test, LIGHT)?;
    let start = Instant::now();
    let ready = wait(2000, || second_typist::is_loaded().then_some(()));
    // Back to the letter, and the dictation itself.
    sleep(Duration::from_secs(2).saturating_sub(start.elapsed()));
    sleep(Duration::from_secs_f32(samples.len() as f32 / 16_000.0));
    let in_memory = second_typist::is_loaded();
    let mut both = Vec::new();
    for nth in ["first", "second"] {
        let before = test.log_lines("second typist").len();
        let written = dictate(test, samples)?;
        sleep(Duration::from_secs(4));
        let list = serde_json::to_string(&second_typist::words_to_check()).unwrap_or_default();
        test.shot(&format!("{shot}-{nth}"));
        let log = test.log_lines("second typist");
        test.info(
            &format!("{shot}, {nth} dictation"),
            format!(
                "{:?} after {}; list {list}; log {:?}",
                written.text,
                ms(written.total),
                log.get(before..).unwrap_or_default()
            ),
        );
        second_typist::forget(app);
        both.push((written.text, list));
    }
    let what = format!(
        "{downloaded}; in memory {}; when the first dictation ended: {in_memory}",
        ready.map_or("not 2 s after it".into(), |(_, took)| format!(
            "{} after it",
            ms(took)
        )),
    );
    ensure(in_memory, format!("too late: {what}"))?;
    ensure(
        both[0] == both[1],
        format!("the first dictation differs: {what}: {both:?}"),
    )?;
    Ok(format!("{what}; both dictations gave the same"))
}

/// One short note, and what the card says about it.
fn note(test: &Arc<Test>, samples: &[f32], name: &str) -> Outcome {
    let quiet = vec![0.0; 8000];
    let samples = [&quiet[..], samples, &quiet].concat();
    let before = test.log_lines("The second typist").len();
    let state = test.state()?;
    let written = dictate(test, &samples)?;
    let seconds = samples.len() as f32 / 16_000.0;
    test.info(
        name,
        format!(
            "{seconds:.1} s of speech: text in {} after asking, of which transcribing {}: {:?}",
            ms(written.total),
            written.transcribing,
            written.text
        ),
    );
    let words = CardText::Message(Message::CheckWords);
    let shown = wait(20_000, || {
        card::current_card()
            .filter(|card| card.text == words)
            .and(os::visible_window(CARD_TITLE))
    });
    // It may find more, and the page needs a moment.
    sleep(Duration::from_secs(4));
    let list = serde_json::to_string(&second_typist::words_to_check()).unwrap_or_default();
    test.info(name, format!("the list: {list}"));
    let lines = test.log_lines("The second typist");
    test.info(
        name,
        format!("log: {:?}", lines.get(before..).unwrap_or_default()),
    );
    test.shot(&format!("20-{name}"));
    let Some((window, took)) = shown else {
        ensure(list == "[]", "there is something to check, but no card")?;
        return Ok("nothing to check".into());
    };
    let says = test.ask_card("document.body.innerText")?;
    let sizes = test.ask_card(
        "(() => { const r = document.querySelector('.fc').getBoundingClientRect(); \
         return [r.width, r.height, window.innerWidth, window.innerHeight, window.devicePixelRatio]; })()",
    )?;
    let rect = os::rect(window);
    let (width, height) = os::screen_size();
    ensure(
        rect.left >= 0 && rect.top >= 0 && rect.right <= width && rect.bottom <= height,
        format!("the card is off the screen: {rect:?} on {width}x{height}"),
    )?;
    test.front_kept(&state)?;
    Ok(format!(
        "card {} after the text settled, at {rect:?}, page {sizes}, mic at {:?}; it says {says}",
        ms(took),
        os::visible_window(MIC_TITLE).map(os::rect)
    ))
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
fn dictate(test: &Arc<Test>, samples: &[f32]) -> Result<Written, String> {
    const TRANSCRIBED: &str = "Transcription completed in";
    let app = &test.app;
    let state = test.fill_box("")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let transcribed_before = test.log_lines(TRANSCRIBED).len();
    bring_back::discard(app, recording(samples));
    let start = Instant::now();
    bring_back::request(app);
    let text = wait(200_000, || {
        os::text(state.text_box).filter(|text| !text.is_empty())
    });
    let Some((text, _)) = text else {
        return Err(format!(
            "no text after 200 s; notice {:?}, card {:?}, still held {}",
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

/// The dictation goes in, though the program was busy for 3 seconds.
fn late_program(test: &Arc<Test>, samples: &[f32]) -> Outcome {
    let quiet = vec![0.0; 8000];
    let samples = [&quiet[..], samples, &quiet].concat();
    let usual = dictate(test, &samples)?;
    second_typist::forget(&test.app);
    let late = test.folder.join("late.txt");
    std::fs::write(&late, "3000").map_err(|e| e.to_string())?;
    let slow = dictate(test, &samples);
    let _ = std::fs::remove_file(&late);
    let slow = slow?;
    ensure(
        slow.text == usual.text,
        format!("{:?} went in, usually {:?}", slow.text, usual.text),
    )?;
    Ok(format!(
        "the same text went in after {}, usually after {}; the old text is back",
        ms(slow.total),
        ms(usual.total)
    ))
}

/// The program in front never takes the text. The card says that first, and what
/// there is to check comes after it.
fn not_in(test: &Arc<Test>, samples: &[f32]) -> Outcome {
    let app = &test.app;
    let quiet = vec![0.0; 8000];
    let samples = [&quiet[..], samples, &quiet].concat();
    let state = test.fill_box("")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let late = test.folder.join("late.txt");
    std::fs::write(&late, "swallow").map_err(|e| e.to_string())?;
    let start = Instant::now();
    bring_back::discard(app, recording(&samples));
    bring_back::request(app);
    let failed = CardText::Notice(NoticeCode::PasteFailed);
    let told = wait(60_000, || {
        card::current_card().filter(|card| card.text == failed)
    });
    let _ = std::fs::remove_file(&late);
    told.ok_or_else(|| format!("nobody said so: {:?}", card::current_card()))?;
    let told = start.elapsed();
    sleep(Duration::from_secs(1));
    let first = test.ask_card("document.body.innerText")?;
    test.shot("25-not-in");
    let list = second_typist::words_to_check().len();
    let clipboard = os::read_clipboard();
    ensure(
        clipboard.as_deref() != Ok(OLD_CLIPBOARD),
        "the old text is on the clipboard, and could still go in",
    )?;
    card::press_card_button(app.clone(), CardButton::PasteAgain);
    let (text, took) = wait(15_000, || {
        os::text(state.text_box).filter(|text| !text.is_empty())
    })
    .ok_or("Paste Again put nothing in")?;
    let words = CardText::Message(Message::CheckWords);
    wait(15_000, || {
        card::current_card().filter(|card| card.text == words)
    })
    .ok_or_else(|| {
        format!(
            "no list after it, though {list} places were found: {:?}",
            card::current_card()
        )
    })?;
    sleep(Duration::from_secs(1));
    let then = test.ask_card("document.body.innerText")?;
    test.shot("26-the-list-after-it");
    Ok(format!(
        "told after {}: {first}; {list} places found; Paste Again: {text:?} after {}; then {then}",
        ms(told),
        ms(took)
    ))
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
