//! Aesplin: stands in for `handy_keys::HotkeyManager` on a Mac, so that some
//! shortcuts are kept from the app in front and others aren't.
//!
//! - One with a key, such as Option + Shift + V, is kept from it. It would type
//!   a "◊" there.
//! - One of modifier keys alone, such as Control + Command, is not. `handy_keys`
//!   would hide only the key pressed last, so a double tap would look like the
//!   first one pressed twice: Control starts the Mac's own Dictation that way,
//!   and Command opens Siri.
//!
//! `handy_keys` does the same for all of its shortcuts, so there are two of it.

use handy_keys::{Hotkey, HotkeyState, Result};

pub struct HotkeyManager {
    kept: handy_keys::HotkeyManager,
    passed_on: handy_keys::HotkeyManager,
}

/// Which of the two has it, and its number there.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyId {
    passed_on: bool,
    number: handy_keys::HotkeyId,
}

pub struct HotkeyEvent {
    pub id: HotkeyId,
    pub state: HotkeyState,
}

impl HotkeyManager {
    pub fn new_with_blocking() -> Result<Self> {
        Ok(Self {
            kept: handy_keys::HotkeyManager::new_with_blocking()?,
            passed_on: handy_keys::HotkeyManager::new()?,
        })
    }

    fn which(&self, passed_on: bool) -> &handy_keys::HotkeyManager {
        if passed_on {
            &self.passed_on
        } else {
            &self.kept
        }
    }

    pub fn register(&self, hotkey: Hotkey) -> Result<HotkeyId> {
        let passed_on = hotkey.key.is_none();
        let number = self.which(passed_on).register(hotkey)?;
        Ok(HotkeyId { passed_on, number })
    }

    pub fn unregister(&self, id: HotkeyId) -> Result<()> {
        self.which(id.passed_on).unregister(id.number)
    }

    pub fn try_recv(&self) -> Option<HotkeyEvent> {
        [true, false].into_iter().find_map(|passed_on| {
            let event = self.which(passed_on).try_recv()?;
            let id = HotkeyId {
                passed_on,
                number: event.id,
            };
            Some(HotkeyEvent {
                id,
                state: event.state,
            })
        })
    }
}
