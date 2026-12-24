//! Positions put on frames by hand (§759): the LOCATION tool's
//! buttons, and a drop of frames on the map. Each is one change to the
//! chosen (or dropped) frames' meta, written down the path a rating
//! takes, so one undo takes it back for all of them.

use std::cell::RefCell;
use std::rc::Rc;

use greycard_edit::meta::{Change, Position};
use greycard_map::Gps;
use slint::ComponentHandle;

use super::LIVE;
use crate::panel::browser::{chosen_frames, meta_on_keys, meta_on_selection};
use crate::panel::words::gps_words;
use crate::versions::Key;
use crate::worker::Worker;
use crate::{App, Shared, State};

thread_local! {
    /// The frames a drag from the strip carries, from its start.
    static CARRIED: RefCell<Vec<Key>> = const { RefCell::new(Vec::new()) };
    /// Where the bare map's right-click menu was opened (§942).
    static MENU_AT: std::cell::Cell<Option<Gps>> = const { std::cell::Cell::new(None) };
}

pub(super) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    let on = |position: fn(&State) -> Option<Position>| {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let Some(at) = position(&state.borrow()) else {
                return;
            };
            meta_on_selection(&state, &app, &worker, Change::Position(at));
        }
    };
    app.on_position_removed(on(|_| Some(Position::Removed)));
    // Delete on the map: over more than one chosen photo with a
    // position, asked first whether all of them or the active one
    // alone. Chosen photos with none don't count.
    app.on_position_delete_pressed({
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let placed = placed_keys(&state.borrow());
            if placed.len() > 1 {
                let active = {
                    let st = state.borrow();
                    st.current.is_some_and(|c| super::located(&st, c))
                };
                let ask = app.global::<crate::PositionRemoveState>();
                ask.set_count(placed.len() as i32);
                ask.set_active_placed(active);
                ask.set_open(true);
            } else if placed.is_empty() {
                meta_on_selection(&state, &app, &worker, Change::Position(Position::Removed));
            } else {
                let removed = Change::Position(Position::Removed);
                meta_on_keys(&state, &app, &worker, placed, removed);
            }
        }
    });
    app.global::<crate::PositionRemoveState>().on_answered({
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        move |answer| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            app.global::<crate::PositionRemoveState>().set_open(false);
            let removed = Change::Position(Position::Removed);
            match answer {
                1 => {
                    let key = {
                        let st = state.borrow();
                        st.current
                            .filter(|&c| super::located(&st, c))
                            .and_then(|c| st.key_of(c))
                    };
                    if let Some(key) = key {
                        meta_on_keys(&state, &app, &worker, vec![key], removed);
                    }
                }
                2 => {
                    let placed = placed_keys(&state.borrow());
                    meta_on_keys(&state, &app, &worker, placed, removed);
                }
                _ => {}
            }
        }
    });
    app.on_position_camera(on(|_| Some(Position::Camera)));
    app.on_position_copied(on(|st| {
        let file = st.cells.get(st.current?)?.file;
        super::file_position(st, file, super::Reach::Read).map(Position::Set)
    }));
    app.on_map_lock_toggled({
        let app_weak = app.as_weak();
        move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let locked = LIVE.with(|l| {
                let mut l = l.borrow_mut();
                l.kept.locked = !l.kept.locked;
                l.kept.locked
            });
            crate::settings::Settings::change(|s| s.map.locked = locked);
            app.set_map_locked(locked);
        }
    });
    app.on_map_pin_at(pin_at);
    app.on_map_menu_asked({
        let (state, app_weak) = (state.clone(), app.as_weak());
        move |x, y| {
            let Some(app) = app_weak.upgrade() else {
                return 0;
            };
            let (x, y) = (f64::from(x), f64::from(y));
            let hit = LIVE.with(|l| l.borrow_mut().view.as_mut().map(|v| v.hit(x, y)));
            match hit {
                Some(Ok(hit)) => menu_asked(&state, &app, hit, || map_position(x, y)),
                Some(Err(e)) => {
                    tracing::warn!("map: hit: {e}");
                    0
                }
                None => 0,
            }
        }
    });
    app.on_map_placed_here({
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if let Some(at) = MENU_AT.take() {
                meta_on_selection(&state, &app, &worker, Change::Position(Position::Set(at)));
            }
        }
    });
    app.on_map_hovered({
        let app_weak = app.as_weak();
        move |x, y| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            // What is under the pointer is asked and not waited for: the
            // answer comes with a pump (`hover_answered`). Off the map,
            // or with no map, nothing is under it.
            let asked = LIVE.with(|l| {
                let mut l = l.borrow_mut();
                let Some(view) = l.view.as_mut() else {
                    return false;
                };
                if x < 0.0 {
                    view.hover_end();
                    false
                } else {
                    view.hover(f64::from(x), f64::from(y));
                    true
                }
            });
            if !asked {
                hover_answered(&app, &greycard_map::Hit::Nothing);
            }
        }
    });
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_map_pin_dragged(move |row, x, y, phase| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            pin_dragged(&state, &app, &worker, row, phase, || {
                map_position(f64::from(x), f64::from(y))
            });
        });
    }
    let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
    app.on_map_frame_drag(move |row, x, y, over, phase| {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        let at = over
            .then(|| map_position(f64::from(x), f64::from(y)))
            .flatten();
        match phase {
            0 => {
                let keys = carried(&state.borrow(), row as usize);
                app.set_map_drag_count(keys.len() as i32);
                CARRIED.with(|c| *c.borrow_mut() = keys);
            }
            1 => {}
            2 => {
                dropped(&state, &app, &worker, at);
            }
            _ => CARRIED.with(|c| c.borrow_mut().clear()),
        }
        let words = at.filter(|_| phase == 1 || phase == 0).map(gps_words);
        app.set_frame_drag_readout(words.unwrap_or_default().into());
    });
}

/// A right click on the map over `hit` (§942), answering which menu
/// goes up, as `MapSheet.menu-asked` reads it. On a pin or a stack its
/// photos are chosen first, as a click would, unless they all are
/// already, so its menu acts on them and a stack's asks, as Delete
/// does, whether all of them or the active one. On the bare map, the
/// point the chosen photos would be placed at, `at`, is kept.
fn menu_asked(
    state: &Rc<Shared>,
    app: &App,
    hit: greycard_map::Hit,
    at: impl FnOnce() -> Option<Gps>,
) -> i32 {
    use greycard_map::Hit;
    let rows: Vec<i64> = match hit {
        Hit::Pin(row) => vec![row],
        Hit::Cluster(rows) => rows,
        Hit::Nothing => {
            let Some(at) = at() else {
                return 0;
            };
            MENU_AT.set(Some(at));
            let none = crate::panel::browser::chosen_keys(&state.borrow()).is_empty();
            return if none { 3 } else { 2 };
        }
    };
    // A faded pin's frame isn't in the list: none of it to choose.
    let mut rows: Vec<i64> = rows.into_iter().filter(|&r| r < super::FADED).collect();
    rows.sort_unstable();
    if rows.is_empty() {
        return 0;
    }
    let chosen = {
        let st = state.borrow();
        let chosen = chosen_frames(&st);
        rows.iter().all(|&r| {
            st.views
                .shown
                .get(r as usize)
                .is_some_and(|c| chosen.contains(c))
        })
    };
    if !chosen {
        if let [row] = rows[..] {
            super::stack::end(app);
            app.invoke_frame_clicked(row as i32, false, false);
        } else {
            super::stack::clicked(state, app, rows, false);
        }
    }
    1
}

/// The pointer is over `hit` on the map: the pin's row for the cursor
/// and the photo's card, and a stack's card after a rest.
pub(super) fn hover_answered(app: &App, hit: &greycard_map::Hit) {
    // A faded pin's frame isn't in the list: no card for it.
    let row = match hit {
        greycard_map::Hit::Pin(row) if *row < super::FADED => *row as i32,
        _ => -1,
    };
    if app.get_map_hover_row() != row {
        app.set_map_hover_row(row);
    }
    super::stack::hovered(app, hit);
}

/// The row whose pin the map draws at `x`, `y`, -1 for none (a
/// cluster, the bare map). Waits for the map's thread, so it is for a
/// press.
fn pin_at(x: f32, y: f32) -> i32 {
    let hit = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.view.as_mut().map(|v| v.hit(f64::from(x), f64::from(y)))
    });
    match hit {
        Some(Ok(greycard_map::Hit::Pin(row))) => row as i32,
        _ => -1,
    }
}

/// A pin's drag from `row` (or a faded pin's, [`super::FADED`] and its
/// file): lifted off the map at the start, its frame placed where it is
/// let go (`at`, asked only then and while it moves), put back as it was
/// when called off (phase 3), its position taken off when let go over
/// the strip (phase 4, §926).
fn pin_dragged(
    state: &Rc<Shared>,
    app: &App,
    worker: &Rc<Worker>,
    row: i32,
    phase: i32,
    at: impl FnOnce() -> Option<Gps>,
) {
    match phase {
        0 => {
            LIVE.with(|l| l.borrow_mut().lifted = Some(i64::from(row)));
            let pin = lifted_pin(&state.borrow(), app, i64::from(row));
            app.set_map_pin_picture(pin);
            super::show_pins(&state.borrow(), app);
        }
        1 => {
            let words = at().map(gps_words).unwrap_or_default();
            app.set_map_pin_readout(words.into());
        }
        _ => {
            let lifted = LIVE.with(|l| l.borrow_mut().lifted.take());
            app.set_map_pin_readout("".into());
            let key = {
                let st = state.borrow();
                lifted
                    .and_then(|r| cell_of_pin(&st, r))
                    .and_then(|c| st.key_of(c))
            };
            let to = match phase {
                2 => at().map(Position::Set),
                4 => Some(Position::Removed),
                _ => None,
            };
            if let (Some(key), Some(to)) = (key, to) {
                meta_on_keys(state, app, worker, vec![key], Change::Position(to));
            }
            super::show_pins(&state.borrow(), app);
        }
    }
}

/// The cell pin `r` stands for: a row's, or a faded pin's file's.
fn cell_of_pin(st: &State, r: i64) -> Option<usize> {
    match super::faded_file(r) {
        Some(file) => st
            .cells
            .iter()
            .position(|c| c.file == file && c.version.is_none()),
        None => st.views.shown.get(usize::try_from(r).ok()?).copied(),
    }
}

/// Pin `r` drawn for its drag as the map draws it (§929): its photo
/// turned as the strip shows it, or the empty card with none yet.
fn lifted_pin(st: &State, app: &App, r: i64) -> slint::Image {
    let photo = cell_of_pin(st, r).and_then(|c| {
        let (w, h, rgb) = st.views.thumb_base.get(c)?.as_ref()?;
        let (turns, flip) = crate::panel::browser::thumb_turns(st, app, c);
        Some(greycard_edit::geometry::turn_pixels(
            *w, *h, rgb, turns, flip,
        ))
    });
    let palette = LIVE.with(|l| super::palette(&l.borrow()));
    let drawn = greycard_map::pin::draw(
        greycard_map::PinImage::Pin {
            key: r,
            chosen: false,
        },
        photo
            .as_ref()
            .map(|(width, height, rgb)| greycard_map::Photo {
                width: *width,
                height: *height,
                rgb,
            }),
        None,
        &palette,
        app.window().scale_factor(),
    );
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(drawn.width, drawn.height);
    buf.make_mut_bytes().copy_from_slice(&drawn.rgba);
    slint::Image::from_rgba8_premultiplied(buf)
}

/// The drag let go of, over the map at `at` or elsewhere (None): the
/// frames it carries placed there, in one change and one undo step.
fn dropped(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, at: Option<Gps>) {
    let keys = CARRIED.with(|c| std::mem::take(&mut *c.borrow_mut()));
    if let Some(at) = at {
        meta_on_keys(
            state,
            app,
            worker,
            keys,
            Change::Position(Position::Set(at)),
        );
    }
}

/// The frames a drag from `row` carries: the chosen ones when the row
/// is one of them, else the row's alone, as a drag in a file manager
/// takes its selection.
fn carried(st: &State, row: usize) -> Vec<Key> {
    let Some(&cell) = st.views.shown.get(row) else {
        return Vec::new();
    };
    let chosen = chosen_frames(st);
    let cells = if chosen.contains(&cell) {
        chosen
    } else {
        vec![cell]
    };
    cells.into_iter().filter_map(|c| st.key_of(c)).collect()
}

/// The point on the earth at `x`, `y` on the map, if it is drawn.
fn map_position(x: f64, y: f64) -> Option<Gps> {
    LIVE.with(|l| {
        let l = l.borrow();
        l.view.as_ref()?.position_at(x, y).ok().flatten()
    })
}

/// The chosen photos with a position, as far as the map knows: what
/// Delete on the map removes it from.
fn placed_keys(st: &State) -> Vec<Key> {
    chosen_frames(st)
        .into_iter()
        .filter(|&c| super::located(st, c))
        .filter_map(|c| st.key_of(c))
        .collect()
}

/// Whether any of `files` has a position put on it by hand, set or
/// removed: what the LOCATION tool's Camera's button undoes.
pub(crate) fn any_by_hand(st: &State, files: &[usize]) -> bool {
    files.iter().any(|&f| {
        st.sidecars
            .get(f)
            .is_some_and(|s| !s.meta.position.is_camera())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::browser::show_set;
    use crate::testing::{folder, press, settle, state_for, window};
    use slint::platform::Key as Pressed;

    /// Frames `0..n` of `folder(n)` open, the first on screen and the
    /// first `chosen` of them chosen.
    fn open(n: usize, chosen: usize) -> (App, Rc<Shared>, Rc<Worker>) {
        let app = window(n);
        let (state, worker) = state_for(&app, folder(n));
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = (0..chosen).collect();
            show_set(&mut st, &app);
        }
        (app, state, worker)
    }

    fn positions(state: &Rc<Shared>, n: usize) -> Vec<Position> {
        let st = state.borrow();
        (0..n).map(|i| st.sidecars[i].meta.position).collect()
    }

    fn here() -> Gps {
        Gps::new(47.6553, -122.3035, None).unwrap()
    }

    /// Gives cells `cs` a camera's position, as a read of their files
    /// would, so the map counts them placed.
    fn camera_placed(state: &Rc<Shared>, cs: &[usize]) {
        let st = state.borrow();
        LIVE.with(|l| {
            let mut l = l.borrow_mut();
            for &c in cs {
                let path = st.files[st.cells[c].file].clone();
                l.read.insert(path, Some(here()));
            }
        });
    }

    #[test]
    fn a_drop_places_every_frame_carried_and_one_undo_takes_them_back() {
        let (app, state, worker) = open(3, 2);
        // A chosen frame carries the chosen ones.
        app.invoke_map_frame_drag(0, 0.0, 0.0, false, 0);
        assert_eq!(app.get_map_drag_count(), 2);
        dropped(&state, &app, &worker, Some(here()));
        assert_eq!(
            positions(&state, 3),
            [
                Position::Set(here()),
                Position::Set(here()),
                Position::Camera
            ]
        );
        // The thumbnails wear the pin mark.
        let marked = |app: &App| -> Vec<bool> {
            use slint::Model;
            app.get_thumbs().iter().map(|t| t.located).collect()
        };
        assert_eq!(marked(&app), [true, true, false]);
        app.invoke_undo();
        assert_eq!(positions(&state, 3), [Position::Camera; 3]);
        assert_eq!(marked(&app), [false; 3]);
        // One not chosen carries itself alone.
        app.invoke_map_frame_drag(2, 0.0, 0.0, false, 0);
        assert_eq!(app.get_map_drag_count(), 1);
        dropped(&state, &app, &worker, Some(here()));
        assert_eq!(
            positions(&state, 3),
            [Position::Camera, Position::Camera, Position::Set(here())]
        );
    }

    /// A press on a strip cell dragged up out of the strip is a frame's
    /// drag, not the strip's scroll nor a click, and stays one wherever
    /// it wanders after. Dragged along, it is nothing: a mouse never
    /// pans the strip. Only with the map open.
    #[test]
    fn a_cell_dragged_up_out_of_the_strip_carries_its_frame() {
        // Frames enough that the strip has somewhere to scroll.
        let (app, _state, _worker) = open(60, 1);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        app.set_map_open(true);
        settle(&app);
        // Answered already: the card is not up.
        app.set_map_consent_asked(false);
        settle(&app);
        let told = Rc::new(RefCell::new(Vec::new()));
        {
            let told = told.clone();
            app.on_map_frame_drag(move |row, _, _, _, phase| told.borrow_mut().push((row, phase)));
        }
        let strip =
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, "Filmstrip")
                .next()
                .expect("the strip");
        let (at, size) = (strip.absolute_position(), strip.size());
        let (x, y) = (at.x + 40.0, at.y + size.height / 2.0);
        // A hand's drag: a press, a moment, then the moves.
        let drag = |path: &[(f32, f32)]| {
            use slint::platform::{PointerEventButton, WindowEvent};
            let at = |p: (f32, f32)| slint::LogicalPosition::new(p.0, p.1);
            let send = |e| app.window().dispatch_event(e);
            send(WindowEvent::PointerMoved {
                position: at(path[0]),
            });
            send(WindowEvent::PointerPressed {
                position: at(path[0]),
                button: PointerEventButton::Left,
            });
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(150));
            for &p in &path[1..] {
                send(WindowEvent::PointerMoved { position: at(p) });
            }
            send(WindowEvent::PointerReleased {
                position: at(*path.last().unwrap()),
                button: PointerEventButton::Left,
            });
            settle(&app);
            std::mem::take(&mut *told.borrow_mut())
        };
        let carried = |said: &[(i32, i32)]| {
            said.first() == Some(&(0, 0))
                && said.last() == Some(&(0, 2))
                && !said.iter().any(|&(_, p)| p == 3)
        };
        // Straight up and out.
        let said = drag(&[
            (x, y),
            (x, y - 4.0),
            (x + 2.0, y - 30.0),
            (x + 50.0, y - 300.0),
        ]);
        assert!(carried(&said), "{said:?}");
        assert!(!app.get_frame_drag());
        // Up and then along the strip and back on its way: still the
        // frame's drag, never taken over as the strip's scroll.
        let said = drag(&[
            (x, y),
            (x, y - 10.0),
            (x + 200.0, y - 12.0),
            (x - 100.0, y - 8.0),
            (x + 20.0, y - 300.0),
        ]);
        assert!(carried(&said), "{said:?}");
        // Off at a slant.
        let said = drag(&[
            (x, y),
            (x + 6.0, y - 6.0),
            (x + 60.0, y - 30.0),
            (x, y - 300.0),
        ]);
        assert!(carried(&said), "{said:?}");
        // Along the strip from the press: no frame carried, and the
        // strip stays where it was.
        let was = app.get_strip_scroll();
        let said = drag(&[(x + 200.0, y), (x + 170.0, y - 2.0), (x, y - 5.0)]);
        assert_eq!(said, [], "along the strip");
        assert_eq!(app.get_strip_scroll(), was, "the strip panned");
    }

    /// A frame carried from the strip lands at its pin's tip, held
    /// `MapDrop.lift` above the pointer so the hand does not hide it.
    #[test]
    fn a_frame_lands_at_its_pins_tip_above_the_pointer() {
        let (app, _state, _worker) = open(3, 1);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        app.set_map_open(true);
        settle(&app);
        // Answered already: the card is not up.
        app.set_map_consent_asked(false);
        settle(&app);
        let let_go = Rc::new(RefCell::new(None));
        {
            let let_go = let_go.clone();
            app.on_map_frame_drag(move |_, x, y, over, phase| {
                if phase == 2 {
                    *let_go.borrow_mut() = Some((x, y, over));
                }
            });
        }
        let find = |name| {
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, name)
                .next()
                .expect(name)
        };
        let (strip, map) = (find("Filmstrip"), find("MapSheet"));
        let from = slint::LogicalPosition::new(
            strip.absolute_position().x + 40.0,
            strip.absolute_position().y + strip.size().height / 2.0,
        );
        let to = slint::LogicalPosition::new(
            map.absolute_position().x + 300.0,
            map.absolute_position().y + 200.0,
        );
        {
            use slint::platform::{PointerEventButton, WindowEvent};
            let send = |e| app.window().dispatch_event(e);
            send(WindowEvent::PointerMoved { position: from });
            send(WindowEvent::PointerPressed {
                position: from,
                button: PointerEventButton::Left,
            });
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(150));
            send(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(from.x, from.y - 30.0),
            });
            send(WindowEvent::PointerMoved { position: to });
            send(WindowEvent::PointerReleased {
                position: to,
                button: PointerEventButton::Left,
            });
        }
        let lift = app.global::<crate::MapDrop>().get_lift();
        assert!(lift > 0.0);
        assert_eq!(*let_go.borrow(), Some((300.0, 200.0 - lift, true)));
    }

    #[test]
    fn a_pin_lifted_is_drawn_as_the_map_draws_it() {
        let (app, state, worker) = open(3, 3);
        {
            let mut st = state.borrow_mut();
            let c = st.views.shown[1];
            st.views.thumb_base[c] = Some((3, 2, vec![200; 3 * 2 * 3]));
        }
        let middle = |app: &App| {
            let image = app.get_map_pin_picture();
            let pixels = image.to_rgba8_premultiplied().expect("drawn");
            assert_eq!(
                (pixels.width() as f32, pixels.height() as f32),
                (greycard_map::pin::PIN_W, greycard_map::pin::PIN_H),
            );
            let w = pixels.width() as usize;
            pixels.as_slice()[w * 26 + 26]
        };
        pin_dragged(&state, &app, &worker, 1, 0, || None);
        assert_eq!(middle(&app), slint::Rgba8Pixel::new(200, 200, 200, 255));
        pin_dragged(&state, &app, &worker, 1, 3, || None);
        // One with no thumbnail yet: the empty card.
        pin_dragged(&state, &app, &worker, 2, 0, || None);
        assert_ne!(middle(&app), slint::Rgba8Pixel::new(200, 200, 200, 255));
        pin_dragged(&state, &app, &worker, 2, 3, || None);
        // The map's size of it, the window's.
        let drop = app.global::<crate::MapDrop>();
        assert_eq!(
            (drop.get_photo_w(), drop.get_photo_h()),
            (greycard_map::pin::PIN_W, greycard_map::pin::PIN_H),
        );
    }

    #[test]
    fn a_pin_dragged_moves_its_frame_alone_and_esc_calls_it_off() {
        let (app, state, worker) = open(3, 3);
        let there = Gps::new(-33.85, 151.2, None).unwrap();
        pin_dragged(&state, &app, &worker, 1, 0, || None);
        pin_dragged(&state, &app, &worker, 1, 2, || Some(there));
        assert_eq!(
            positions(&state, 3),
            [Position::Camera, Position::Set(there), Position::Camera]
        );
        // Called off: nothing.
        pin_dragged(&state, &app, &worker, 2, 0, || None);
        app.set_map_pin_dragging(true);
        settle(&app);
        press(&app, Pressed::Escape);
        assert!(!app.get_map_pin_dragging());
        assert_eq!(positions(&state, 3)[2], Position::Camera);
        assert!(LIVE.with(|l| l.borrow().lifted.is_none()));
        // The lock, kept.
        let was = app.get_map_locked();
        app.invoke_map_lock_toggled();
        assert_eq!(app.get_map_locked(), !was);
        app.invoke_map_lock_toggled();
    }

    /// A right click on a stack (§942) chooses its photos, so its menu's
    /// Remove location asks, as Delete does, whether all of them or the
    /// active one.
    #[test]
    fn a_right_click_on_a_stack_chooses_it_and_asks_all_or_one() {
        use greycard_map::Hit;
        let (app, state, _worker) = open(4, 1);
        camera_placed(&state, &[1, 2]);
        assert_eq!(
            menu_asked(&state, &app, Hit::Cluster(vec![2, 1]), || None),
            1
        );
        assert_eq!(chosen_frames(&state.borrow()), [1, 2]);
        app.invoke_position_delete_pressed();
        let sheet = app.global::<crate::PositionRemoveState>();
        assert!(sheet.get_open());
        assert_eq!(sheet.get_count(), 2);
        sheet.invoke_answered(2);
        assert_eq!(
            positions(&state, 4),
            [
                Position::Camera,
                Position::Removed,
                Position::Removed,
                Position::Camera
            ]
        );
    }

    /// A right click on a pin outside the set chooses its photo alone;
    /// on one inside it, the set stays. A faded pin has no menu.
    #[test]
    fn a_right_click_on_a_pin_chooses_it_unless_it_is_chosen() {
        use greycard_map::Hit;
        let (app, state, _worker) = open(3, 2);
        assert_eq!(menu_asked(&state, &app, Hit::Pin(1), || None), 1);
        assert_eq!(chosen_frames(&state.borrow()), [0, 1]);
        assert_eq!(menu_asked(&state, &app, Hit::Pin(2), || None), 1);
        assert_eq!(chosen_frames(&state.borrow()), [2]);
        app.invoke_position_delete_pressed();
        assert!(!app.global::<crate::PositionRemoveState>().get_open());
        assert_eq!(
            positions(&state, 3),
            [Position::Camera, Position::Camera, Position::Removed]
        );
        assert_eq!(
            menu_asked(&state, &app, Hit::Pin(super::super::FADED), || None),
            0
        );
    }

    /// A right click on the bare map: Place selected photos here puts
    /// the chosen photos where it was opened, in one undo step; with
    /// none chosen the item is off.
    #[test]
    fn the_bare_map_s_menu_places_the_chosen_photos_there() {
        use greycard_map::Hit;
        let (app, state, _worker) = open(3, 2);
        assert_eq!(menu_asked(&state, &app, Hit::Nothing, || Some(here())), 2);
        app.invoke_map_placed_here();
        assert_eq!(
            positions(&state, 3),
            [
                Position::Set(here()),
                Position::Set(here()),
                Position::Camera
            ]
        );
        app.invoke_undo();
        assert_eq!(positions(&state, 3), [Position::Camera; 3]);
        // Off the drawn map: no menu.
        assert_eq!(menu_asked(&state, &app, Hit::Nothing, || None), 0);
        crate::panel::browser::deselect(&mut state.borrow_mut(), &app);
        assert_eq!(menu_asked(&state, &app, Hit::Nothing, || Some(here())), 3);
    }

    /// A drop says nothing: the pins and the marks show it.
    #[test]
    fn a_drop_puts_up_no_toast() {
        let (app, state, worker) = open(2, 1);
        app.invoke_map_frame_drag(0, 0.0, 0.0, false, 0);
        dropped(&state, &app, &worker, Some(here()));
        assert_eq!(positions(&state, 2)[0], Position::Set(here()));
        use slint::Model;
        let toasts = app.global::<crate::ToastState>().get_items();
        assert_eq!(toasts.row_count(), 0);
    }

    /// On the map, Delete (and a Mac's Backspace) takes the chosen
    /// photos' positions off and never asks to delete the files. Over
    /// more than one it asks first: all of them, or the active one.
    #[test]
    fn delete_on_the_map_removes_the_chosen_positions() {
        let (app, state, _worker) = open(3, 2);
        camera_placed(&state, &[0, 1]);
        app.set_map_open(true);
        app.set_map_consent_asked(false);
        settle(&app);
        let asked = Rc::new(RefCell::new(0));
        {
            let asked = asked.clone();
            app.on_delete_asked(move |_| *asked.borrow_mut() += 1);
        }
        let sheet = app.global::<crate::PositionRemoveState>();
        // Two chosen: asked, and Cancel changes nothing.
        press(&app, Pressed::Delete);
        assert!(sheet.get_open());
        assert_eq!(sheet.get_count(), 2);
        sheet.invoke_answered(0);
        assert!(!sheet.get_open());
        assert_eq!(positions(&state, 3), [Position::Camera; 3]);
        // The active photo alone.
        press(&app, Pressed::Delete);
        sheet.invoke_answered(1);
        assert_eq!(
            positions(&state, 3),
            [Position::Removed, Position::Camera, Position::Camera]
        );
        app.invoke_undo();
        // All selected.
        press(&app, Pressed::Delete);
        sheet.invoke_answered(2);
        assert_eq!(
            positions(&state, 3),
            [Position::Removed, Position::Removed, Position::Camera]
        );
        assert_eq!(*asked.borrow(), 0);
        // Off the map, Delete is the files' again.
        app.invoke_undo();
        app.set_map_open(false);
        settle(&app);
        press(&app, Pressed::Delete);
        assert_eq!(positions(&state, 3), [Position::Camera; 3]);
        assert_eq!(*asked.borrow(), 1);
    }

    /// One photo chosen: Delete on the map takes its position off at
    /// once, with nothing to ask.
    #[test]
    fn delete_on_the_map_over_one_photo_asks_nothing() {
        let (app, state, _worker) = open(3, 1);
        app.set_map_open(true);
        app.set_map_consent_asked(false);
        settle(&app);
        press(&app, Pressed::Delete);
        assert!(!app.global::<crate::PositionRemoveState>().get_open());
        assert_eq!(
            positions(&state, 3),
            [Position::Removed, Position::Camera, Position::Camera]
        );
    }

    /// Delete on the map counts only the chosen photos with a position:
    /// with one of them placed it asks nothing, and takes it off that
    /// one alone. So after the active one of two is taken off, Delete
    /// again takes the other's off at once.
    #[test]
    fn delete_on_the_map_counts_only_the_placed_photos() {
        let (app, state, _worker) = open(4, 3);
        camera_placed(&state, &[1]);
        app.set_map_open(true);
        app.set_map_consent_asked(false);
        settle(&app);
        let sheet = app.global::<crate::PositionRemoveState>();
        press(&app, Pressed::Delete);
        assert!(!sheet.get_open());
        assert_eq!(
            positions(&state, 4),
            [
                Position::Camera,
                Position::Removed,
                Position::Camera,
                Position::Camera
            ]
        );
        let (app, state, _worker) = open(4, 3);
        camera_placed(&state, &[0, 1]);
        app.set_map_open(true);
        app.set_map_consent_asked(false);
        settle(&app);
        let sheet = app.global::<crate::PositionRemoveState>();
        press(&app, Pressed::Delete);
        assert!(sheet.get_open());
        assert_eq!(sheet.get_count(), 2);
        sheet.invoke_answered(1);
        press(&app, Pressed::Delete);
        assert!(!sheet.get_open());
        assert_eq!(
            positions(&state, 4),
            [
                Position::Removed,
                Position::Removed,
                Position::Camera,
                Position::Camera
            ]
        );
    }

    /// The active photo with no position, of several placed: Delete
    /// asks still, but Active is off, saying why on a rest, and Enter
    /// is Cancel's.
    #[test]
    fn delete_with_the_active_photo_unplaced_turns_active_off() {
        use slint::platform::WindowEvent;
        let (app, state, _worker) = open(4, 3);
        camera_placed(&state, &[1, 2]);
        app.set_map_open(true);
        app.set_map_consent_asked(false);
        settle(&app);
        let sheet = app.global::<crate::PositionRemoveState>();
        press(&app, Pressed::Delete);
        assert!(sheet.get_open());
        assert_eq!(sheet.get_count(), 2);
        assert!(!sheet.get_active_placed());
        let active = crate::testing::spoken(&app, "Active");
        let active = active.last().expect("the Active button");
        let (at, size) = (active.absolute_position(), active.size());
        let middle = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        app.window()
            .dispatch_event(WindowEvent::PointerMoved { position: middle });
        slint::platform::update_timers_and_animations();
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(800));
        slint::platform::update_timers_and_animations();
        assert_eq!(
            app.get_tip_text(),
            crate::i18n::text("The active photo has no position")
        );
        crate::testing::click(&app, middle.x, middle.y);
        settle(&app);
        assert!(sheet.get_open(), "an off button answers nothing");
        press(&app, Pressed::Return);
        settle(&app);
        assert!(!sheet.get_open());
        assert_eq!(positions(&state, 4), [Position::Camera; 4]);
        press(&app, Pressed::Delete);
        sheet.invoke_answered(2);
        assert_eq!(
            positions(&state, 4),
            [
                Position::Camera,
                Position::Removed,
                Position::Removed,
                Position::Camera
            ]
        );
    }

    /// The map's controls stand in islands: the view's and the pins'
    /// always, and the chosen photos' only while some are on the map.
    #[test]
    fn the_chosen_photos_island_is_up_while_they_are_on_the_map() {
        let (app, _state, _worker) = open(3, 2);
        app.set_map_open(true);
        settle(&app);
        app.set_map_consent_asked(false);
        settle(&app);
        let islands = || {
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, "Island")
                .count()
        };
        // `show_pins` says whether they are, with a map to draw them on.
        app.set_map_chosen_placed(false);
        settle(&app);
        assert_eq!(islands(), 2);
        app.set_map_chosen_placed(true);
        settle(&app);
        assert_eq!(islands(), 3);
    }

    #[test]
    fn a_drag_called_off_or_let_go_off_the_map_writes_nothing() {
        let (app, state, worker) = open(2, 2);
        app.invoke_map_frame_drag(0, 0.0, 0.0, false, 0);
        dropped(&state, &app, &worker, None);
        assert_eq!(positions(&state, 2), [Position::Camera; 2]);
        // Esc, the press still held: the release after is nothing.
        app.set_frame_drag(true);
        app.invoke_map_frame_drag(0, 0.0, 0.0, false, 0);
        settle(&app);
        press(&app, Pressed::Escape);
        assert!(!app.get_frame_drag());
        dropped(&state, &app, &worker, Some(here()));
        assert_eq!(positions(&state, 2), [Position::Camera; 2]);
    }

    #[test]
    fn the_location_tool_removes_copies_and_gives_back_the_cameras() {
        let (app, state, _worker) = open(3, 3);
        // Typed into the GPS row, in either form, onto every chosen frame.
        app.invoke_meta_field_typed("gps".into(), "47 39 19 N, 122 18 13 W".into());
        app.invoke_meta_field_edited("gps".into(), "47 39 19 N, 122 18 13 W".into());
        let set = positions(&state, 3);
        assert!(
            set.iter()
                .all(|p| matches!(p, Position::Set(g) if (g.lat - 47.6553).abs() < 1e-3)),
            "{set:?}"
        );
        assert!(app.get_position_by_hand());
        app.invoke_position_removed();
        assert_eq!(positions(&state, 3), [Position::Removed; 3]);
        app.invoke_position_camera();
        assert_eq!(positions(&state, 3), [Position::Camera; 3]);
        assert!(!app.get_position_by_hand());
        // The current frame's position onto the rest.
        state.borrow_mut().sidecars[0].meta.position = Position::Set(here());
        app.invoke_position_copied();
        assert_eq!(positions(&state, 3), [Position::Set(here()); 3]);
        // Text that is no position leaves them be.
        app.invoke_meta_field_typed("gps".into(), "somewhere".into());
        app.invoke_meta_field_edited("gps".into(), "somewhere".into());
        assert_eq!(positions(&state, 3), [Position::Set(here()); 3]);
    }

    /// A pin let go over the strip has its position taken off, in one
    /// undo step (§926).
    #[test]
    fn a_pin_let_go_over_the_strip_takes_its_position_off() {
        let (app, state, worker) = open(3, 0);
        // The map is over the grid, whose undo is the last thing done
        // to any photo.
        app.set_grid_open(true);
        pin_dragged(&state, &app, &worker, 1, 0, || None);
        pin_dragged(&state, &app, &worker, 1, 2, || Some(here()));
        assert_eq!(positions(&state, 3)[1], Position::Set(here()));
        pin_dragged(&state, &app, &worker, 1, 0, || None);
        pin_dragged(&state, &app, &worker, 1, 4, || None);
        assert_eq!(positions(&state, 3)[1], Position::Removed);
        let undone = |app: &App| {
            app.invoke_undo();
            settle(app);
            positions(&state, 3)[1]
        };
        assert_eq!(undone(&app), Position::Set(here()), "one step back");
    }

    /// While placing, a faded pin stands for a file not in the list: it
    /// moves, or comes off, as any pin does, and is never chosen.
    #[test]
    fn a_faded_pin_moves_its_frame_but_is_never_chosen() {
        let (app, state, worker) = open(3, 0);
        pin_dragged(&state, &app, &worker, 2, 0, || None);
        pin_dragged(&state, &app, &worker, 2, 2, || Some(here()));
        LIVE.with(|l| l.borrow_mut().faded = vec![2]);
        let id = super::super::FADED + 2;
        let pins = super::super::pins(&state.borrow(), &app);
        let faded: Vec<_> = pins.iter().filter(|p| p.faded).collect();
        assert_eq!(faded.len(), 1);
        assert_eq!(faded[0].id, id);
        assert!(!faded[0].selected);
        super::super::choose_rows(&state, &app, &[id], false);
        assert!(state.borrow().views.picked.is_empty());
        let there = Gps::new(-33.85, 151.2, None).unwrap();
        pin_dragged(&state, &app, &worker, id as i32, 0, || None);
        pin_dragged(&state, &app, &worker, id as i32, 2, || Some(there));
        assert_eq!(positions(&state, 3)[2], Position::Set(there));
        pin_dragged(&state, &app, &worker, id as i32, 0, || None);
        pin_dragged(&state, &app, &worker, id as i32, 4, || None);
        assert_eq!(positions(&state, 3)[2], Position::Removed);
        LIVE.with(|l| l.borrow_mut().faded.clear());
    }

    /// The Place button adds the filter's "no position" to what is
    /// typed, and Done takes out only that.
    #[test]
    fn place_then_done_leaves_the_rest_of_the_filter() {
        let (app, state, _worker) = open(3, 0);
        assert!(!app.get_map_placing());
        crate::panel::cull::set_filter_text(&state, &app, "beach".into(), true);
        app.invoke_map_unplaced_asked();
        assert_eq!(state.borrow().views.filter.text, "beach has!=gps");
        assert!(app.get_map_placing());
        // Asked again, nothing doubles.
        app.invoke_map_unplaced_asked();
        assert_eq!(state.borrow().views.filter.text, "beach has!=gps");
        app.invoke_map_placing_done();
        assert_eq!(state.borrow().views.filter.text, "beach");
        assert!(!app.get_map_placing());
    }

    /// A lone pin's card stands over the pin's spot, as a stack's does,
    /// not over the pointer: it moves with the spot and nothing else.
    #[test]
    fn a_pin_s_card_stands_over_its_pin() {
        let (app, _state, _worker) = open(2, 0);
        app.set_map_open(true);
        settle(&app);
        app.set_map_consent_asked(false);
        app.set_map_stack_count(1);
        app.set_map_stack_row(0);
        let card_at = |x: f32, y: f32| {
            app.set_map_stack_x(x);
            app.set_map_stack_y(y);
            settle(&app);
            crate::testing::all_by_id(&app, "MapFrameCard::card")
                .into_iter()
                .next()
                .expect("the card")
                .absolute_position()
        };
        let a = card_at(300.0, 400.0);
        let b = card_at(340.0, 420.0);
        assert_eq!((b.x - a.x, b.y - a.y), (40.0, 20.0));
    }

    /// A pin's card shows its photo whether or not the strip has a cell
    /// for its row (§931): made from the thumbnail in hand, and again
    /// when one comes while the card is up.
    #[test]
    fn a_pin_s_card_shows_its_photo_off_the_strip() {
        let (app, state, _worker) = open(2, 0);
        state.borrow_mut().views.thumb_base[1] = None;
        app.set_map_stack_row(1);
        super::super::stack_picture(&state.borrow(), &app, None);
        assert_eq!(app.get_map_stack_picture().size().width, 0, "none yet");
        state.borrow_mut().views.thumb_base[1] = Some((3, 2, vec![200; 3 * 2 * 3]));
        super::super::thumb_came(&state.borrow(), &app, 1, 0, false);
        let size = app.get_map_stack_picture().size();
        assert_eq!((size.width, size.height), (3, 2));
        // Its strip row carries no picture: the card's is its own.
        app.set_map_stack_row(0);
        state.borrow_mut().views.thumb_base[0] = Some((4, 2, vec![200; 4 * 2 * 3]));
        super::super::stack_picture(&state.borrow(), &app, None);
        assert_eq!(app.get_map_stack_picture().size().width, 4);
    }
}
