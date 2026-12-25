//! Aesplin: the dot beside the text cursor on a Mac. `cursor_dot` has its rules,
//! colours and place.
//!
//! - Every app is asked where its cursor is through Accessibility, since macOS
//!   keeps no record of its own. An app is left alone for four times as long as
//!   its last answer took, so following the cursor never slows it down.
//! - The second answer that is `TOO_SLOW` is the last one asked for in that
//!   dictation. An app that was only just opened is always slow to begin with.
//! - One thread asks, so an app that hangs holds up nothing else. The dot's
//!   window belongs to the main thread, as every window on a Mac does.

use std::cell::OnceCell;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use log::debug;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSPanel, NSStatusWindowLevel, NSTitlePosition,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGDisplayBounds, CGEventSource, CGEventSourceStateID, CGEventType, CGGetDisplaysWithPoint,
    CGMainDisplayID,
};
use objc2_foundation::NSString;
use tauri::AppHandle;

use crate::cursor_dot::{
    colour, place, Rect, Spot, FOLLOW_EVERY, LETTING_GO, RING, SIZE, TOO_SLOW,
};
use crate::mic_light::Light;

/// Mac screen positions are in points, which are the same size at any scaling.
const DPI: u32 = 96;

enum Msg {
    State(Light),
    Off,
}

/// The dot's thread, while the switch is on. Locked only to send to it.
static DOT: Mutex<Option<Sender<Msg>>> = Mutex::new(None);

fn dot() -> MutexGuard<'static, Option<Sender<Msg>>> {
    DOT.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn show(state: Light) {
    if let Some(dot) = dot().as_ref() {
        let _ = dot.send(Msg::State(state));
    }
}

pub fn switch(app: &AppHandle, on: bool) {
    let mut dot = dot();
    if on == dot.is_some() {
        return;
    }
    if let Some(running) = dot.take() {
        let _ = running.send(Msg::Off);
        return;
    }
    let (sender, messages) = mpsc::channel();
    let app = app.clone();
    match std::thread::Builder::new()
        .name("cursor-dot".into())
        .spawn(move || run(&app, messages))
    {
        Ok(_) => *dot = Some(sender),
        Err(e) => debug!("Couldn't start the cursor dot: {e}"),
    }
}

fn run(app: &AppHandle, messages: Receiver<Msg>) {
    let mut state = Light::Ready;
    let mut stopped = Instant::now();
    let mut slow_answers = 0;
    let mut pause = FOLLOW_EVERY;
    let mut spot = None;
    let mut shown = None;
    loop {
        let message = if state == Light::Ready {
            messages.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            messages.recv_timeout(pause)
        };
        let mut off = false;
        match message {
            Ok(Msg::State(new)) => {
                if new == Light::GettingReady {
                    slow_answers = 0;
                }
                stopped = Instant::now();
                state = new;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Msg::Off) | Err(RecvTimeoutError::Disconnected) => {
                state = Light::Ready;
                off = true;
            }
        }
        pause = FOLLOW_EVERY;
        match state {
            Light::Ready => spot = None,
            // Nothing is asked, so after a click or a key the last answer may
            // be another field.
            Light::Writing => {
                if used_since(stopped + LETTING_GO) {
                    spot = None;
                }
            }
            _ => {
                let asked = Instant::now();
                spot = if slow_answers < 2 { find() } else { None };
                let took = asked.elapsed();
                pause = pause.max(took * 4);
                if took >= TOO_SLOW {
                    debug!("The app in front took {took:?} to say where its cursor is");
                    slow_answers += 1;
                }
            }
        }
        let dot = spot.zip(colour(state));
        if dot != shown {
            shown = dot;
            let _ = app.run_on_main_thread(move || draw(dot));
        }
        if off {
            return;
        }
    }
}

/// Whether a key or the mouse was used after `moment`.
fn used_since(moment: Instant) -> bool {
    const ANY_INPUT: CGEventType = CGEventType(u32::MAX);
    let last = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        ANY_INPUT,
    );
    moment.elapsed().as_secs_f64() > last
}

/// Where the dot goes now.
fn find() -> Option<Spot> {
    let (caret, window) = crate::mac_ax::cursor()?;
    let mut screen = CGMainDisplayID();
    // SAFETY: it fills in at most one screen, and nothing if there is none.
    unsafe { CGGetDisplaysWithPoint(caret.origin, 1, &mut screen, std::ptr::null_mut()) };
    let screen = CGDisplayBounds(screen);
    place(caret.into(), window.into(), screen.into(), DPI)
}

impl From<CGRect> for Rect {
    fn from(r: CGRect) -> Self {
        Rect {
            left: r.origin.x.round() as i32,
            top: r.origin.y.round() as i32,
            right: (r.origin.x + r.size.width).round() as i32,
            bottom: (r.origin.y + r.size.height).round() as i32,
        }
    }
}

thread_local! {
    /// The dot's window and the circle in it, made the first time it is shown.
    static WINDOW: OnceCell<(Retained<NSPanel>, Retained<NSBox>)> = const { OnceCell::new() };
}

/// Shows, moves or hides the dot. On the main thread only.
fn draw(dot: Option<(Spot, [u8; 3])>) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    WINDOW.with(|window| {
        let Some((spot, colour)) = dot else {
            if let Some((panel, _)) = window.get() {
                panel.orderOut(None);
            }
            return;
        };
        let (panel, circle) = window.get_or_init(|| make(main_thread));
        let [red, green, blue] = colour.map(|part| f64::from(part) / 255.0);
        circle.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
            red, green, blue, 1.0,
        ));
        // Windows are placed by their bottom left, from the bottom of the main
        // screen.
        let bottom = CGDisplayBounds(CGMainDisplayID()).size.height;
        let size = f64::from(spot.size);
        let corner = CGPoint::new(spot.x.into(), bottom - f64::from(spot.y) - size);
        panel.setFrame_display(CGRect::new(corner, CGSize::new(size, size)), true);
        panel.orderFrontRegardless();
    });
}

/// A window above everything, on every desktop, that clicks go through and
/// that never takes the keyboard.
fn make(main_thread: MainThreadMarker) -> (Retained<NSPanel>, Retained<NSBox>) {
    let size = f64::from(SIZE);
    let frame = CGRect::new(CGPoint::ZERO, CGSize::new(size, size));
    let circle = NSBox::initWithFrame(NSBox::alloc(main_thread), frame);
    circle.setBoxType(NSBoxType::Custom);
    circle.setTitlePosition(NSTitlePosition::NoTitle);
    circle.setCornerRadius(size / 2.0);
    circle.setBorderWidth(RING.into());
    circle.setBorderColor(&NSColor::whiteColor());

    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(main_thread),
        frame,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    panel.setTitle(&NSString::from_str("Aesplin Dictation cursor dot"));
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setIgnoresMouseEvents(true);
    panel.setHidesOnDeactivate(false);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(false);
    panel.setContentView(Some(&circle));
    (panel, circle)
}
