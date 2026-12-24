//! Shape-level operations in the masks list: context-menu actions
//! (mode conversion, duplicate, copy/paste, reorder), the window-wide
//! shape clipboard, and drag-to-reorder.

use std::cell::RefCell;
use std::rc::Rc;

use greycard_edit::mask::{Component, Mask, Mode};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{put_tool_down, shapes_renumbered, shown_as_one_step, taken_in};
use crate::panel::edit::read_edit;
use crate::{App, MasksState, Shared, State};

thread_local! {
    /// Window-wide shape clipboard, shared across frames.
    static CLIP: RefCell<Option<Component>> = const { RefCell::new(None) };
}

/// Sync `MasksState.shape_held` with whether the shape clipboard is non-empty.
fn show_clip(app: &App) {
    let held = CLIP.with(|c| c.borrow().is_some());
    app.global::<MasksState>().set_shape_held(held);
}

/// Sync `MasksState.modes` with the join mode name of each shape in `mask`.
pub(crate) fn show_modes(mask: Option<&Mask>, app: &App) {
    let modes: Vec<slint::SharedString> = mask
        .map(|m| m.components.iter().map(|c| c.mode.name().into()).collect())
        .unwrap_or_default();
    app.global::<MasksState>()
        .set_modes(ModelRc::new(VecModel::from(modes)));
}

/// Make a mask's first shape add, since there is nothing above it to
/// subtract from or intersect with.
pub(crate) fn first_adds(mask: &mut Mask) {
    if let Some(first) = mask.components.first_mut() {
        first.mode = Mode::Add;
    }
}

/// Move shape `from` to index `to` in the selected mask as a single history
/// step, updating cached learned-shape indices. Returns `true` if moved.
pub(crate) fn move_shape(st: &mut State, app: &App, from: usize, to: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    let n = st
        .develop
        .edit
        .adjustments
        .get(i)
        .map_or(0, |a| a.mask.components.len());
    if from >= n || to >= n || from == to {
        return false;
    }
    put_tool_down(st, app);
    taken_in(st, app);
    let a = &mut st.develop.edit.adjustments[i];
    let shape = a.mask.components.remove(from);
    a.mask.components.insert(to, shape);
    first_adds(&mut a.mask);
    let id = a.id;
    shapes_renumbered(st, id, |c| {
        Some(if c == from {
            to
        } else if from < to && c > from && c <= to {
            c - 1
        } else if to < from && c >= to && c < from {
            c + 1
        } else {
            c
        })
    });
    app.set_component(to as i32);
    shown_as_one_step(st, app);
    true
}

/// Insert `shape` into mask `i` after index `after` (or at the end if `None`)
/// as a single history step, selecting it. Forces `Mode::Add` when inserting
/// into an empty mask. Returns the inserted index.
fn insert_shape(
    st: &mut State,
    app: &App,
    i: usize,
    after: Option<usize>,
    mut shape: Component,
) -> Option<usize> {
    put_tool_down(st, app);
    taken_in(st, app);
    let a = st.develop.edit.adjustments.get_mut(i)?;
    let at = after.map_or(a.mask.components.len(), |c| {
        (c + 1).min(a.mask.components.len())
    });
    if a.mask.components.is_empty() {
        shape.mode = Mode::Add;
    }
    a.mask.components.insert(at, shape);
    let id = a.id;
    shapes_renumbered(st, id, |c| Some(if c >= at { c + 1 } else { c }));
    st.develop.target = Some(i);
    app.set_component(at as i32);
    shown_as_one_step(st, app);
    Some(at)
}

/// Append the clipboard shape to mask `i`. Returns `true` if pasted.
pub(crate) fn paste_into(st: &mut State, app: &App, i: usize) -> bool {
    let Some(shape) = CLIP.with(|c| c.borrow().clone()) else {
        return false;
    };
    insert_shape(st, app, i, None, shape).is_some()
}

/// Handle a shape context-menu action on component `c` of the selected mask.
/// Returns `true` if the edit changed and the view needs a redraw.
fn shape_action(st: &mut State, app: &App, action: &str, c: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    match action {
        "copy" => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            if let Some(shape) = edit
                .adjustments
                .get(i)
                .and_then(|a| a.mask.components.get(c))
            {
                CLIP.with(|clip| *clip.borrow_mut() = Some(shape.clone()));
                show_clip(app);
            }
            false
        }
        "paste" => {
            let Some(shape) = CLIP.with(|clip| clip.borrow().clone()) else {
                return false;
            };
            insert_shape(st, app, i, Some(c), shape).is_some()
        }
        "duplicate" => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            let Some((id, shape)) = edit
                .adjustments
                .get(i)
                .and_then(|a| Some((a.id, a.mask.components.get(c)?.clone())))
            else {
                return false;
            };
            let Some(at) = insert_shape(st, app, i, Some(c), shape) else {
                return false;
            };
            // The copy's raster is the shape's own: no model run for it.
            if let Some(v) = st.develop.learned.get(&(id, c)).cloned() {
                st.develop.learned.insert((id, at), v);
            }
            true
        }
        "convert" => {
            // A mask's first shape adds: there is nothing above it.
            if c == 0 {
                return false;
            }
            put_tool_down(st, app);
            taken_in(st, app);
            let Some(shape) = st
                .develop
                .edit
                .adjustments
                .get_mut(i)
                .and_then(|a| a.mask.components.get_mut(c))
            else {
                return false;
            };
            shape.mode = match shape.mode {
                Mode::Add => Mode::Subtract,
                Mode::Subtract | Mode::Intersect => Mode::Add,
            };
            shown_as_one_step(st, app);
            true
        }
        "up" if c > 0 => move_shape(st, app, c, c - 1),
        "down" => move_shape(st, app, c, c + 1),
        _ => false,
    }
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    show_clip(app);
    let masks = app.global::<MasksState>();
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        masks.on_part_action(move |action, c| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            // Delegate invert, hide, and delete to existing handlers.
            match action.as_str() {
                "invert" => return app.invoke_invert_shape_toggled(c),
                "hide" => return app.invoke_shape_toggled(c),
                "delete" => return app.invoke_delete_shape_at(c),
                _ => {}
            }
            let changed = shape_action(&mut state.borrow_mut(), &app, &action, c.max(0) as usize);
            if changed {
                app.invoke_view_changed();
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        masks.on_part_moved(move |from, to| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if from < 0 || to < 0 {
                return;
            }
            let moved = move_shape(&mut state.borrow_mut(), &app, from as usize, to as usize);
            if moved {
                app.invoke_view_changed();
            }
        });
    }
}

/// Return a clone of the shape clipboard (test helper).
#[cfg(test)]
pub(crate) fn clip() -> Option<Component> {
    CLIP.with(|c| c.borrow().clone())
}

/// Clear the shape clipboard and sync UI state (test helper).
#[cfg(test)]
pub(crate) fn forget_clip(app: &App) {
    CLIP.with(|c| *c.borrow_mut() = None);
    show_clip(app);
}
