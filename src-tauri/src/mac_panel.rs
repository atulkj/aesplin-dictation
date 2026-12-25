//! Aesplin: makes the floating microphone and its card windows that never take
//! the keyboard on a Mac. A click on one doesn't bring Aesplin to the front, so
//! the text still goes to the app being typed in. They stay above other
//! windows, on every desktop and over full-screen apps.

use log::warn;
use objc2::sel;
use tauri::{Manager, WebviewWindow};
use tauri_nspanel::{
    tauri_panel, CollectionBehavior, ManagerExt, PanelLevel, StyleMask, WebviewWindowExt,
};

tauri_panel! {
    panel!(QuietPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

/// Called once, when the window has been built. Returns at once.
pub fn never_take_the_keyboard(window: &WebviewWindow) {
    let panel_of = window.clone();
    let _ = window.run_on_main_thread(move || match panel_of.to_panel::<QuietPanel>() {
        Ok(panel) => {
            let style = StyleMask::empty().borderless().nonactivating_panel();
            panel.set_style_mask(style.into());
            // On a window that exists already, macOS draws that style but still
            // brings Aesplin to the front at a click unless it is told this too.
            let prevents = sel!(_setPreventsActivation:);
            if panel.as_panel().respondsToSelector(prevents) {
                // SAFETY: it takes one yes or no, and this is the main thread.
                let _: () = unsafe { msg_send![panel.as_panel(), _setPreventsActivation: true] };
            } else {
                warn!(
                    "A click on {} may bring Aesplin to the front",
                    panel_of.label()
                );
            }
            panel.set_level(PanelLevel::Status.value());
            panel.set_hides_on_deactivate(false);
            panel.set_collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary()
                    .stationary()
                    .ignores_cycle()
                    .into(),
            );
        }
        Err(e) => warn!("Could not make {} a panel: {e}", panel_of.label()),
    });
}

/// Shows the window without bringing Aesplin to the front.
pub fn show(window: &WebviewWindow) {
    let panel_of = window.clone();
    let _ = window.run_on_main_thread(move || {
        if let Ok(panel) = panel_of.app_handle().get_webview_panel(panel_of.label()) {
            panel.show();
        }
    });
}
