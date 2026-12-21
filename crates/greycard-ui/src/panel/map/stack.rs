//! A pin's or a stack's card (§1017): the card a lone pin or a
//! cluster of pins shows, with the photo it is on and, for a stack,
//! "1 of N" and arrows through its photos. A lone pin is a stack of
//! one here: its card comes and goes as a stack's does.
//!
//! It comes up two ways. Resting the pointer on a pin or a stack a
//! moment puts it up for as long as the pointer stays on it or on the
//! card; leaving both puts it away a moment later. A click chooses its
//! photos; a second click on it so chosen pins its card up, where it
//! stays until a click anywhere else on the map or a zoom.
//!
//! While the stack is the set, the card shows the active photo and its
//! arrows make the next or the previous photo the active one, the set
//! kept. Otherwise they only turn the card through the stack's photos.

use std::rc::Rc;
use std::time::Duration;

use greycard_map::{Gps, Hit, Pin};
use slint::ComponentHandle;

use super::{FADED, LIVE, choose_rows, pins, show_pins};
use crate::worker::Worker;
use crate::{App, Shared, State};

/// How long the pointer rests on a stack before its card comes up.
const REST: Duration = Duration::from_millis(500);

/// A stack whose card is up.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stack {
    /// Its rows, in the list's order: the card's 1 of N.
    pub(super) rows: Vec<i64>,
    /// Where it stands: its photos' middle, which the card follows.
    pub(super) at: Gps,
    /// The photo the card shows while the stack isn't the set.
    pub(super) index: usize,
    /// Put up by a second click, so kept until a click elsewhere or a
    /// zoom; else up while the pointer is on the stack or its card.
    pub(super) pinned: bool,
}

pub(super) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_map_stack_stepped(move |by| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            stepped(&state, &app, &worker, by);
        });
    }
    {
        let app_weak = app.as_weak();
        app.on_map_stack_left(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if LIVE.with(|l| l.borrow().stack.as_ref().is_some_and(|s| !s.pinned)) {
                end(&app);
            }
        });
    }
}

/// The rows of the pin or stack at `x`, `y` on the map, in the list's
/// order; none for the bare map, a faded pin, or a stack of faded pins
/// alone.
fn rows_at(x: f64, y: f64) -> Option<Vec<i64>> {
    let hit = LIVE.with(|l| l.borrow_mut().view.as_mut().map(|v| v.hit(x, y)));
    let rows = match hit {
        Some(Ok(Hit::Pin(row))) if row < FADED => return Some(vec![row]),
        Some(Ok(Hit::Cluster(rows))) => rows,
        _ => return None,
    };
    let mut rows: Vec<i64> = rows.into_iter().filter(|&r| r < FADED).collect();
    rows.sort_unstable();
    (rows.len() > 1).then_some(rows)
}

/// The pointer over the map at `x`, `y` (negative once it has left):
/// over a stack, its card comes up after a rest; over the stack whose
/// card is up, that card stays.
pub(super) fn hovered(app: &App, x: f32, y: f32) {
    let rows = if x < 0.0 {
        None
    } else {
        rows_at(f64::from(x), f64::from(y))
    };
    let (showing, pinned) = LIVE.with(|l| {
        let l = l.borrow();
        (
            l.stack.as_ref().map(|s| s.rows.clone()),
            l.stack.as_ref().is_some_and(|s| s.pinned),
        )
    });
    let over_card_s = rows.is_some() && rows == showing;
    if app.get_map_stack_hovered() != over_card_s {
        app.set_map_stack_hovered(over_card_s);
    }
    match rows {
        // Its card is up already, or another's is pinned up.
        Some(_) if over_card_s || pinned => wait_for(None),
        Some(rows) => {
            if LIVE.with(|l| l.borrow().stack_waiting.as_ref() == Some(&rows)) {
                return;
            }
            wait_for(Some(rows.clone()));
            let app_weak = app.as_weak();
            LIVE.with(|l| {
                l.borrow()
                    .stack_timer
                    .start(slint::TimerMode::SingleShot, REST, move || {
                        let Some(app) = app_weak.upgrade() else {
                            return;
                        };
                        rested(&app, &rows);
                    })
            });
        }
        None => wait_for(None),
    }
}

/// The stack the pointer rests on, waiting for its card; none to stop.
fn wait_for(rows: Option<Vec<i64>>) {
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if rows.is_none() {
            l.stack_timer.stop();
        }
        l.stack_waiting = rows;
    });
}

/// The pointer rested on the stack of `rows`: its card up, unless the
/// pointer has moved on or a card is pinned up meanwhile.
fn rested(app: &App, rows: &[i64]) {
    let still = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let still =
            l.stack_waiting.as_deref() == Some(rows) && !l.stack.as_ref().is_some_and(|s| s.pinned);
        l.stack_waiting = None;
        still
    });
    let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) else {
        return;
    };
    if still {
        start(&state.borrow(), app, rows.to_vec(), false);
        app.set_map_stack_hovered(true);
    }
}

/// A click on a stack: its photos chosen, or, the stack chosen already,
/// its card pinned up. With Ctrl or Shift it adds to the set, no card.
pub(super) fn clicked(state: &Rc<Shared>, app: &App, rows: Vec<i64>, adding: bool) {
    let mut rows: Vec<i64> = rows.into_iter().filter(|&r| r < FADED).collect();
    rows.sort_unstable();
    if !adding && !rows.is_empty() && is_set(&state.borrow(), &rows) {
        let up = LIVE.with(|l| {
            let mut l = l.borrow_mut();
            match l.stack.as_mut().filter(|s| s.rows == rows) {
                Some(s) => {
                    s.pinned = true;
                    true
                }
                None => false,
            }
        });
        if !up {
            start(&state.borrow(), app, rows, true);
        }
        show(&state.borrow(), app);
        return;
    }
    // A hover's card on this same stack stays as the click chooses it.
    let keep = !adding && LIVE.with(|l| l.borrow().stack.as_ref().is_some_and(|s| s.rows == rows));
    if !keep {
        end(app);
    }
    match rows[..] {
        // A lone pin's photo clicked as the grid's would be.
        [row] if !adding => app.invoke_frame_clicked(row as i32, false, false),
        _ => choose_rows(state, app, &rows, adding),
    }
}

/// Whether the stack of `rows` is the set: every photo of it chosen,
/// and the active photo one of them. A lone pin's is when its photo is
/// the only one chosen.
fn is_set(st: &State, rows: &[i64]) -> bool {
    let cells: Vec<usize> = rows
        .iter()
        .filter_map(|&r| st.views.shown.get(r as usize).copied())
        .collect();
    if let [cell] = cells[..] {
        return st.current == Some(cell) && crate::panel::browser::chosen_frames(st) == [cell];
    }
    st.current.is_some_and(|c| cells.contains(&c))
        && cells.iter().all(|c| st.views.picked.contains(c))
}

/// The card of the stack of `rows` up, over its photos' middle.
fn start(st: &State, app: &App, rows: Vec<i64>, pinned: bool) {
    let points: Vec<Gps> = pins(st, app)
        .into_iter()
        .filter(|p| rows.binary_search(&p.id).is_ok())
        .map(|p| p.at)
        .collect();
    let Some(at) = middle_of(&points) else {
        return;
    };
    LIVE.with(|l| {
        l.borrow_mut().stack = Some(Stack {
            rows,
            at,
            index: 0,
            pinned,
        })
    });
    show(st, app);
}

/// The middle of `points`, where the map draws a cluster of them.
pub(super) fn middle_of(points: &[Gps]) -> Option<Gps> {
    if points.is_empty() {
        return None;
    }
    let n = points.len() as f64;
    let lat = points.iter().map(|p| p.lat).sum::<f64>() / n;
    let lon = points.iter().map(|p| p.lon).sum::<f64>() / n;
    Gps::new(lat, lon, None)
}

/// The map's pins as they now are: a card kept only for photos still
/// on it. A position taken off takes its photo out of the stack's
/// card, whose stack moves to the middle of the rest, and the card
/// goes once fewer than two are left; a lone pin's card goes with its
/// pin.
pub(super) fn kept(app: &App, pins: &[Pin]) {
    let hover = i64::from(app.get_map_hover_row());
    if hover >= 0 && !pins.iter().any(|p| p.id == hover) {
        app.set_map_hover_row(-1);
    }
    let Some(stack) = LIVE.with(|l| l.borrow().stack.clone()) else {
        return;
    };
    let left: Vec<&Pin> = stack
        .rows
        .iter()
        .filter_map(|r| pins.iter().find(|p| p.id == *r))
        .collect();
    if left.len() == stack.rows.len() {
        return;
    }
    let at = middle_of(&left.iter().map(|p| p.at).collect::<Vec<_>>());
    let (Some(at), true) = (at, left.len() > 1) else {
        end(app);
        return;
    };
    let rows: Vec<i64> = left.iter().map(|p| p.id).collect();
    LIVE.with(|l| {
        if let Some(s) = l.borrow_mut().stack.as_mut() {
            s.index = s.index.min(rows.len() - 1);
            s.rows = rows;
            s.at = at;
        }
    });
}

/// The stack's card put away.
pub(super) fn end(app: &App) {
    LIVE.with(|l| l.borrow_mut().stack = None);
    wait_for(None);
    if app.get_map_stack_count() != 0 {
        app.set_map_stack_count(0);
    }
    if app.get_map_stack_pinned() {
        app.set_map_stack_pinned(false);
    }
}

/// The place in the stack of the active photo, while the stack is the
/// set.
fn active_in(st: &State, stack: &Stack) -> Option<usize> {
    let c = st.current?;
    if let [row] = stack.rows[..] {
        return (st.views.shown.get(row as usize) == Some(&c)).then_some(0);
    }
    if st.views.picked.len() < 2 {
        return None;
    }
    stack
        .rows
        .iter()
        .position(|&r| st.views.shown.get(r as usize) == Some(&c))
}

/// The card as the selection now is: the active photo while the stack
/// is the set, else the photo it was turned to. A pinned card goes once
/// the active photo is one outside the stack.
pub(super) fn show(st: &State, app: &App) {
    let Some(stack) = LIVE.with(|l| l.borrow().stack.clone()) else {
        return;
    };
    let active = active_in(st, &stack);
    if stack.pinned && active.is_none() {
        end(app);
        return;
    }
    let index = active.unwrap_or(stack.index.min(stack.rows.len() - 1));
    let row = stack.rows[index] as i32;
    if app.get_map_stack_row() != row {
        app.set_map_stack_row(row);
    }
    // Made again each time: the row the card shows may stand for
    // another photo since the list last changed.
    super::stack_picture(st, app, None);
    if app.get_map_stack_index() != index as i32 {
        app.set_map_stack_index(index as i32);
    }
    if app.get_map_stack_pinned() != stack.pinned {
        app.set_map_stack_pinned(stack.pinned);
    }
    place(app);
    if app.get_map_stack_count() != stack.rows.len() as i32 {
        app.set_map_stack_count(stack.rows.len() as i32);
    }
}

/// The map drew a frame: the card kept over its stack.
pub(super) fn moved(app: &App) {
    if LIVE.with(|l| l.borrow().stack.is_some()) {
        place(app);
    }
}

/// The map zoomed by the wheel, a pinch, a key or a button: the card
/// put away, its stack likely split or merged at the new zoom.
pub(super) fn zoomed(app: &App) {
    if LIVE.with(|l| l.borrow().stack.is_some()) {
        end(app);
    }
}

/// The card over its stack's spot in the map's pixels.
fn place(app: &App) {
    let at = LIVE.with(|l| {
        let l = l.borrow();
        let at = l.stack.as_ref()?.at;
        l.view.as_ref()?.point_of(at).ok()
    });
    if let Some((x, y)) = at {
        let (x, y) = (x as f32, y as f32);
        if app.get_map_stack_x() != x {
            app.set_map_stack_x(x);
        }
        if app.get_map_stack_y() != y {
            app.set_map_stack_y(y);
        }
    }
}

/// An arrow on the card: `by` along the stack, round at the ends. While
/// the stack is the set, that photo is made the active one and the set
/// kept, as a click on a frame already chosen with Ctrl held would
/// leave it; else the card only turns to it.
fn stepped(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, by: i32) {
    let Some(stack) = LIVE.with(|l| l.borrow().stack.clone()) else {
        return;
    };
    let n = stack.rows.len() as i64;
    let at = (i64::from(app.get_map_stack_index()) + i64::from(by)).rem_euclid(n) as usize;
    let active = active_in(&state.borrow(), &stack).is_some();
    if active {
        crate::panel::browser::open_row(
            &mut state.borrow_mut(),
            app,
            worker,
            stack.rows[at] as i32,
            true,
        );
        show_pins(&state.borrow(), app);
    } else {
        LIVE.with(|l| {
            if let Some(s) = l.borrow_mut().stack.as_mut() {
                s.index = at;
            }
        });
    }
    show(&state.borrow(), app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::browser::{chosen_frames, show_set};
    use crate::testing::{folder, settle, state_for, window};

    fn here() -> Gps {
        Gps::new(47.6553, -122.3035, None).unwrap()
    }

    /// A window of `n` frames, the first open, and its worker.
    fn open(n: usize) -> (App, Rc<Shared>, Rc<Worker>) {
        let app = window(n);
        let (state, worker) = state_for(&app, folder(n));
        app.invoke_select(0);
        (app, state, worker)
    }

    fn up(stack: &[i64], pinned: bool) {
        LIVE.with(|l| {
            l.borrow_mut().stack = Some(Stack {
                rows: stack.to_vec(),
                at: here(),
                index: 0,
                pinned,
            })
        });
    }

    /// A stack chosen: its card shows the active photo, and its arrows
    /// step the active photo through it, round at the ends, the set
    /// kept.
    #[test]
    fn the_arrows_step_the_active_photo_through_a_chosen_stack() {
        let (app, state, _worker) = open(3);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        up(&[0, 1, 2], true);
        show(&state.borrow(), &app);
        assert_eq!(
            (app.get_map_stack_count(), app.get_map_stack_index()),
            (3, 0)
        );
        assert!(app.get_map_stack_pinned());
        app.invoke_map_stack_stepped(1);
        {
            let st = state.borrow();
            assert_eq!(st.current, Some(1));
            assert_eq!(chosen_frames(&st), [0, 1, 2]);
        }
        assert_eq!((app.get_map_stack_index(), app.get_map_stack_row()), (1, 1));
        app.invoke_map_stack_stepped(-2);
        assert_eq!(state.borrow().current, Some(2));
        assert_eq!(chosen_frames(&state.borrow()), [0, 1, 2]);
        assert_eq!(app.get_map_stack_index(), 2);
    }

    /// A stack not chosen: its arrows turn the card through its photos
    /// and choose nothing.
    #[test]
    fn the_arrows_only_turn_a_hovered_stack_s_card() {
        let (app, state, _worker) = open(4);
        up(&[1, 2, 3], false);
        show(&state.borrow(), &app);
        assert_eq!(app.get_map_stack_row(), 1);
        app.invoke_map_stack_stepped(1);
        assert_eq!(app.get_map_stack_row(), 2);
        assert_eq!(state.borrow().current, Some(0));
        assert_eq!(chosen_frames(&state.borrow()), [0]);
        app.invoke_map_stack_stepped(2);
        assert_eq!(app.get_map_stack_row(), 1, "round at the end");
    }

    /// A card up from a hover goes when the pointer has left the stack
    /// and the card; a pinned one stays.
    #[test]
    fn a_hovered_card_goes_when_left_and_a_pinned_one_stays() {
        let (app, state, _worker) = open(3);
        up(&[1, 2], false);
        show(&state.borrow(), &app);
        app.invoke_map_stack_left();
        assert_eq!(app.get_map_stack_count(), 0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
        }
        up(&[0, 1], true);
        show(&state.borrow(), &app);
        app.invoke_map_stack_left();
        assert_eq!(app.get_map_stack_count(), 2, "pinned, it stays");
        // The active photo out of the stack: the pinned card goes.
        app.invoke_select(2);
        show(&state.borrow(), &app);
        assert_eq!(app.get_map_stack_count(), 0);
    }

    /// A click on a stack chooses it; a second, on the stack chosen,
    /// pins its card up.
    #[test]
    fn a_second_click_on_a_chosen_stack_pins_its_card() {
        let (app, state, _worker) = open(3);
        clicked(&state, &app, vec![2, 1], false);
        assert_eq!(chosen_frames(&state.borrow()), [1, 2]);
        assert!(is_set(&state.borrow(), &[1, 2]));
        assert_eq!(app.get_map_stack_count(), 0, "no card from one click");
        // No map is drawn in a test, so the stack's spot is the pins'
        // and there are none: the card is put up by hand.
        up(&[1, 2], false);
        clicked(&state, &app, vec![1, 2], false);
        assert!(LIVE.with(|l| l.borrow().stack.as_ref().is_some_and(|s| s.pinned)));
        assert!(app.get_map_stack_pinned());
        settle(&app);
        end(&app);
    }

    /// A lone pin is a stack of one: a click chooses its photo alone, a
    /// second pins its card up, which stays off the pin until another
    /// photo is the active one.
    #[test]
    fn a_second_click_on_a_chosen_pin_pins_its_card() {
        let (app, state, _worker) = open(3);
        clicked(&state, &app, vec![1], false);
        assert_eq!(chosen_frames(&state.borrow()), [1]);
        assert!(is_set(&state.borrow(), &[1]));
        assert_eq!(app.get_map_stack_count(), 0, "no card from one click");
        up(&[1], false);
        clicked(&state, &app, vec![1], false);
        assert!(app.get_map_stack_pinned());
        assert_eq!(app.get_map_stack_count(), 1);
        app.invoke_map_stack_left();
        assert_eq!(app.get_map_stack_count(), 1, "pinned, it stays");
        app.invoke_select(2);
        show(&state.borrow(), &app);
        assert_eq!(app.get_map_stack_count(), 0);
        // One of several chosen: a click makes it the only one, no card.
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
        }
        assert!(!is_set(&state.borrow(), &[1]));
        settle(&app);
        end(&app);
    }

    fn pin(row: i64) -> Pin {
        Pin {
            id: row,
            key: row,
            at: here(),
            selected: false,
            current: false,
            faded: false,
        }
    }

    /// A position taken off takes its photo off the card: the stack's
    /// card keeps the rest, and goes when fewer than two are left; a
    /// lone pin's card goes with its pin.
    #[test]
    fn a_removed_position_leaves_the_cards() {
        let (app, state, _worker) = open(4);
        up(&[1, 2, 3], false);
        show(&state.borrow(), &app);
        kept(&app, &[pin(0), pin(1), pin(2), pin(3)]);
        assert_eq!(
            LIVE.with(|l| l.borrow().stack.as_ref().unwrap().rows.clone()),
            [1, 2, 3]
        );
        kept(&app, &[pin(0), pin(1), pin(3)]);
        show(&state.borrow(), &app);
        assert_eq!(
            LIVE.with(|l| l.borrow().stack.as_ref().unwrap().rows.clone()),
            [1, 3]
        );
        assert_eq!(app.get_map_stack_count(), 2);
        kept(&app, &[pin(0), pin(3)]);
        assert!(LIVE.with(|l| l.borrow().stack.is_none()));
        assert_eq!(app.get_map_stack_count(), 0);
        app.set_map_hover_row(0);
        kept(&app, &[pin(0)]);
        assert_eq!(app.get_map_hover_row(), 0);
        kept(&app, &[]);
        assert_eq!(app.get_map_hover_row(), -1);
    }

    /// A click on a stack card's arrow reaches it: the card is the map's
    /// topmost, and its clicks are its own.
    #[test]
    fn a_click_on_an_arrow_steps_and_the_card_stays() {
        let (app, state, _worker) = open(3);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        app.set_map_open(true);
        settle(&app);
        // The card isn't drawn over the question of online maps.
        app.set_map_consent_asked(false);
        up(&[0, 1, 2], true);
        show(&state.borrow(), &app);
        app.set_map_stack_x(300.0);
        app.set_map_stack_y(300.0);
        let next = crate::testing::all_by_id(&app, "MapFrameCard::next")
            .into_iter()
            .next()
            .expect("the arrow");
        let (at, size) = (next.absolute_position(), next.size());
        let middle = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        {
            use slint::platform::{PointerEventButton, WindowEvent};
            let send = |e| app.window().dispatch_event(e);
            send(WindowEvent::PointerMoved { position: middle });
            send(WindowEvent::PointerPressed {
                position: middle,
                button: PointerEventButton::Left,
            });
            send(WindowEvent::PointerReleased {
                position: middle,
                button: PointerEventButton::Left,
            });
        }
        assert_eq!(state.borrow().current, Some(1));
        assert_eq!(app.get_map_stack_count(), 3, "the card stays");
        end(&app);
    }

    /// A stack card's photo frame is one height whatever the photo's
    /// shape (§1018): stepping from a wide photo to a tall one, and to
    /// one with no exposure line, leaves the arrows where they were.
    #[test]
    fn the_card_holds_its_height_through_a_stack() {
        let (app, state, _worker) = open(3);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1, 2];
            show_set(&mut st, &app);
        }
        app.set_map_open(true);
        settle(&app);
        app.set_map_consent_asked(false);
        {
            let mut st = state.borrow_mut();
            for (c, (w, h)) in [(0, (300, 200)), (1, (200, 300)), (2, (100, 100))] {
                st.views.thumb_base[c] = Some((w, h, vec![0; (w * h * 3) as usize]));
            }
        }
        up(&[0, 1, 2], true);
        show(&state.borrow(), &app);
        app.set_map_stack_x(300.0);
        app.set_map_stack_y(400.0);
        let at = |app: &App| {
            let next = crate::testing::all_by_id(app, "MapFrameCard::next")
                .into_iter()
                .next()
                .expect("the arrow");
            next.absolute_position()
        };
        let mut seen = Vec::new();
        for row in 0..3 {
            app.set_map_stack_index(row);
            app.set_map_stack_row(row);
            super::super::stack_picture(&state.borrow(), &app, None);
            settle(&app);
            seen.push(at(&app));
        }
        assert!(seen.iter().all(|p| *p == seen[0]), "{seen:?}");
        assert_eq!(
            app.get_map_stack_picture().size().width,
            100,
            "the last photo's"
        );
        end(&app);
    }
}
