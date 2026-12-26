//! Paste Method: the choices of Settings → Putting text into other apps, in the
//! menu of the tray icon and the floating microphone.
//!
//! - It offers the same methods, in the same order, as `PASTE_METHODS` in
//!   `src/aesplin/strings.ts`, and is in the idle menu only.
//! - Either place shows a choice made in the other at once.
//! - Choosing one gives the app being typed in its cursor back.

use log::{error, info};
use tauri::menu::{CheckMenuItem, Submenu};
use tauri::AppHandle;

use crate::settings::PasteMethod;
use crate::tray_i18n::TrayStrings;
use crate::{paste_last, shortcut, tray};

/// The start of the menu items' ids. The rest is the method's saved name.
pub const ID_PREFIX: &str = "paste_method:";

/// Each method, its saved name and its label. A Mac's apps don't know
/// Shift+Insert.
const METHODS: &[(PasteMethod, &str, &str)] = &[
    #[cfg(target_os = "macos")]
    (PasteMethod::CtrlV, "ctrl_v", "Command-V"),
    #[cfg(not(target_os = "macos"))]
    (PasteMethod::CtrlV, "ctrl_v", "Ctrl+V"),
    #[cfg(not(target_os = "macos"))]
    (PasteMethod::ShiftInsert, "shift_insert", "Shift+Insert"),
    (PasteMethod::Direct, "direct", "Direct"),
];

/// "Paste Method (Ctrl+V)", so the one in use shows without opening it.
fn title(strings: &TrayStrings, selected: PasteMethod) -> String {
    match METHODS.iter().find(|(method, ..)| *method == selected) {
        Some((_, _, label)) => format!("{} ({label})", strings.paste_method),
        None => strings.paste_method.clone(),
    }
}

pub fn submenu(
    app: &AppHandle,
    strings: &TrayStrings,
    selected: PasteMethod,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let submenu = Submenu::with_id(app, "paste_method_submenu", title(strings, selected), true)?;
    for (method, name, label) in METHODS {
        submenu.append(&CheckMenuItem::with_id(
            app,
            format!("{ID_PREFIX}{name}"),
            label,
            true,
            *method == selected,
            None::<&str>,
        )?)?;
    }
    Ok(submenu)
}

/// A click on the item for the method saved as `name`.
pub fn choose(app: &AppHandle, name: &str) {
    match shortcut::change_paste_method_setting(app.clone(), name.to_string()) {
        Ok(()) => info!("Paste method changed to {name} from the menu."),
        Err(e) => error!("Failed to change the paste method from the menu: {e}"),
    }
    tray::rebuild_tray_menu(app);
    let app = app.clone();
    std::thread::spawn(move || paste_last::leave_menu(&app));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_the_saved_ones() {
        for (method, name, _) in METHODS {
            assert_eq!(serde_json::to_value(method).unwrap(), *name);
        }
    }

    #[test]
    fn offers_what_settings_offers_in_the_same_order() {
        let names: Vec<_> = METHODS.iter().map(|(_, name, _)| *name).collect();
        let strings = include_str!("../../src/aesplin/strings.ts");
        let list = strings
            .split("export const PASTE_METHODS = (")
            .nth(1)
            .and_then(|rest| rest.split(['[', ']']).nth(1))
            .unwrap();
        let settings: Vec<_> = list
            .split(',')
            .map(|name| name.trim().trim_matches('"'))
            .filter(|name| !(cfg!(target_os = "macos") && *name == "shift_insert"))
            .collect();
        assert_eq!(names, settings);
    }

    #[test]
    fn the_title_says_which_is_in_use() {
        let strings = crate::tray_i18n::get_tray_translations(Some("en".into()));
        assert_eq!(
            title(&strings, PasteMethod::Direct),
            "Paste Method (Direct)"
        );
        // Handy's others aren't offered.
        assert_eq!(title(&strings, PasteMethod::None), "Paste Method");
    }
}
