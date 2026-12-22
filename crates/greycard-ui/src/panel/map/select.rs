//! Choosing photos on the map: a click on a pin, a lasso, and a click
//! on the bare map.

use std::rc::Rc;

use greycard_map::Hit;

use super::pins::pins;
use super::{FADED, LIVE, stack};
use crate::panel::browser::{chosen_frames, show_set};
use crate::{App, Shared};

/// `rows` chosen, the first of them open; `adding` to the chosen ones
/// already, as Ctrl or Shift has a click.
pub(super) fn choose_rows(state: &Rc<Shared>, app: &App, rows: &[i64], adding: bool) {
    let Some(&first) = rows.first() else {
        return;
    };
    // Nothing chosen to add to (the bare map clicked): the first of
    // them opens, as without Ctrl.
    let adding = adding && state.borrow().current.is_some();
    if !adding {
        app.invoke_frame_clicked(first as i32, false, false);
    }
    let mut st = state.borrow_mut();
    // A faded pin's frame isn't in the list, so isn't chosen.
    let mut cells: Vec<usize> = rows
        .iter()
        .filter(|&&r| r < FADED)
        .filter_map(|&r| st.views.shown.get(r as usize).copied())
        .collect();
    if adding {
        cells.extend(chosen_frames(&st));
    }
    cells.sort_unstable();
    cells.dedup();
    st.views.picked = cells;
    show_set(&mut st, app);
}

/// A lasso drawn on the map, `x`, `y` its newest point: begun (0),
/// drawn on (1), or closed (2), when every pin inside it is chosen
/// and the lasso is put away, so the next drag moves the map again.
pub(super) fn lassoed(state: &Rc<Shared>, app: &App, x: f64, y: f64, phase: i32, adding: bool) {
    let points = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if phase == 0 {
            l.lasso.clear();
        }
        l.lasso.push((x, y));
        if phase == 2 {
            std::mem::take(&mut l.lasso)
        } else {
            l.lasso.clone()
        }
    });
    if phase != 2 {
        let mut path = String::new();
        for (i, (x, y)) in points.iter().enumerate() {
            path.push_str(&format!(
                "{} {x:.1} {y:.1} ",
                if i == 0 { 'M' } else { 'L' }
            ));
        }
        if points.len() > 2 {
            path.push('Z');
        }
        app.set_map_lasso_path(path.into());
        return;
    }
    app.set_map_lasso_path("".into());
    app.set_map_lasso(false);
    let caught: Vec<i64> = {
        let st = state.borrow();
        let pins = pins(&st, app);
        LIVE.with(|l| {
            let l = l.borrow();
            let Some(view) = &l.view else {
                return Vec::new();
            };
            pins.iter()
                .filter(|p| {
                    view.point_of(p.at)
                        .is_ok_and(|at| greycard_map::inside(&points, at))
                })
                .map(|p| p.id)
                .collect()
        })
    };
    if !caught.is_empty() {
        choose_rows(state, app, &caught, adding);
    }
}

/// A click on the map: a pin's row clicked as the grid's would be, a
/// cluster's rows chosen with the first of them open, the bare map the
/// set let go of.
pub(super) fn clicked(state: &Rc<Shared>, app: &App, x: f64, y: f64, ctrl: bool, shift: bool) {
    let hit = LIVE.with(|l| l.borrow_mut().view.as_mut().map(|v| v.hit(x, y)));
    match hit {
        // A faded pin's frame isn't in the list: a click on it chooses
        // nothing.
        Some(Ok(Hit::Pin(id))) if id >= FADED => {}
        Some(Ok(Hit::Pin(row))) if ctrl || shift => {
            stack::end(app);
            app.invoke_frame_clicked(row as i32, ctrl, shift);
        }
        // A lone pin is a stack of one: a second click on it chosen
        // pins its card up.
        Some(Ok(Hit::Pin(row))) => stack::clicked(state, app, vec![row], false),
        Some(Ok(Hit::Cluster(rows))) => stack::clicked(state, app, rows, ctrl || shift),
        Some(Ok(Hit::Nothing)) => {
            stack::end(app);
            bare_clicked(state, app, ctrl, shift);
        }
        None => {}
        Some(Err(e)) => tracing::warn!("map: hit: {e}"),
    }
}

/// A plain click on the bare map: nothing chosen any more, no pin lit
/// and no frame open (in culling, whose panel is no frame's, the set
/// back to the frame on screen, as Escape has it).
pub(super) fn bare_clicked(state: &Rc<Shared>, app: &App, ctrl: bool, shift: bool) {
    if ctrl || shift {
        return;
    }
    let mut st = state.borrow_mut();
    if st.culling.cull.is_some() {
        drop(st);
        if app.get_set_count() > 1 {
            app.invoke_set_collapsed();
        }
        return;
    }
    crate::panel::browser::deselect(&mut st, app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::browser::chosen_frames;
    use crate::testing::{folder, settle, state_for, window};
    use slint::Model;

    /// Frames `0..n` of `folder(n)` listed, the first open and the
    /// first two chosen, the launch's own open done.
    fn listed(n: usize) -> (App, Rc<Shared>) {
        let app = window(n);
        let (state, _worker) = state_for(&app, folder(n));
        state.borrow_mut().launch.setup_ran = true;
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
        }
        (app, state)
    }

    fn chosen_rows(app: &App) -> Vec<usize> {
        let model = app.get_thumbs();
        (0..model.row_count())
            .filter(|&r| model.row_data(r).is_some_and(|t| t.chosen))
            .collect()
    }

    /// The lasso button readies one lasso: drawn and closed, it is put
    /// away, and the next drag moves the map.
    #[test]
    fn a_lasso_drawn_puts_the_lasso_away() {
        let (app, _state) = listed(3);
        app.set_map_lasso(true);
        app.invoke_map_lassoed(10.0, 10.0, 0, false);
        app.invoke_map_lassoed(60.0, 10.0, 1, false);
        app.invoke_map_lassoed(60.0, 60.0, 1, false);
        assert!(app.get_map_lasso(), "still on while it is drawn");
        assert!(!app.get_map_lasso_path().is_empty());
        app.invoke_map_lassoed(10.0, 60.0, 2, false);
        assert!(!app.get_map_lasso());
        assert!(app.get_map_lasso_path().is_empty());
    }

    #[test]
    fn a_click_on_the_bare_map_chooses_nothing_and_keeps_the_edit() {
        let (app, state) = listed(3);
        app.set_exposure(0.7);
        bare_clicked(&state, &app, true, false);
        assert_eq!(state.borrow().current, Some(0), "Ctrl adds nothing");
        bare_clicked(&state, &app, false, false);
        let st = state.borrow();
        assert_eq!(st.current, None);
        assert_eq!(chosen_frames(&st), Vec::<usize>::new());
        assert_eq!(chosen_rows(&app), Vec::<usize>::new());
        assert_eq!(app.get_selected(), -1);
        assert_eq!(app.get_file_name(), "");
        assert_eq!(
            st.sidecars[0].current().light.exposure,
            0.7,
            "the edit left is saved"
        );
    }

    #[test]
    fn an_arrow_from_nothing_chosen_lands_on_an_end() {
        let (app, state) = listed(3);
        bare_clicked(&state, &app, false, false);
        app.invoke_step(1, false);
        assert_eq!(state.borrow().current, Some(0));
        bare_clicked(&state, &app, false, false);
        app.invoke_step(-1, false);
        assert_eq!(state.borrow().current, Some(2));
    }

    #[test]
    fn a_view_of_one_photo_with_nothing_chosen_opens_the_first() {
        let (app, state) = listed(3);
        app.set_grid_open(true);
        app.set_map_open(true);
        settle(&app);
        bare_clicked(&state, &app, false, false);
        // Develop, by whatever way.
        app.set_grid_open(false);
        settle(&app);
        assert_eq!(state.borrow().current, Some(0));
        assert_eq!(app.get_selected(), 0);
        // The loupe's Cull.
        app.set_grid_open(true);
        settle(&app);
        bare_clicked(&state, &app, false, false);
        app.invoke_cull_asked();
        assert_eq!(state.borrow().current, Some(0));
    }

    #[test]
    fn a_cluster_added_to_nothing_chosen_is_chosen_whole() {
        let (app, state) = listed(3);
        bare_clicked(&state, &app, false, false);
        choose_rows(&state, &app, &[1, 2], true);
        let st = state.borrow();
        assert_eq!(st.current, Some(1));
        assert_eq!(chosen_frames(&st), [1, 2]);
    }
}
