//! A mask's parts in the list and over the picture: each part's menu
//! (its join, a copy, its place in the order), the clipboard a mask or
//! a part is copied to, and the pins that mark the chosen mask's parts
//! on the picture, one to click for each.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use greycard_edit::brush::Raster;
use greycard_edit::mask::{Component, Mask, Mode, Shape};
use greycard_edit::{Adjustment, Edit};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{put_tool_down, shown_as_one_step, taken_in};
use crate::ai::Key;
use crate::finish::MAX_LOCALS;
use crate::panel::edit::read_edit;
use crate::panel::viewport::{ViewMap, source_known};
use crate::{App, MaskPin, MasksState, Shared, State, tr};

/// What Copy took: a whole mask, its parts and its look, or one part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Clip {
    Mask(Box<Adjustment>),
    Part(Component),
}

/// A raster, by its address, and the middle of what it covers.
type Middle = (usize, Option<(f32, f32)>);

thread_local! {
    /// The masks' clipboard: the window's, not a frame's, so a mask
    /// copied on one photo pastes on the next.
    static CLIP: RefCell<Option<Clip>> = const { RefCell::new(None) };
    /// The pins' rows, kept so a frame that moves none sets none.
    static PINS: Rc<VecModel<MaskPin>> = Rc::new(VecModel::default());
    /// The middle of each learned part's raster, by the raster it was
    /// measured on: measured once, not at every frame.
    static MIDDLES: RefCell<HashMap<Key, Middle>> = RefCell::new(HashMap::new());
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

/// The middle of what a raster covers, weighted by how much, in the
/// masks' units; none for an empty one.
fn middle_of(raster: &Raster) -> Option<(f32, f32)> {
    let (w, h) = (raster.width, raster.height);
    if w == 0 || h == 0 {
        return None;
    }
    let (mut sx, mut sy, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for (y, row) in raster.data().chunks_exact(w).enumerate() {
        for (x, &v) in row.iter().enumerate() {
            if v > 0 {
                let v = f64::from(v);
                sx += v * (x as f64 + 0.5);
                sy += v * (y as f64 + 0.5);
                n += v;
            }
        }
    }
    (n > 0.0).then(|| {
        (
            (sx / n / w as f64) as f32,
            (sy / n / h as f64) as f32 * raster.aspect,
        )
    })
}

/// Where part `c` of mask `id` is pinned, in the masks' units: a
/// linear's middle, a radial's center, a brush's first touch, a
/// learned part's middle; none for a part with no place of its own (a
/// range, a part not found yet), which `pins` sets along the top.
fn place_of(st: &State, id: u64, c: usize, shape: &Shape) -> Option<(f32, f32)> {
    match shape {
        Shape::Linear { from, to, .. } => Some(((from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0)),
        Shape::Radial { center, .. } => Some((center[0], center[1])),
        Shape::Brush { strokes } => strokes
            .iter()
            .find_map(|s| s.points.first())
            .map(|p| (p[0], p[1])),
        Shape::Luminance { .. } | Shape::Color { .. } | Shape::Depth { .. } | Shape::Unknown => {
            None
        }
        Shape::Subject {}
        | Shape::Background {}
        | Shape::Sky { .. }
        | Shape::Landscape { .. }
        | Shape::Object { .. }
        | Shape::Part { .. } => {
            let (_, raster) = st.develop.learned.get(&(id, c))?;
            let stamp = Arc::as_ptr(raster) as usize;
            MIDDLES.with(|m| {
                let mut m = m.borrow_mut();
                match m.get(&(id, c)) {
                    Some((s, at)) if *s == stamp => *at,
                    _ => {
                        let at = middle_of(raster);
                        m.insert((id, c), (stamp, at));
                        at
                    }
                }
            })
        }
    }
}

/// The chosen mask's pins on the view, at every frame: one a part,
/// where the part is ([`place_of`]); a part with no place along the
/// top of the picture, in row order. None until the frame's size is
/// known, in the crop, or with a tool in hand.
pub(crate) fn show_pins(st: &State, app: &App, edit: &Edit) {
    let model = PINS.with(Rc::clone);
    let mask = st
        .develop
        .target
        .filter(|_| {
            source_known(st)
                && !app.get_crop_mode()
                // A brush taking more strokes is in hand for as long
                // as it is chosen: its pins stay, to choose another by.
                && st
                    .develop
                    .placing
                    .as_ref()
                    .is_none_or(|p| p.kind.is_brush() && p.component.is_some())
                && app.get_panel_tab() == "Masks"
        })
        .and_then(|i| edit.adjustments.get(i));
    let Some(a) = mask else {
        crate::panel::startup::sync_rows(&model, Vec::new());
        return;
    };
    let map = ViewMap::of(st, app);
    let chosen = app.get_component().max(0) as usize;
    let aspect = st.develop.source_size.1 as f32 / st.develop.source_size.0.max(1) as f32;
    let mut loose = 0;
    let pins: Vec<MaskPin> = a
        .mask
        .components
        .iter()
        .enumerate()
        .map(|(c, part)| {
            let (u, v) = place_of(st, a.id, c, &part.shape).unwrap_or_else(|| {
                loose += 1;
                (0.06 * loose as f32, 0.06 * aspect.max(0.1))
            });
            let (x, y) = map.to_view(u, v);
            MaskPin {
                x,
                y,
                kind: part.shape.name().into(),
                chosen: c == chosen,
            }
        })
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    crate::panel::startup::sync_rows(&model, pins);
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
    masks.set_pins(ModelRc::from(PINS.with(Rc::clone)));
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
