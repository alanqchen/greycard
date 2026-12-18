//! Toggle visibility of the in-window menu bar on Linux (View › Menu bar and
//! Ctrl+M), persisting the preference across runs. No-op on macOS and Windows,
//! where the OS owns the menu bar.

use std::rc::Rc;

use slint::ComponentHandle;

use crate::{App, Shared};

/// True on platforms where Slint draws the menu bar inside the window.
pub(crate) const DRAWN: bool = cfg!(not(any(target_os = "macos", windows)));

/// Wire View › Menu bar, Ctrl+M, and the Settings switch to persist `menu_bar_hidden`.
/// Startup applies the saved value via [`show_kept`].
pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    app.set_menu_bar_hideable(DRAWN);
    let (app_weak, state) = (app.as_weak(), state.clone());
    app.on_menu_bar_changed(move || {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        let hidden = !app.get_menu_bar_shown();
        crate::panel::prefs::keep(&state.borrow(), |s| s.menu_bar_hidden = hidden);
    });
}

/// Apply the persisted menu-bar visibility at startup.
pub(crate) fn show_kept(app: &App, hidden: bool) {
    app.set_menu_bar_shown(!(DRAWN && hidden));
}

#[cfg(test)]
mod tests {
    use i_slint_backend_testing::ElementHandle;
    use slint::platform::PointerEventButton;

    use super::{DRAWN, show_kept};
    use crate::testing::{folder, press_ctrl, state_for, window};

    /// The middles of the drawn Texts reading `words`, top first, each in
    /// its own popup's places.
    fn drawn(app: &crate::App, words: &str) -> Vec<(f32, f32)> {
        slint::platform::update_timers_and_animations();
        let mut found: Vec<_> = ElementHandle::find_by_element_type_name(app, "Text")
            .filter(|e| e.accessible_label().is_some_and(|l| l == words))
            .filter(|e| e.size().width > 0.0)
            .map(|e| {
                let (at, size) = (e.absolute_position(), e.size());
                (at.x + size.width / 2.0, at.y + size.height / 2.0)
            })
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found
    }

    /// Open the drawn bar's menu `title`.
    fn open_menu(app: &crate::App, title: &str) {
        let e = ElementHandle::find_by_element_type_name(app, "Text")
            .find(|e| e.accessible_label().is_some_and(|l| l == title) && e.size().width > 0.0)
            .unwrap_or_else(|| panic!("no {title:?} in the bar"));
        e.mock_single_click(PointerEventButton::Left);
        slint::platform::update_timers_and_animations();
    }

    /// Whether the open menu shows a check beside its item `title`.
    fn checked_in_menu(app: &crate::App, title: &str) -> bool {
        let (_, y) = drawn(app, title)[0];
        drawn(app, "\u{2713}")
            .iter()
            .any(|&(_, cy)| (cy - y).abs() < 4.0)
    }

    #[test]
    fn ctrl_m_hides_the_drawn_menu_bar_and_brings_it_back() {
        let app = window(2);
        let (_state, _worker) = state_for(&app, Vec::new());
        app.set_menu_bar_hideable(true);
        assert!(app.get_menu_bar_shown());
        press_ctrl(&app, "m");
        assert!(!app.get_menu_bar_shown());
        press_ctrl(&app, "m");
        assert!(app.get_menu_bar_shown());
    }

    #[test]
    fn ctrl_m_does_nothing_where_the_bar_is_the_systems() {
        let app = window(2);
        let (_state, _worker) = state_for(&app, Vec::new());
        app.set_menu_bar_hideable(false);
        press_ctrl(&app, "m");
        assert!(app.get_menu_bar_shown());
    }

    #[test]
    fn ctrl_m_does_nothing_under_a_sheet() {
        let app = window(2);
        let (_state, _worker) = state_for(&app, Vec::new());
        app.set_menu_bar_hideable(true);
        app.set_settings_open(true);
        press_ctrl(&app, "m");
        assert!(app.get_menu_bar_shown());
    }

    #[test]
    fn a_hidden_bar_leaves_the_other_chords_working() {
        let app = window(6);
        let (_state, _worker) = state_for(&app, folder(6));
        // The bar drawn, as on Linux, so hiding it is a change.
        app.set_menu_bar_drawn(true);
        app.set_menu_bar_hideable(true);
        app.invoke_select(1);
        assert!(!drawn(&app, &crate::tr!("View")).is_empty());
        press_ctrl(&app, "m");
        assert!(!app.get_menu_bar_shown());
        assert!(drawn(&app, &crate::tr!("View")).is_empty());
        press_ctrl(&app, "a");
        assert_eq!(app.get_set_count(), 6);
    }

    #[test]
    fn the_kept_choice_hides_the_bar_only_where_it_is_drawn() {
        let app = window(2);
        show_kept(&app, true);
        assert_eq!(app.get_menu_bar_shown(), !DRAWN);
        show_kept(&app, false);
        assert!(app.get_menu_bar_shown());
    }

    /// The menu runs Ctrl+M through the item, and Slint then sets the
    /// item's `checked` itself. The check still follows a change made
    /// another way after that.
    #[test]
    fn the_menu_bar_items_check_follows_a_change_made_elsewhere() {
        let app = window(2);
        let (_state, _worker) = state_for(&app, Vec::new());
        app.set_menu_bar_drawn(true);
        app.set_menu_bar_hideable(true);
        press_ctrl(&app, "m");
        assert!(!app.get_menu_bar_shown());
        app.set_menu_bar_shown(true);
        open_menu(&app, &crate::tr!("View"));
        assert!(checked_in_menu(&app, &crate::tr!("Menu bar")));
    }
}
