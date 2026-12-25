//! Aesplin: tells a start at log-in from one by the doctor on a Mac, so that
//! Aesplin then waits in the menu bar, as it does at sign-in on Windows. There
//! it is started with `--start-hidden`, which a Mac's log-in items can't be
//! given. macOS says it in the event that it starts an app with.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};

/// `keyAEPropData`: what an app is started for.
const STARTED_FOR: u32 = u32::from_be_bytes(*b"prdt");
/// `keyAELaunchedAsLogInItem`.
const LOG_IN: u32 = u32::from_be_bytes(*b"lgit");

/// Only known while the app finishes launching, which is when `setup` runs.
pub fn started_at_log_in() -> bool {
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else {
        return false;
    };
    // SAFETY: it takes a code of four letters, and returns a part of the event
    // or nothing.
    let started_for: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![&event, paramDescriptorForKeyword: STARTED_FOR] };
    started_for.is_some_and(|it| it.enumCodeValue() == LOG_IN)
}
