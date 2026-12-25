//! Programs that are slow to paste, or never do: what goes in, what is on the
//! clipboard afterwards, and what the doctor is told.

use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::MutexGuard;

use super::*;

/// The app can't send its keys (`input::send_paste_ctrl_v`).
pub static NO_KEYS: AtomicBool = AtomicBool::new(false);

const DICTATED: &str = "The dictated words.";
const SECOND: &str = "Second dictation.";
/// What the app logs once it has dealt with the clipboard.
const LOG: &str = "[reliable-paste]";
const SETTLED: [&str; 2] = ["restored previous clipboard", "leaving it untouched"];

/// How late a program is, in milliseconds.
#[derive(Clone, Copy, Default)]
struct Late {
    /// Before it looks at the clipboard at all.
    before: u64,
    /// Between a page's own script reading it and the browser putting it in.
    between: u64,
    /// The page keeps the text to itself, so its box stays empty.
    hides: bool,
    /// The cursor isn't in the page's text box.
    nowhere: bool,
}

fn late(before: u64) -> Late {
    Late {
        before,
        ..Default::default()
    }
}

/// What a page or the Java program says that it holds.
#[derive(Clone, Debug, Default, Deserialize)]
struct Shown {
    text: String,
    focused: bool,
    /// The last time it was asked to empty itself.
    cleared: u64,
}

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Self-test</title><body>
<script>
document.title = "Self-test " + location.pathname.slice(1);
// A plain text box, or one that takes formatted text, as many note editors do.
const rich = location.pathname.startsWith("/rich");
const t = document.createElement(rich ? "div" : "textarea");
if (rich) t.contentEditable = "true";
t.style = "width:90vw;height:70vh;font-size:22px;border:1px solid";
document.body.append(t);
t.focus();
let plan = { before: 0, between: 0, hides: false, nowhere: false, clear: 0 };
let cleared = 0;
const busy = (ms) => { const end = performance.now() + ms; while (performance.now() < end); };
const tell = () => fetch("/shown", { method: "POST", body: JSON.stringify({
  text: rich ? t.innerText : t.value, cleared,
  focused: document.hasFocus() && document.activeElement === t }) });
t.addEventListener("keydown", (e) => { if (e.ctrlKey && e.key.toLowerCase() === "v") busy(plan.before); });
t.addEventListener("paste", (e) => {
  if (plan.between) { e.clipboardData.getData("text/plain"); busy(plan.between); }
  if (plan.hides) { e.clipboardData.getData("text/plain"); e.preventDefault(); }
});
t.addEventListener("input", tell);
setInterval(async () => {
  plan = await (await fetch("/plan")).json();
  if (plan.clear !== cleared) {
    if (rich) t.innerHTML = ""; else t.value = "";
    t.focus(); cleared = plan.clear;
  }
  if (plan.nowhere) t.blur();
  tell();
}, 80);
</script>"#;

/// Serves the page to a browser, and keeps what it says that it holds.
struct Pages {
    port: u16,
    plan: Mutex<(u64, Late)>,
    shown: Mutex<Shown>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Pages {
    fn start() -> std::io::Result<Arc<Self>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let pages = Arc::new(Self {
            port: listener.local_addr()?.port(),
            plan: Mutex::default(),
            shown: Mutex::default(),
        });
        let serving = Arc::clone(&pages);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let pages = Arc::clone(&serving);
                std::thread::spawn(move || {
                    let _ = pages.answer(stream);
                });
            }
        });
        Ok(pages)
    }

    fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let (mut request, mut length) = (String::new(), 0);
        reader.read_line(&mut request)?;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let (kind, answer) = if request.starts_with("GET /plan") {
            let (clear, late) = *lock(&self.plan);
            let plan = serde_json::json!({
                "clear": clear, "before": late.before, "between": late.between,
                "hides": late.hides, "nowhere": late.nowhere });
            ("application/json", plan.to_string())
        } else if request.starts_with("POST /shown") {
            if let Ok(shown) = serde_json::from_slice(&body) {
                *lock(&self.shown) = shown;
            }
            ("text/plain", String::new())
        } else {
            ("text/html; charset=utf-8", PAGE.to_string())
        };
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        )
    }
}

/// A program with a text field, which the dictation goes into.
#[derive(Clone)]
enum Program {
    /// `box.ps1`: a classic Windows text box.
    Classic,
    /// A web page.
    Browser { window: isize, pages: Arc<Pages> },
    /// `SwingBox.java`.
    Java { window: isize },
}

static CLEARS: AtomicU64 = AtomicU64::new(0);

impl Program {
    /// In front, empty, and as late as `late` from now on.
    fn prepare(&self, test: &Arc<Test>, late: Late) -> Result<(), String> {
        let clear = CLEARS.fetch_add(1, Ordering::SeqCst) + 1;
        let window = match self {
            Self::Classic => {
                test.fill_box("")?;
                return plan_box(test, &late.before.to_string());
            }
            Self::Browser { window, pages } => {
                *lock(&pages.plan) = (clear, late);
                *window
            }
            Self::Java { window } => {
                let plan = format!("{clear} {}", late.before);
                std::fs::write(test.folder.join("swing-plan.txt"), plan)
                    .map_err(|e| e.to_string())?;
                *window
            }
        };
        wait(15_000, || {
            if os::foreground() != window {
                os::focus(window);
                sleep(Duration::from_millis(100));
            }
            let shown = self.shown(test)?;
            (shown.cleared == clear && shown.focused && shown.text.is_empty()).then_some(())
        })
        .map(|_| ())
        .ok_or_else(|| {
            format!(
                "it never got ready: {:?}; in front is {}",
                self.shown(test),
                os::describe(os::foreground())
            )
        })
    }

    fn shown(&self, test: &Arc<Test>) -> Option<Shown> {
        match self {
            Self::Classic => {
                let state = test.state().ok()?;
                Some(Shown {
                    text: os::text(state.text_box)?,
                    focused: state.foreground,
                    cleared: 0,
                })
            }
            Self::Browser { pages, .. } => Some(lock(&pages.shown).clone()),
            Self::Java { .. } => {
                serde_json::from_slice(&std::fs::read(test.folder.join("swing.json")).ok()?).ok()
            }
        }
    }

    fn text(&self, test: &Arc<Test>) -> Option<String> {
        // A rich text box ends in a space that doesn't break.
        self.shown(test)
            .map(|shown| shown.text.replace('\u{a0}', " "))
    }

    /// The first text that it shows within `limit`.
    fn gets(&self, test: &Arc<Test>, limit: u64) -> Option<(String, Duration)> {
        wait(limit, || self.text(test).filter(|text| !text.is_empty()))
    }
}

/// Tells `box.ps1` what to do with Ctrl+V: a number of milliseconds to wait,
/// "swallow" or "ansi".
fn plan_box(test: &Arc<Test>, plan: &str) -> Result<(), String> {
    std::fs::write(test.folder.join("late.txt"), plan).map_err(|e| e.to_string())
}

fn paste(test: &Arc<Test>, text: &str) {
    paste_last::hold(
        &test.app,
        text.into(),
        DictationMode::Medical,
        Instant::now(),
    );
    paste_last::paste(&test.app, false);
}

/// What the app logged about its pastes from `from` on.
fn logged(test: &Arc<Test>, from: usize) -> Vec<String> {
    let lines = test.log_lines(LOG);
    let new = lines.get(from..).unwrap_or_default();
    new.iter()
        .filter_map(|line| line.split(LOG).nth(1))
        .map(|line| line.trim().to_string())
        .collect()
}

/// Waits until the app is done with the clipboard, `times` times over.
fn clipboard_done(test: &Arc<Test>, from: usize, times: usize) -> Result<Duration, String> {
    let done = || {
        logged(test, from)
            .iter()
            .filter(|line| SETTLED.iter().any(|end| line.contains(end)))
            .count()
            >= times
    };
    let (_, took) = wait(20_000, || {
        if done() {
            return Some(());
        }
        sleep(Duration::from_millis(20));
        None
    })
    .ok_or_else(|| {
        format!(
            "the clipboard was never dealt with: {:?}",
            logged(test, from)
        )
    })?;
    sleep(Duration::from_millis(400));
    Ok(took)
}

fn clipboard() -> String {
    os::read_clipboard().unwrap_or_else(|_| "(no text)".into())
}

fn notice(test: &Arc<Test>) -> Option<NoticeCode> {
    notices::tray_headline(&test.app).map(|notice| notice.code)
}

/// Whose text went in.
fn name(text: &str) -> String {
    match text.trim_end() {
        "" => "NOTHING".into(),
        DICTATED => "the dictation".into(),
        text if text.contains(OLD_CLIPBOARD) => format!("the OLD CLIPBOARD ({text:?})"),
        text => format!("{text:?}"),
    }
}

/// When the clipboard was read, and what the app saw in the text box.
fn seen(test: &Arc<Test>, from: usize) -> String {
    let seen: Vec<_> = logged(test, from)
        .into_iter()
        .filter(|line| line.starts_with("clipboard read") || line.starts_with("look"))
        .collect();
    let (first, last) = (seen.first(), seen.last());
    match seen.len() {
        0 => "no read seen".into(),
        1 | 2 => seen.join(", "),
        n => format!("{first:?}, {:?} ... {last:?} ({n} in all)", seen.get(1)),
    }
}

/// One dictation: it goes in, once, and the old clipboard comes back.
fn goes_in(test: &Arc<Test>, program: &Program, late: Late) -> Outcome {
    program.prepare(test, late)?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    sleep(Duration::from_millis(300));
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    let text = program.gets(test, late.before + late.between + 5000);
    let took = start.elapsed();
    clipboard_done(test, from, 1)?;
    let back = start.elapsed();
    if text.is_none() {
        return Err(format!(
            "NOTHING went in; notice {:?}; log {:?}",
            notice(test),
            logged(test, from)
        ));
    }
    let holds = program.text(test).unwrap_or_default();
    let clipboard = clipboard();
    let detail = format!(
        "{} went in after {}; {}; done after {}; the clipboard holds {}; notice {:?}",
        name(&holds),
        ms(took),
        seen(test, from),
        ms(back),
        if clipboard == OLD_CLIPBOARD {
            "the old text".to_string()
        } else {
            format!("{clipboard:?}")
        },
        notice(test),
    );
    let right =
        holds.trim_end() == DICTATED && clipboard == OLD_CLIPBOARD && notice(test).is_none();
    if right {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// Kills a program and all it started.
struct Started(Child);
impl Drop for Started {
    fn drop(&mut self) {
        let id = self.0.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &id])
            .output();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn window(title: &str) -> Result<isize, String> {
    let (window, _) = wait(45_000, || {
        sleep(Duration::from_millis(100));
        os::window_titled(title)
    })
    .ok_or_else(|| format!("no window called {title:?}"))?;
    // Drawn, with its first messages out of the way.
    sleep(Duration::from_secs(3));
    Ok(window)
}

fn browser(
    test: &Arc<Test>,
    name: &str,
    exe: &str,
    chromium: bool,
) -> Result<(Program, Started), String> {
    let exe = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|folder| PathBuf::from(folder).join(exe))
        .find(|exe| exe.exists())
        .ok_or("it isn't installed")?;
    let pages = Pages::start().map_err(|e| e.to_string())?;
    let url = format!("http://127.0.0.1:{}/{name}", pages.port);
    let profile = test.folder.join(format!("profile-{name}"));
    std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    if chromium {
        command
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--do-not-de-elevate",
                "--window-size=700,500",
            ]);
    } else {
        let settings = "user_pref(\"browser.aboutwelcome.enabled\", false);\n\
             user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
             user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");\n\
             user_pref(\"datareporting.policy.dataSubmissionEnabled\", false);\n\
             user_pref(\"termsofuse.bypassNotification\", true);\n\
             user_pref(\"browser.preonboarding.enabled\", false);\n";
        std::fs::write(profile.join("user.js"), settings).map_err(|e| e.to_string())?;
        command
            .arg("-no-remote")
            .arg("-profile")
            .arg(&profile)
            .arg(url);
    }
    let started = Started(command.spawn().map_err(|e| e.to_string())?);
    let window = window(&format!("Self-test {name}"))?;
    Ok((Program::Browser { window, pages }, started))
}

fn java(test: &Arc<Test>) -> Result<(Program, Started), String> {
    let source = std::env::var("AESPLIN_SELFTEST_JAVA").map_err(|_| "no Java program given")?;
    let java = std::env::var("JAVA_HOME_17_X64")
        .map(|home| format!("{home}\\bin\\java.exe"))
        .unwrap_or_else(|_| "java".into());
    let started = Command::new(java)
        .arg(source)
        .arg(&test.folder)
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Started(started);
    let window = window("Self-test java")?;
    Ok((Program::Java { window }, started))
}

/// Reads every change to the clipboard `after` that long, as some clipboard
/// managers do. Until it is dropped.
struct Reader(Arc<AtomicBool>);
impl Reader {
    fn start(after: u64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut last = os::clipboard_sequence();
            while !stopped.load(Ordering::SeqCst) {
                if os::clipboard_sequence() != last {
                    sleep(Duration::from_millis(after));
                    let _ = os::read_clipboard();
                    last = os::clipboard_sequence();
                }
                sleep(Duration::from_millis(1));
            }
        });
        Self(stop)
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Test {
    pub(super) fn slow_programs(self: &Arc<Self>) {
        self.each_program("Windows text box", &Program::Classic);
        self.one_box();
        for (name, exe, chromium) in [
            ("chrome", "Google/Chrome/Application/chrome.exe", true),
            ("rich-chrome", "Google/Chrome/Application/chrome.exe", true),
            ("edge", "Microsoft/Edge/Application/msedge.exe", true),
            ("firefox", "Mozilla Firefox/firefox.exe", false),
        ] {
            match self.limited(90, move |test| browser(test, name, exe, chromium)) {
                Ok((program, _running)) => {
                    self.each_program(name, &program);
                    self.each_page(name, &program);
                    self.shot(&format!("40-{name}"));
                }
                Err(e) => {
                    self.shot(&format!("40-{name}"));
                    self.report(&format!("{name} opens"), Err(e));
                }
            }
        }
        match self.limited(90, java) {
            Ok((program, _running)) => {
                self.each_program("java", &program);
                self.shot("40-java");
            }
            Err(e) => {
                self.shot("40-java");
                self.report("java opens", Err(e));
            }
        }
        let _ = std::fs::remove_file(self.folder.join("late.txt"));
    }

    fn measure(self: &Arc<Self>, program: &Program, late: Late) -> Outcome {
        let program = program.clone();
        self.limited(60, move |test| {
            notices::clear(&test.app, NoticeSource::Dictation);
            if matches!(program, Program::Classic) {
                test.reset()?;
            }
            goes_in(test, &program, late)
        })
    }

    /// The same dictation into a program that is more and more late.
    fn each_program(self: &Arc<Self>, name: &str, program: &Program) {
        for before in [0, 0, 0, 300, 1000, 1500, 4000, 6500] {
            let done = self.measure(program, late(before));
            let what = format!("{name}, {before} ms late");
            // They drop a paste that is more than 5 seconds late themselves.
            if before > 5000 && ["chrome", "rich-chrome", "edge"].contains(&name) {
                let right = done.as_ref().map_or_else(|e| e.contains("NOTHING"), |_| true);
                let said = done.unwrap_or_else(|e| e);
                self.report(&what, if right { Ok(said) } else { Err(said) });
            } else {
                self.report(&what, done);
            }
        }
        let done = self.measure(program, late(10_000));
        self.info(
            &format!("{name}, 10 s late"),
            done.unwrap_or_else(|e| format!("NOT RIGHT: {e}")),
        );
        let in_it = program.clone();
        let both = self.limited(60, move |test| two_in(test, &in_it, late(2000), 700));
        self.report(&format!("{name}, two dictations while it is busy"), both);
    }

    /// What a page's own script does with the text.
    fn each_page(self: &Arc<Self>, name: &str, program: &Program) {
        for between in [300, 700, 1500, 3000] {
            let late = Late {
                between,
                ..Default::default()
            };
            let done = self.measure(program, late);
            let what = format!("{name}, its script takes {between} ms over the text");
            // Firefox doesn't show what is in its text boxes: a known limit.
            if name == "firefox" && between > 1000 {
                self.info(&what, done.unwrap_or_else(|e| format!("NOT RIGHT: {e}")));
            } else {
                self.report(&what, done);
            }
        }
        let in_it = program.clone();
        let hidden = self.limited(60, move |test| hides(test, &in_it));
        self.report(
            &format!("{name}, the page keeps the text to itself"),
            hidden,
        );
        let in_it = program.clone();
        let typed = self.limited(60, move |test| types_on(test, &in_it));
        self.report(&format!("{name}, the doctor types on at once"), typed);
        let in_it = program.clone();
        let nowhere = self.limited(60, move |test| nowhere(test, &in_it));
        self.info(
            &format!("{name}, the cursor isn't in a text box"),
            nowhere.unwrap_or_else(|e| e),
        );
        let in_it = program.clone();
        let busy = self.limited(150, move |test| on_a_busy_pc(test, &in_it));
        self.report(&format!("{name}, on a PC that is busy all along"), busy);
    }

    /// Everything else, with the classic text box.
    fn one_box(self: &Arc<Self>) {
        self.check("nothing takes the text", 60, nothing_takes_it);
        self.check("a program that hangs for 10 s", 60, hangs);
        self.check("two dictations in a row", 60, two_in_a_row);
        self.check("something else is copied meanwhile", 60, copied_meanwhile);
        self.check("another program has the clipboard open", 60, |test| {
            os::write_clipboard(OLD_CLIPBOARD)?;
            Program::Classic.prepare(test, late(0))?;
            std::thread::spawn(|| os::hold_clipboard_open(Duration::from_millis(350)));
            sleep(Duration::from_millis(50));
            goes_in_as_it_is(test, 1)
        });
        self.check("it is open when the old text goes back", 60, |test| {
            os::write_clipboard(OLD_CLIPBOARD)?;
            Program::Classic.prepare(test, late(0))?;
            std::thread::spawn(|| {
                sleep(Duration::from_millis(1000));
                os::hold_clipboard_open(Duration::from_millis(450))
            });
            goes_in_as_it_is(test, 1)
        });
        for after in [0, 100, 300] {
            let outcome = self.limited(60, move |test| {
                test.reset()?;
                let _reader = Reader::start(after);
                goes_in(test, &Program::Classic, late(3000))
            });
            let name =
                format!("3 s late, and another program reads the text after {after} ms already");
            self.report(&name, outcome);
        }
        self.check("the markers", 60, markers);
        self.check("a picture had been copied", 60, |test| {
            os::write_picture()?;
            let before = os::picture_forms()?;
            let said = kept(test)?;
            let after = os::picture_forms()?;
            let detail = format!("{said}; before {before:?}, after {after:?}");
            if before == after && before.len() == 4 {
                Ok(detail)
            } else {
                Err(detail)
            }
        });
        self.check("formatted text had been copied", 60, |test| {
            os::write_formatted(OLD_CLIPBOARD, "<b>what the doctor had copied</b>")?;
            let before = os::clipboard_formats()?;
            let said = kept(test)?;
            let now = clipboard();
            ensure(now == OLD_CLIPBOARD, format!("the clipboard holds {now:?}"))?;
            Ok(format!(
                "{said}; forms before {before:?}, after {:?}",
                os::clipboard_formats()?
            ))
        });
        self.check("nothing had been copied", 60, |test| {
            os::clear_clipboard()?;
            let said = kept(test)?;
            let now = clipboard();
            ensure(now == "(no text)", format!("the clipboard holds {now:?}"))?;
            Ok(format!("{said}; forms {:?}", os::clipboard_formats()?))
        });
        self.check("an old program that asks for plain text", 60, |test| {
            Program::Classic.prepare(test, late(0))?;
            plan_box(test, "ansi")?;
            os::write_clipboard(OLD_CLIPBOARD)?;
            goes_in_as_it_is(test, 1)
        });
        self.check("text copied in a slow remote session", 60, |test| {
            Program::Classic.prepare(test, late(0))?;
            os::offer_slowly(OLD_CLIPBOARD, Duration::from_millis(200))?;
            let said = goes_in_as_it_is(test, 1)?;
            Ok(format!("{said}; forms asked for: {}", os::asked()))
        });
        self.check("Windows swallows the keys", 60, |test| {
            ensure(os::refuse_input(true), "the test couldn't block the keys")?;
            let outcome = without_keys(test, "(no text)");
            os::refuse_input(false);
            outcome
        });
        self.check("the keys can't be sent", 60, |test| {
            NO_KEYS.store(true, Ordering::SeqCst);
            let outcome = without_keys(test, OLD_CLIPBOARD);
            NO_KEYS.store(false, Ordering::SeqCst);
            outcome
        });
    }
}

/// The doctor is told that nothing went in, and the clipboard holds `left`.
fn without_keys(test: &Arc<Test>, left: &str) -> Outcome {
    Program::Classic.prepare(test, late(0))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    let told = wait(12_000, || notice(test));
    let took = start.elapsed();
    sleep(Duration::from_millis(1500));
    let (holds, now) = (Program::Classic.text(test), clipboard());
    let detail = format!(
        "notice {told:?} after {}; the box holds {holds:?}; the clipboard {now:?}; log {:?}",
        ms(took),
        logged(test, from)
    );
    let right = told.is_some_and(|(code, _)| code == NoticeCode::PasteFailed)
        && holds.as_deref() == Some("")
        && now == left;
    if right {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// A page that never shows the text in its box, such as an editor that draws it
/// itself. The old text comes back all the same, and nobody says that it failed.
fn hides(test: &Arc<Test>, program: &Program) -> Outcome {
    let hides = Late {
        hides: true,
        ..Default::default()
    };
    notices::clear(&test.app, NoticeSource::Dictation);
    program.prepare(test, hides)?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    clipboard_done(test, from, 1)?;
    let detail = format!(
        "done after {}; {}; the clipboard holds {:?}; notice {:?}",
        ms(start.elapsed()),
        seen(test, from),
        clipboard(),
        notice(test)
    );
    if clipboard() == OLD_CLIPBOARD && notice(test).is_none() {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// What happens when nothing on the page takes the text.
fn nowhere(test: &Arc<Test>, program: &Program) -> Outcome {
    notices::clear(&test.app, NoticeSource::Dictation);
    program.prepare(test, late(0))?;
    if let Program::Browser { pages, .. } = program {
        lock(&pages.plan).1.nowhere = true;
    }
    sleep(Duration::from_millis(400));
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    clipboard_done(test, from, 1)?;
    Ok(format!(
        "done after {}; {}; the clipboard holds {:?}; notice {:?}",
        ms(start.elapsed()),
        seen(test, from),
        clipboard(),
        notice(test)
    ))
}

/// Every processor is kept busy twice over, as on a weak clinic PC.
fn on_a_busy_pc(test: &Arc<Test>, program: &Program) -> Outcome {
    let stop = Arc::new(AtomicBool::new(false));
    let threads = 2 * std::thread::available_parallelism().map_or(4, |n| n.get());
    for _ in 0..threads {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::hint::spin_loop();
            }
        });
    }
    let mut right = Vec::new();
    let mut wrong = Vec::new();
    for before in [0, 0, 0, 0, 0, 0, 300, 300, 800, 800, 1500, 1500, 3000] {
        notices::clear(&test.app, NoticeSource::Dictation);
        match goes_in(test, program, late(before)) {
            Ok(said) => right.push((before, said)),
            Err(said) => wrong.push((before, said)),
        }
    }
    stop.store(true, Ordering::Relaxed);
    let detail = format!(
        "{} right, {} wrong {wrong:?}; for example {:?}",
        right.len(),
        wrong.len(),
        right.last()
    );
    if wrong.is_empty() {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// The doctor goes on typing half a second after the text went in.
fn types_on(test: &Arc<Test>, program: &Program) -> Outcome {
    notices::clear(&test.app, NoticeSource::Dictation);
    program.prepare(test, late(0))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    program.gets(test, 12_000).ok_or("NOTHING went in")?;
    sleep(Duration::from_millis(500));
    for down in [true, false] {
        os::key(os::V, down);
    }
    clipboard_done(test, from, 1)?;
    let done = start.elapsed();
    let holds = program.text(test).unwrap_or_default();
    let detail = format!(
        "the box holds {holds:?}; done after {}; {}; the clipboard holds {:?}",
        ms(done),
        seen(test, from),
        clipboard()
    );
    let right = holds == format!("{DICTATED} v") && clipboard() == OLD_CLIPBOARD;
    if right && done < Duration::from_secs(3) {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// The dictation goes in and the old text comes back, from how things are now.
fn goes_in_as_it_is(test: &Arc<Test>, times: usize) -> Outcome {
    let from = test.log_lines(LOG).len();
    let start = Instant::now();
    paste(test, DICTATED);
    let (_, took) = Program::Classic
        .gets(test, 12_000)
        .ok_or_else(|| format!("NOTHING went in; log {:?}", logged(test, from)))?;
    clipboard_done(test, from, times)?;
    let done = start.elapsed();
    let holds = Program::Classic.text(test).unwrap_or_default();
    let now = clipboard();
    ensure(
        holds.trim_end() == DICTATED && now == OLD_CLIPBOARD,
        format!(
            "{} went in; the clipboard holds {now:?}; log {:?}",
            name(&holds),
            logged(test, from)
        ),
    )?;
    Ok(format!("in after {}, done after {}", ms(took), ms(done)))
}

/// The dictation goes in; the caller looks at the clipboard.
fn kept(test: &Arc<Test>) -> Outcome {
    Program::Classic.prepare(test, late(0))?;
    let from = test.log_lines(LOG).len();
    paste(test, DICTATED);
    let (_, took) = Program::Classic
        .gets(test, 12_000)
        .ok_or("NOTHING went in")?;
    clipboard_done(test, from, 1)?;
    let holds = Program::Classic.text(test).unwrap_or_default();
    ensure(
        holds.trim_end() == DICTATED,
        format!("{} went in", name(&holds)),
    )?;
    Ok(format!("in after {}", ms(took)))
}

/// Waits for the card that says that the text didn't go in, and for nothing to
/// be left to go in late.
fn told(test: &Arc<Test>, start: Instant) -> Outcome {
    wait(12_000, || {
        (notice(test) == Some(NoticeCode::PasteFailed)).then_some(())
    })
    .ok_or_else(|| format!("nobody said so; notice {:?}", notice(test)))?;
    let after = start.elapsed();
    wait(5000, || os::visible_window(CARD_TITLE)).ok_or("there is no card")?;
    sleep(Duration::from_millis(700));
    let says = test.ask_card("document.body.innerText")?;
    let now = clipboard();
    ensure(now == "(no text)", format!("the clipboard holds {now:?}"))?;
    Ok(format!("told after {}: {says}", ms(after)))
}

/// Paste Again on the card puts it in, once.
fn again(test: &Arc<Test>) -> Outcome {
    let from = test.log_lines(LOG).len();
    card::press_card_button(test.app.clone(), CardButton::PasteAgain);
    let (_, took) = Program::Classic
        .gets(test, 12_000)
        .ok_or("Paste Again put nothing in")?;
    clipboard_done(test, from, 1)?;
    let holds = Program::Classic.text(test).unwrap_or_default();
    ensure(
        holds.trim_end() == DICTATED,
        format!("Paste Again: {} went in", name(&holds)),
    )?;
    ensure(notice(test).is_none(), "it still says that it didn't go in")?;
    Ok(format!("Paste Again put it in after {}", ms(took)))
}

/// Nothing is waiting for text, as when the cursor isn't in a text box.
fn nothing_takes_it(test: &Arc<Test>) -> Outcome {
    Program::Classic.prepare(test, late(0))?;
    plan_box(test, "swallow")?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let start = Instant::now();
    paste(test, DICTATED);
    let told = told(test, start)?;
    test.shot("41-not-in");
    test.box_holds("")?;
    plan_box(test, "0")?;
    Ok(format!("{told}; {}", again(test)?))
}

/// It gets to the keys only after the app has given up on it.
fn hangs(test: &Arc<Test>) -> Outcome {
    Program::Classic.prepare(test, late(10_000))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let start = Instant::now();
    paste(test, DICTATED);
    let told = told(test, start)?;
    test.info("while it hangs", os::describe(os::foreground()));
    sleep(Duration::from_millis(12_500).saturating_sub(start.elapsed()));
    let holds = Program::Classic.text(test);
    ensure(
        holds.as_deref() == Some(""),
        format!("once it was free again, the box holds {holds:?}"),
    )?;
    plan_box(test, "0")?;
    test.info("once it is free", os::describe(os::foreground()));
    Ok(format!(
        "{told}; nothing went in once it was free; {}",
        again(test)?
    ))
}

/// The second dictation is ready `apart` milliseconds after the first.
fn two_in(test: &Arc<Test>, program: &Program, late: Late, apart: u64) -> Outcome {
    notices::clear(&test.app, NoticeSource::Dictation);
    program.prepare(test, late)?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    paste(test, DICTATED);
    sleep(Duration::from_millis(apart));
    paste(test, SECOND);
    both(test, program, from)
}

fn two_in_a_row(test: &Arc<Test>) -> Outcome {
    Program::Classic.prepare(test, late(0))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    paste(test, DICTATED);
    Program::Classic
        .gets(test, 12_000)
        .ok_or("NOTHING went in")?;
    sleep(Duration::from_millis(100));
    paste(test, SECOND);
    both(test, &Program::Classic, from)
}

/// Both dictations are there, once each and in order, and the old text is back.
fn both(test: &Arc<Test>, program: &Program, from: usize) -> Outcome {
    let start = Instant::now();
    let expected = format!("{DICTATED} {SECOND} ");
    wait(12_000, || {
        program
            .text(test)
            .filter(|text| text.len() >= expected.len())
    });
    // The old text comes back a second after the second one was read.
    sleep(Duration::from_millis(2500));
    let holds = program.text(test).unwrap_or_default();
    let now = clipboard();
    let detail = format!(
        "the box holds {holds:?}, the clipboard {now:?}, after {}; log {:?}",
        ms(start.elapsed()),
        logged(test, from)
    );
    if holds == expected && now == OLD_CLIPBOARD {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// What the doctor copies while the text waits is never replaced.
fn copied_meanwhile(test: &Arc<Test>) -> Outcome {
    const COPIED: &str = "copied meanwhile";
    Program::Classic.prepare(test, late(3000))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    paste(test, DICTATED);
    sleep(Duration::from_millis(1000));
    os::write_clipboard(COPIED)?;
    clipboard_done(test, from, 1)?;
    sleep(Duration::from_millis(3500));
    let now = clipboard();
    let detail = format!(
        "the clipboard holds {now:?}; the box {:?}; notice {:?}; log {:?}",
        Program::Classic.text(test),
        notice(test),
        logged(test, from)
    );
    if now == COPIED && notice(test) == Some(NoticeCode::PasteFailed) {
        Ok(detail)
    } else {
        Err(detail)
    }
}

/// Kept out of clipboard history and cloud sync, but not hidden from Remote
/// Desktop and Citrix; both the dictation and the text that goes back.
fn markers(test: &Arc<Test>) -> Outcome {
    Program::Classic.prepare(test, late(0))?;
    os::write_clipboard(OLD_CLIPBOARD)?;
    let from = test.log_lines(LOG).len();
    paste(test, DICTATED);
    Program::Classic
        .gets(test, 12_000)
        .ok_or("NOTHING went in")?;
    let with_dictation = os::clipboard_formats()?;
    clipboard_done(test, from, 1)?;
    let after = os::clipboard_formats()?;
    let marked = |formats: &[String]| {
        let has = |name: &str| formats.iter().any(|format| format == name);
        has("CanIncludeInClipboardHistory=Some(0)")
            && has("CanUploadToCloudClipboard=Some(0)")
            && has("#13")
            && !formats.iter().any(|format| format.starts_with("Exclude"))
    };
    let detail = format!("with the dictation {with_dictation:?}; afterwards {after:?}");
    if marked(&with_dictation) && marked(&after) {
        Ok(detail)
    } else {
        Err(detail)
    }
}
