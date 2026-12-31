//! A preset previewed under the pointer: resting on a row of the PRESETS
//! list shows the open photo with that preset applied, until the pointer
//! leaves.
//!
//! The preview is a click with nothing kept. The preset is fitted to the
//! photo by the click's own code (`sync::preset_over_open`), and the
//! edit it gives is drawn as a history row's is (`Develop::peek`): no
//! history step, no sidecar, and the panel keeps its own edit.
//!
//! Only a preset the viewport can draw whole is previewed. One that needs
//! the photo developed again, or a mask no model has made yet, shows
//! nothing rather than part of what a click gives ([`previewed`]).
//!
//! Entering a row and leaving the list both wait [`REST`], so moving from
//! row to row goes from one preset to the next without the photo's own
//! edit between them. Everything else ends the preview at once. The rows
//! put up again and the list going off the screen report it
//! ([`forget`]), and each draw ends a preview that no longer fits what it
//! was made from ([`settle`]).

use std::rc::Rc;

use greycard_edit::Edit;
use slint::ComponentHandle;

use crate::panel::edit::read_edit;
use crate::panel::history::{keep_view, put_view_back};
use crate::panel::look_preview::REST;
use crate::{App, STATE, Shared, State};

/// A preset's row in the list. A favorite is listed twice, so the row's
/// place tells the two apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    /// Its place in the list as shown.
    place: i32,
    /// The preset's place in `Develop::presets`.
    preset: i32,
}

/// The row under the pointer and the preview from it.
#[derive(Default)]
pub(crate) struct Hover {
    under: Option<Row>,
    rest: slint::Timer,
    preview: Option<Preview>,
}

/// What the preset in `Develop::peek` was applied to. A change of either
/// ends the preview.
struct Preview {
    frame: Option<usize>,
    panel: Edit,
}

/// The pointer came onto a preset's row (`on`) or left it. A leave
/// reported after the pointer reached another row is nothing.
fn hovered(st: &mut State, row: Row, on: bool) {
    let app_weak = st.window.app.clone();
    let hover = &mut st.develop.preset_hover;
    if on {
        hover.under = Some(row);
    } else if hover.under == Some(row) {
        hover.under = None;
    } else {
        return;
    }
    let Some(state) = STATE.with(|s| s.borrow().clone()) else {
        return;
    };
    hover
        .rest
        .start(slint::TimerMode::SingleShot, REST, move || {
            if let Some(app) = app_weak.upgrade() {
                rested(&mut state.borrow_mut(), &app);
            }
        });
}

/// The pointer has rested: the preset under it is shown, or the photo's
/// own edit where there is none to show.
fn rested(st: &mut State, app: &App) {
    let under = st.develop.preset_hover.under;
    let panel = read_edit(app, &st.develop.edit, st.develop.target);
    let Some(edit) = under.and_then(|row| previewed(st, app, row.preset, &panel)) else {
        end(st, app);
        return;
    };
    // A lens's squeeze moves the frame the view is on; any other preset
    // leaves the zoom and the place alone.
    if edit.geometry == panel.geometry {
        put_view_back(st);
    } else {
        keep_view(st);
    }
    st.develop.peek = Some(edit);
    st.develop.preset_hover.preview = Some(Preview {
        frame: st.current,
        panel,
    });
    app.window().request_redraw();
}

/// The open photo's edit with preset `i` applied over `panel`, where the
/// viewport can draw all of it over the picture it has. `None` for a
/// preset that changes nothing here too.
fn previewed(st: &mut State, app: &App, i: i32, panel: &Edit) -> Option<Edit> {
    if !shows(st, app) {
        return None;
    }
    let c = st.current?;
    // The click reaches the selection, less what the filter hides.
    if !crate::panel::browser::chosen_frames(st).contains(&c) {
        return None;
    }
    let entry = st.develop.presets.get(usize::try_from(i).ok()?)?;
    let preset = entry.preset.clone();
    let edit = crate::panel::sync::preset_over_open(st, &preset, c, panel)?;
    let whole = edit != *panel
        && crate::panel::beside::develops_alike(st, app, &edit, panel)
        && !crate::panel::crop::fills_see_otherwise(st, &edit.geometry)
        && !crate::panel::crop::negative_auto_sees_otherwise(st, &edit.geometry)
        && crate::panel::mask::no_more_to_make(st, &edit, panel);
    whole.then_some(edit)
}

/// Whether the viewport shows the open photo's own develop under the
/// panel's edit, with the list on the screen and no tool in hand that
/// develops the photo otherwise.
fn shows(st: &State, app: &App) -> bool {
    let Some(c) = st.current else {
        return false;
    };
    app.get_presets_shown()
        && !app.get_crop_mode()
        && app.get_picking().is_empty()
        && !st.develop.original.on
        && !crate::panel::cull::loupe_draws(st)
        && st.views.pick_pending.is_none()
        && crate::rows::panel_is_frames(st, c)
        && crate::panel::edit::develops_here(st)
        && crate::panel::viewport::own_develop(st).is_some()
}

/// Before each draw, with the panel's edit: a preview is ended where the
/// photo, its edit or the view is not what it was made from.
pub(crate) fn settle(st: &mut State, app: &App, panel: &Edit) {
    let Some(preview) = &st.develop.preset_hover.preview else {
        return;
    };
    let same = preview.frame == st.current && preview.panel == *panel;
    if !same || !shows(st, app) {
        end(st, app);
    }
}

/// The preview over, the photo's own edit back on the next draw. The row
/// under the pointer is still known, so a later leave is matched.
pub(crate) fn end(st: &mut State, app: &App) {
    let hover = &mut st.develop.preset_hover;
    hover.rest.stop();
    if hover.preview.take().is_some() {
        st.develop.peek = None;
        put_view_back(st);
        app.window().request_redraw();
    }
}

/// A history or snapshot row is about to be shown in the preview's
/// place: the peek is that row's from here, and so is the view kept.
pub(crate) fn give_way(st: &mut State) {
    let hover = &mut st.develop.preset_hover;
    hover.rest.stop();
    hover.preview = None;
}

/// The preview over and the pointer taken to be off the list: its rows
/// were put up again, a menu opened over it, or it went off the screen,
/// and none of them reports a leave. The next move over a row reports it
/// afresh.
pub(crate) fn forget(st: &mut State, app: &App) {
    end(st, app);
    st.develop.preset_hover.under = None;
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    {
        let state = state.clone();
        app.on_preset_hovered(move |place, preset, on| {
            hovered(&mut state.borrow_mut(), Row { place, preset }, on);
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_preset_list_gone(move || {
            // Raised by properties the window's own code may set while it
            // holds the state: the draw ends the preview then.
            if let (Some(app), Ok(mut st)) = (app_weak.upgrade(), state.try_borrow_mut()) {
                forget(&mut st, &app);
            }
        });
    }
}

#[cfg(test)]
mod tests;
