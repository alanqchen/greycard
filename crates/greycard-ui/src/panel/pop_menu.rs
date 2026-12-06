//! The menus drawn in the window (§830): `kit/menu.slint` holds them,
//! the keys included. Here is the one thing Slint leaves to Rust: a
//! pick shuts the menus before it does what it does, so a sheet it
//! opens keeps the keys (Slint gives a closing popup's keys back to
//! what had them when it opened), and shuts the menus alone, not a
//! popover a menu is in. The shut menus are kept until the event is
//! done, so the row whose pick is running, one a `for` made among
//! them, is still there to run it.

use std::cell::RefCell;

use slint::ComponentHandle;
use slint::private_unstable_api::re_exports::{ItemTreeRc, WindowInner, WindowKind};

use crate::{App, MenuState};

thread_local! {
    /// How many popups stood under each open menu as it opened, the
    /// first the root menu's.
    static UNDER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The menus just shut, held to the loop's next turn.
    static KEPT: RefCell<Vec<ItemTreeRc>> = const { RefCell::new(Vec::new()) };
}

/// The window's popups but its tooltips, bottom first: their ids.
fn popups(app: &App) -> Vec<std::num::NonZeroU32> {
    WindowInner::from_pub(app.window())
        .active_popups()
        .iter()
        .filter(|p| !matches!(p.window_kind, WindowKind::ToolTip))
        .map(|p| p.popup_id)
        .collect()
}

/// A menu about to open over the popups up now: menus noted before
/// that have shut since (a click outside shuts them unseen) let go.
fn opening(app: &App) {
    let up = popups(app).len();
    UNDER.with_borrow_mut(|under| {
        under.retain(|&n| n < up);
        under.push(up);
    });
}

/// The menus shut, top first, down to the popups under the first.
fn shut_now(app: &App) {
    let Some(floor) = UNDER.with_borrow_mut(|under| {
        let floor = under.first().copied();
        under.clear();
        floor
    }) else {
        return;
    };
    let window = WindowInner::from_pub(app.window());
    let shut: Vec<(std::num::NonZeroU32, ItemTreeRc)> = window
        .active_popups()
        .iter()
        .filter(|p| !matches!(p.window_kind, WindowKind::ToolTip))
        .skip(floor)
        .map(|p| (p.popup_id, p.component.clone()))
        .collect();
    for (id, _) in shut.iter().rev() {
        window.close_popup(*id);
    }
    KEPT.with_borrow_mut(|kept| kept.extend(shut.into_iter().map(|(_, c)| c)));
    slint::Timer::single_shot(std::time::Duration::ZERO, || {
        KEPT.with_borrow_mut(Vec::clear);
    });
}

pub(crate) fn install(app: &App) {
    let menus = app.global::<MenuState>();
    let weak = app.as_weak();
    menus.on_opening(move || {
        if let Some(app) = weak.upgrade() {
            opening(&app);
        }
    });
    let weak = app.as_weak();
    menus.on_shut_now(move || {
        if let Some(app) = weak.upgrade() {
            shut_now(&app);
        }
    });
}

#[cfg(test)]
mod tests;
