//! Aesplin: stands in for `handy_keys::HotkeyManager` on a Mac.
//!
//! - A shortcut with a key, such as Option + Shift + V, goes to `handy_keys`,
//!   which keeps it from the app in front. It would type a "◊" there.
//! - One of modifier keys alone, such as Control + Command, is heard here and
//!   still reaches that app. `handy_keys` would hide only the key pressed last,
//!   so a double tap would look like the first one pressed twice: Control starts
//!   the Mac's own Dictation that way, and Command opens Siri.
//! - `handy_keys` also takes the Command that Aesplin presses to paste for the
//!   doctor's. That would cut off a dictation begun while the last one goes in,
//!   so here the keys that Aesplin presses don't count.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};

use handy_keys::{Error, Hotkey, HotkeyState, Modifiers, Result};
use objc2_core_foundation::{kCFRunLoopCommonModes, CFMachPort, CFRetained, CFRunLoop};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
};

pub struct HotkeyManager {
    with_a_key: handy_keys::HotkeyManager,
    modifiers_alone: Arc<Mutex<Ear>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyId {
    WithAKey(handy_keys::HotkeyId),
    ModifiersAlone(Modifiers),
}

pub struct HotkeyEvent {
    pub id: HotkeyId,
    pub state: HotkeyState,
}

impl HotkeyManager {
    pub fn new_with_blocking() -> Result<Self> {
        Ok(Self {
            with_a_key: handy_keys::HotkeyManager::new_with_blocking()?,
            modifiers_alone: listen()?,
        })
    }

    pub fn register(&self, hotkey: Hotkey) -> Result<HotkeyId> {
        if hotkey.key.is_some() {
            return self.with_a_key.register(hotkey).map(HotkeyId::WithAKey);
        }
        let mut ear = lock(&self.modifiers_alone);
        if ear.shortcuts.contains_key(&hotkey.modifiers) {
            return Err(Error::HotkeyAlreadyRegistered(hotkey.to_string()));
        }
        ear.shortcuts.insert(hotkey.modifiers, false);
        Ok(HotkeyId::ModifiersAlone(hotkey.modifiers))
    }

    pub fn unregister(&self, id: HotkeyId) -> Result<()> {
        match id {
            HotkeyId::WithAKey(number) => self.with_a_key.unregister(number)?,
            HotkeyId::ModifiersAlone(keys) => {
                lock(&self.modifiers_alone).shortcuts.remove(&keys);
            }
        }
        Ok(())
    }

    pub fn try_recv(&self) -> Option<HotkeyEvent> {
        if let Some((keys, state)) = lock(&self.modifiers_alone).news.pop_front() {
            let id = HotkeyId::ModifiersAlone(keys);
            return Some(HotkeyEvent { id, state });
        }
        let event = self.with_a_key.try_recv()?;
        Some(HotkeyEvent {
            id: HotkeyId::WithAKey(event.id),
            state: event.state,
        })
    }
}

/// A modifier key.
struct Key {
    number: i64,
    name: Modifiers,
    /// What a Mac sets among the flags while it is down: the one for keys of its
    /// kind, and the one of its side.
    kind: u64,
    side: u64,
    /// The flags of both sides. Software that presses keys may set neither.
    sides: u64,
}

const fn key(number: i64, name: Modifiers, kind: u64, side: u64, sides: u64) -> Key {
    Key {
        number,
        name,
        kind,
        side,
        sides,
    }
}

const FN: u64 = 0x80_0000;
const KEYS: [Key; 9] = [
    key(55, Modifiers::CMD_LEFT, 0x10_0000, 0x8, 0x18),
    key(54, Modifiers::CMD_RIGHT, 0x10_0000, 0x10, 0x18),
    key(56, Modifiers::SHIFT_LEFT, 0x2_0000, 0x2, 0x6),
    key(60, Modifiers::SHIFT_RIGHT, 0x2_0000, 0x4, 0x6),
    key(59, Modifiers::CTRL_LEFT, 0x4_0000, 0x1, 0x2001),
    key(62, Modifiers::CTRL_RIGHT, 0x4_0000, 0x2000, 0x2001),
    key(58, Modifiers::OPT_LEFT, 0x8_0000, 0x20, 0x60),
    key(61, Modifiers::OPT_RIGHT, 0x8_0000, 0x40, 0x60),
    key(63, Modifiers::FN, FN, FN, FN),
];

struct Ear {
    /// The modifier keys that the doctor holds down, and those that Aesplin does.
    held: Modifiers,
    ours: Modifiers,
    /// Each shortcut, and whether it is pressed.
    shortcuts: HashMap<Modifiers, bool>,
    /// What they did that `try_recv` hasn't told yet.
    news: VecDeque<(Modifiers, HotkeyState)>,
}

impl Ear {
    fn new() -> Self {
        Self {
            held: Modifiers::empty(),
            ours: Modifiers::empty(),
            shortcuts: HashMap::new(),
            news: VecDeque::new(),
        }
    }

    /// The doctor's keys, from the `flags` that came as `moved` went down or up.
    fn hear(&mut self, moved: Modifiers, flags: u64) {
        let is_down = |key: &&Key| {
            if flags & key.kind == 0 || (flags & key.sides != 0 && flags & key.side == 0) {
                return false;
            }
            // The flags may be about the other side, or about Aesplin's own hold
            // of this key. It is then as it was, unless it is the one that moved.
            let may_be_another = flags & key.sides == 0 || self.ours.contains(key.name);
            !may_be_another || self.held.contains(key.name) != moved.contains(key.name)
        };
        self.held = KEYS.iter().filter(is_down).map(|key| key.name).collect();
        for (&shortcut, pressed) in &mut self.shortcuts {
            let kinds = [
                Modifiers::CMD,
                Modifiers::SHIFT,
                Modifiers::CTRL,
                Modifiers::OPT,
                Modifiers::FN,
            ];
            let is_pressed = if *pressed {
                // Until one of its own keys goes up.
                let own = kinds.into_iter().filter(|kind| shortcut.intersects(*kind));
                shortcut.matches(self.held & own.collect())
            } else {
                self.held.contains(moved) && shortcut.matches(self.held)
            };
            if is_pressed != *pressed {
                *pressed = is_pressed;
                let state = if is_pressed {
                    HotkeyState::Pressed
                } else {
                    HotkeyState::Released
                };
                self.news.push_back((shortcut, state));
            }
        }
    }
}

fn lock(ear: &Mutex<Ear>) -> MutexGuard<'_, Ear> {
    ear.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether macOS lets this process hear the keyboard. One that was running when
/// that was allowed may have to start again first.
pub fn may_listen() -> bool {
    let tap = tap(&Arc::new(Mutex::new(Ear::new())));
    tap.inspect(|tap| CFMachPort::invalidate(tap)).is_some()
}

/// Hears every modifier key for as long as Aesplin runs.
fn listen() -> Result<Arc<Mutex<Ear>>> {
    let ear = Arc::new(Mutex::new(Ear::new()));
    let (started, starts) = mpsc::channel();
    let heard = ear.clone();
    std::thread::spawn(move || {
        // macOS turns a tap off that answered too slowly, or whose app may no
        // longer type. The first gets another here, the second doesn't.
        while let Some(tap) = tap(&heard) {
            let flags = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
            lock(&heard).hear(Modifiers::empty(), flags.0);
            let _ = started.send(());
            CFRunLoop::run();
            CFMachPort::invalidate(&tap);
        }
    });
    starts.recv().map_err(|_| {
        Error::EventTapCreationFailed("macOS doesn't let Aesplin hear the keyboard".into())
    })?;
    Ok(ear)
}

/// Has macOS call `heard` on this thread's run loop. `None` if it won't.
fn tap(ear: &Arc<Mutex<Ear>>) -> Option<CFRetained<CFMachPort>> {
    let run_loop = CFRunLoop::current()?;
    // SAFETY: `heard` gets a pointer to an `Ear`. It is called on this thread
    // only, while `listen` waits for it, which doesn't let go of that `Ear`.
    unsafe {
        let tap = CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            // One that only listens would need another permission.
            CGEventTapOptions::Default,
            1 << CGEventType::FlagsChanged.0,
            Some(heard),
            Arc::as_ptr(ear) as *mut c_void,
        )?;
        let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0)?;
        run_loop.add_source(Some(&source), kCFRunLoopCommonModes);
        Some(tap)
    }
}

/// Called for every modifier key that goes down or up, and passes it on.
unsafe extern "C-unwind" fn heard(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    ear: *mut c_void,
) -> *mut CGEvent {
    if kind != CGEventType::FlagsChanged {
        // Turned off.
        if let Some(run_loop) = CFRunLoop::current() {
            run_loop.stop();
        }
        return event.as_ptr();
    }
    // SAFETY: macOS lends the event for this call, and see `tap` for the other.
    let (moved, ear) = unsafe { (event.as_ref(), &*(ear as *const Mutex<Ear>)) };
    let flags = CGEvent::flags(Some(moved)).0;
    let field = |field| CGEvent::integer_value_field(Some(moved), field);
    let number = field(CGEventField::KeyboardEventKeycode);
    let app = field(CGEventField::EventSourceUnixProcessID);
    if let Some(key) = KEYS.iter().find(|key| key.number == number) {
        let mut ear = lock(ear);
        if app == i64::from(std::process::id()) {
            ear.ours.set(key.name, flags & key.side != 0);
        } else {
            ear.hear(key.name, flags);
        }
    }
    event.as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ear(shortcuts: &[Modifiers]) -> Ear {
        Ear {
            shortcuts: shortcuts.iter().map(|&keys| (keys, false)).collect(),
            ..Ear::new()
        }
    }

    /// Plays keys that go down (+) and up (-), Aesplin's own marked with a star,
    /// and puts a [ where Control + Command was pressed and a ] where it was let
    /// go. `together` is a Mac that adds Aesplin's keys to the flags that come
    /// with the doctor's.
    fn play(keys: &str, together: bool) -> String {
        let mut ear = ear(&[Modifiers::CTRL | Modifiers::CMD]);
        let (mut doctors, mut ours) = (0, 0);
        let mut told = Vec::new();
        for word in keys.split_whitespace() {
            told.push(word);
            let number = match word.trim_matches(['*', '+', '-']) {
                "control" => 59,
                "command" => 55,
                "right-command" => 54,
                "shift" => 56,
                "option" => 58,
                other => panic!("no key {other}"),
            };
            let key = KEYS.iter().find(|key| key.number == number).unwrap();
            let by_aesplin = word.starts_with('*');
            let down = if by_aesplin { &mut ours } else { &mut doctors };
            if word.ends_with('+') {
                *down |= key.kind | key.side;
            } else {
                *down &= !(key.kind | key.side);
            }
            if by_aesplin {
                ear.ours.set(key.name, word.ends_with('+'));
            } else {
                ear.hear(key.name, if together { doctors | ours } else { doctors });
            }
            told.extend(ear.news.drain(..).map(|(_, state)| match state {
                HotkeyState::Pressed => "[",
                HotkeyState::Released => "]",
            }));
        }
        told.join(" ")
    }

    #[test]
    fn hears_modifier_keys_through_a_paste() {
        for expected in [
            "control+ command+ [ command- ] control-",
            "command+ control+ [ command- ] control-",
            "control+ right-command+ [ right-command- ] control-",
            // Held before Aesplin pastes, and until after.
            "control+ command+ [ *command+ *command- command- ] control-",
            "control+ right-command+ [ *command+ *command- right-command- ] control-",
            // Pressed while it does.
            "*command+ control+ command+ [ *command- command- ] control-",
            "control+ *command+ command+ [ *command- control- ] command-",
            // Let go while it does.
            "control+ command+ [ *command+ command- ] *command- control-",
            "control+ command+ [ *command+ control- ] *command- command-",
            // Aesplin's Command and the doctor's Control are not the shortcut.
            "*command+ control+ *command- control-",
            "control+ *command+ *command- control-",
            // Nor are its keys and a third.
            "control+ option+ command+ option- command- control-",
            // A third that comes later changes nothing.
            "control+ command+ [ shift+ shift- option+ command- ] option- control-",
            // Typing presses Shift.
            "shift+ *shift+ *shift- control+ shift- command+ [ *shift+ *shift- command- ] control-",
        ] {
            let keys = expected.replace("[ ", "").replace("] ", "");
            assert_eq!(play(&keys, false), expected);
            assert_eq!(play(&keys, true), expected, "with flags put together");
        }
    }

    #[test]
    fn puts_a_missed_release_right() {
        let shortcut = Modifiers::CTRL | Modifiers::CMD;
        let mut ear = ear(&[shortcut]);
        ear.hear(Modifiers::CTRL_LEFT, 0x4_0001);
        ear.hear(Modifiers::CMD_LEFT, 0x14_0009);
        // The next thing heard is Shift, with nothing else down.
        ear.hear(Modifiers::SHIFT_LEFT, 0x2_0002);
        ear.hear(Modifiers::SHIFT_LEFT, 0);
        // Pressed again it works the first time.
        ear.hear(Modifiers::CTRL_LEFT, 0x4_0001);
        ear.hear(Modifiers::CMD_LEFT, 0x14_0009);
        let expected = [
            HotkeyState::Pressed,
            HotkeyState::Released,
            HotkeyState::Pressed,
        ];
        assert_eq!(ear.news, expected.map(|state| (shortcut, state)));
    }

    #[test]
    fn believes_software_that_does_not_say_the_side() {
        let shortcut = Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT;
        let mut ear = ear(&[shortcut, Modifiers::CTRL_RIGHT | Modifiers::CMD]);
        ear.hear(Modifiers::CTRL_LEFT, 0x4_0000);
        ear.hear(Modifiers::CMD_LEFT, 0x14_0000);
        ear.hear(Modifiers::CMD_LEFT, 0x4_0000);
        ear.hear(Modifiers::CTRL_LEFT, 0);
        let expected = [HotkeyState::Pressed, HotkeyState::Released];
        assert_eq!(ear.news, expected.map(|state| (shortcut, state)));
    }
}
