//! A mask's parts in the list: each part's menu (its join, a copy, its
//! place in the order) and the clipboard a mask or a part is copied
//! to. The pins over the picture are `pins`'.

use std::cell::RefCell;
use std::rc::Rc;

use greycard_edit::Adjustment;
use greycard_edit::mask::{Component, Mask, Mode};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{put_tool_down, shown_as_one_step, taken_in};
use crate::finish::MAX_LOCALS;
use crate::panel::edit::read_edit;
use crate::{App, MasksState, Shared, State, tr};

/// What Copy took: a whole mask, its parts and its look, or one part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Clip {
    Mask(Box<Adjustment>),
    Part(Component),
}

thread_local! {
    /// The masks' clipboard: the window's, not a frame's, so a mask
    /// copied on one photo pastes on the next.
    static CLIP: RefCell<Option<Clip>> = const { RefCell::new(None) };
}

/// What the clipboard holds, as the list's menus ask.
fn show_clip(app: &App) {
    let held = CLIP.with(|c| match &*c.borrow() {
        None => 0,
        Some(Clip::Mask(_)) => 1,
        Some(Clip::Part(_)) => 2,
    });
    app.global::<MasksState>().set_clip(held);
}

/// The chosen mask's joins on the list, by row; none with no mask.
pub(crate) fn show(mask: Option<&Mask>, app: &App) {
    let modes: Vec<slint::SharedString> = mask
        .map(|m| m.components.iter().map(|c| c.mode.name().into()).collect())
        .unwrap_or_default();
    app.global::<MasksState>()
        .set_modes(ModelRc::new(VecModel::from(modes)));
}

/// The learned rasters of mask `id` carried to where its parts went:
/// `to` says the rows part `c` is at now (none dropped, two copied).
pub(super) fn carry_learned(st: &mut State, id: u64, to: impl Fn(usize) -> Vec<usize>) {
    let old: Vec<_> = st
        .develop
        .learned
        .keys()
        .filter(|k| k.0 == id)
        .copied()
        .collect();
    let taken: Vec<_> = old
        .iter()
        .filter_map(|k| Some((k.1, st.develop.learned.remove(k)?)))
        .collect();
    for (c, v) in taken {
        for at in to(c) {
            st.develop.learned.insert((id, at), v.clone());
        }
    }
}

/// Part `from` of the chosen mask moved to row `to`, the rest closing
/// up, as one step; whether anything moved.
pub(crate) fn move_part(st: &mut State, app: &App, from: usize, to: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    put_tool_down(st, app);
    taken_in(st, app);
    let Some(a) = st.develop.edit.adjustments.get_mut(i) else {
        return false;
    };
    let n = a.mask.components.len();
    if from >= n || to >= n || from == to {
        return false;
    }
    let part = a.mask.components.remove(from);
    a.mask.components.insert(to, part);
    let id = a.id;
    carry_learned(st, id, |c| {
        vec![if c == from {
            to
        } else if from < to && c > from && c <= to {
            c - 1
        } else if to < from && c >= to && c < from {
            c + 1
        } else {
            c
        }]
    });
    app.set_component(to as i32);
    shown_as_one_step(st, app);
    true
}

/// `part` put into the chosen mask after row `after` (at its end with
/// none), chosen, as one step; whether it went in. A mask's first part
/// adds, whatever it joined by where it came from.
fn insert_part(st: &mut State, app: &App, after: Option<usize>, mut part: Component) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    put_tool_down(st, app);
    taken_in(st, app);
    let Some(a) = st.develop.edit.adjustments.get_mut(i) else {
        return false;
    };
    let at = after.map_or(a.mask.components.len(), |c| {
        (c + 1).min(a.mask.components.len())
    });
    if a.mask.components.is_empty() {
        part.mode = Mode::Add;
    }
    a.mask.components.insert(at, part);
    let id = a.id;
    carry_learned(st, id, |c| vec![if c >= at { c + 1 } else { c }]);
    app.set_component(at as i32);
    shown_as_one_step(st, app);
    true
}

/// The clipboard's mask added after the open frame's own and chosen,
/// as one step, under its own name where that is free; whether it was.
fn paste_mask(st: &mut State, app: &App, mask: Adjustment) -> bool {
    if st.develop.edit.adjustments.len() >= MAX_LOCALS {
        crate::toast::said(
            st,
            app,
            crate::toast::Kind::Warning,
            tr!("at most {n} adjustment" | "at most {n} adjustments" % MAX_LOCALS),
        );
        return false;
    }
    put_tool_down(st, app);
    taken_in(st, app);
    let id = st.develop.edit.next_id();
    let taken = st
        .develop
        .edit
        .adjustments
        .iter()
        .any(|a| a.name == mask.name);
    let name = if taken || mask.name.is_empty() {
        Adjustment::new_name(&mask.mask, id)
    } else {
        mask.name.clone()
    };
    st.develop
        .edit
        .adjustments
        .push(Adjustment { id, name, ..mask });
    st.develop.fresh_mask = None;
    st.develop.target = Some(st.develop.edit.adjustments.len() - 1);
    app.set_component(0);
    shown_as_one_step(st, app);
    true
}

/// A part's menu on part `c` of the chosen mask; true when the edit
/// changed and the view is to follow.
fn part_action(st: &mut State, app: &App, action: &str, c: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    match action {
        "copy" => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            let part = edit
                .adjustments
                .get(i)
                .and_then(|a| a.mask.components.get(c));
            if let Some(part) = part {
                CLIP.with(|clip| *clip.borrow_mut() = Some(Clip::Part(part.clone())));
                show_clip(app);
            }
            false
        }
        "paste" => {
            let Some(Clip::Part(part)) = CLIP.with(|clip| clip.borrow().clone()) else {
                return false;
            };
            insert_part(st, app, Some(c), part)
        }
        "duplicate" => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            let Some(part) = edit
                .adjustments
                .get(i)
                .and_then(|a| a.mask.components.get(c))
                .cloned()
            else {
                return false;
            };
            let id = edit.adjustments[i].id;
            if !insert_part(st, app, Some(c), part) {
                return false;
            }
            // The copy's raster is the part's own: no model run for it.
            if let Some(v) = st.develop.learned.get(&(id, c)).cloned() {
                st.develop.learned.insert((id, c + 1), v);
            }
            true
        }
        "convert" => {
            put_tool_down(st, app);
            taken_in(st, app);
            let Some(part) = st
                .develop
                .edit
                .adjustments
                .get_mut(i)
                .and_then(|a| a.mask.components.get_mut(c))
            else {
                return false;
            };
            part.mode = match part.mode {
                Mode::Add => Mode::Subtract,
                Mode::Subtract | Mode::Intersect => Mode::Add,
            };
            shown_as_one_step(st, app);
            true
        }
        "up" if c > 0 => move_part(st, app, c, c - 1),
        "down" => move_part(st, app, c, c + 1),
        _ => false,
    }
}

/// A mask row's Copy and Paste, on mask `i`: the mask copied whole; a
/// mask held pasted as a new mask, a part held into this one.
pub(crate) fn mask_clip(st: &mut State, app: &App, action: &str, i: usize) -> bool {
    match action {
        "copy" => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            if let Some(a) = edit.adjustments.get(i) {
                CLIP.with(|clip| *clip.borrow_mut() = Some(Clip::Mask(Box::new(a.clone()))));
                show_clip(app);
            }
            false
        }
        "paste" => match CLIP.with(|clip| clip.borrow().clone()) {
            Some(Clip::Mask(mask)) => paste_mask(st, app, *mask),
            Some(Clip::Part(part)) => {
                if st.develop.target != Some(i) {
                    return false;
                }
                insert_part(st, app, None, part)
            }
            None => false,
        },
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
            // The row's own controls, as words: the handlers they have.
            match action.as_str() {
                "choose" => return app.invoke_component_changed(c),
                "invert" => return app.invoke_invert_shape_toggled(c),
                "hide" => return app.invoke_shape_toggled(c),
                "delete" => return app.invoke_delete_shape_at(c),
                _ => {}
            }
            let changed = part_action(&mut state.borrow_mut(), &app, &action, c.max(0) as usize);
            if changed {
                app.invoke_view_changed();
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        masks.on_paste_mask(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let Some(Clip::Mask(mask)) = CLIP.with(|clip| clip.borrow().clone()) else {
                return;
            };
            let pasted = paste_mask(&mut state.borrow_mut(), &app, *mask);
            if pasted {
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
            let moved = move_part(&mut state.borrow_mut(), &app, from as usize, to as usize);
            if moved {
                app.invoke_view_changed();
            }
        });
    }
}

#[cfg(test)]
pub(crate) fn clip() -> Option<Clip> {
    CLIP.with(|c| c.borrow().clone())
}

#[cfg(test)]
pub(crate) fn forget_clip(app: &App) {
    CLIP.with(|c| *c.borrow_mut() = None);
    show_clip(app);
}
