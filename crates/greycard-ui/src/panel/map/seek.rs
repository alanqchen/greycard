//! A frame chosen in the strip, shown on the map: a click or an arrow
//! brings its pin to the map's middle, a double-click closer as well.
//!
//! A pin already well in view is left where it is, unless a
//! double-click zooms. A zoom happens only from far out, to about a
//! neighbourhood; closer than a city, the double-click keeps the zoom
//! and only brings the pin in. The move glides, unless it is too far for
//! a glide to be followed, when it jumps.
//!
//! How far a move is, is how far it looks: its length in screens as
//! van Wijk and Nuij's smooth zoom-and-pan measures it, the path the
//! map's own flight takes. A pan counts in screens at the zoom it starts
//! from, so the same ground is further zoomed in, and each level zoomed
//! adds about half a screen.

use std::time::Duration;

use greycard_map::{Camera, Gps};
use slint::ComponentHandle;

use super::{LIVE, known_position, with_view};
use crate::{App, Shared};

/// How far in from the map's edges a pin must be to count as in view,
/// in logical pixels: clear of the controls and the chip floating over
/// the map, and not hard against its edge.
const INSET: f64 = 56.0;
/// A double-click from further out than this zooms in.
const FAR: f64 = 12.0;
/// The zoom a double-click comes in to: about a neighbourhood.
const NEAR: f64 = 15.0;
/// The longest move that glides, in screens; a longer one jumps.
const MOST: f64 = 3.5;
/// A glide's time: the shortest, and how much more each screen of it
/// takes.
const QUICKEST: Duration = Duration::from_millis(300);
const PER_SCREEN: Duration = Duration::from_millis(100);
/// The smooth zoom-and-pan's ρ, as the map's own flight has it.
const RHO: f64 = 1.42;

/// How the map is to move to show a pin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Move {
    /// Over this long, flying where it zooms (`true`).
    Glide(Camera, Duration, bool),
    /// At once: too far to glide.
    Jump(Camera),
}

/// The move to show the pin at `to`, which the map draws at `at` (its
/// logical pixels) looking at `now` from a `w`×`h` view; `closer` for
/// a double-click. None where the pin is already in view and nothing
/// zooms.
pub(super) fn plan(
    now: Camera,
    (w, h): (f64, f64),
    at: (f64, f64),
    to: Gps,
    closer: bool,
) -> Option<Move> {
    let zoom = if closer && now.zoom < FAR {
        NEAR
    } else {
        now.zoom
    };
    let zooms = zoom > now.zoom;
    let inside = (INSET..=w - INSET).contains(&at.0) && (INSET..=h - INSET).contains(&at.1);
    if inside && !zooms {
        return None;
    }
    let screen = w.max(h).max(1.0);
    let off = (at.0 - w / 2.0).hypot(at.1 - h / 2.0) / screen;
    let length = screens(off, zoom - now.zoom);
    let camera = Camera {
        lat: to.lat,
        lon: to.lon,
        zoom,
    };
    Some(if !length.is_finite() || length > MOST {
        Move::Jump(camera)
    } else {
        Move::Glide(camera, QUICKEST + PER_SCREEN.mul_f64(length), zooms)
    })
}

/// The length in screens of a move `off` screens across that zooms in
/// `levels`: van Wijk and Nuij's path length, with the flight's ρ. A
/// move that only pans is as long as its pan.
fn screens(off: f64, levels: f64) -> f64 {
    let (w0, w1) = (1.0, 0.5f64.powf(levels));
    if levels.abs() < 1e-9 {
        return off;
    }
    if off < 1e-9 {
        return (w1 / w0).ln().abs() / RHO;
    }
    let r2 = RHO * RHO;
    let b = |wi: f64, sign: f64| {
        (w1 * w1 - w0 * w0 + sign * r2 * r2 * off * off) / (2.0 * wi * r2 * off)
    };
    let r = |b: f64| ((b * b + 1.0).sqrt() - b).ln();
    (r(b(w1, -1.0)) - r(b(w0, 1.0))) / RHO
}

/// Shows browser row `row`'s pin, as [`plan`] says; nothing for a frame
/// with no position, or with the map not open.
pub(crate) fn go_to(st: &crate::State, app: &App, row: usize, closer: bool) {
    if !app.get_map_open() {
        return;
    }
    let Some(to) = st.views.shown.get(row).and_then(|&c| known_position(st, c)) else {
        return;
    };
    let planned = LIVE.with(|l| {
        let l = l.borrow();
        let v = l.view.as_ref()?;
        let (w, h) = v.size();
        let now = v.camera().ok()?;
        let at = v.point_of(to).ok()?;
        plan(now, (f64::from(w), f64::from(h)), at, to, closer)
    });
    match planned {
        Some(Move::Glide(camera, time, zooms)) => with_view(|v| v.glide(camera, time, zooms)),
        Some(Move::Jump(camera)) => with_view(|v| v.jump(camera)),
        None => {}
    }
}

pub(super) fn install(app: &App, state: &std::rc::Rc<Shared>) {
    let (state, app_weak) = (state.clone(), app.as_weak());
    app.on_map_go_to_frame(move |row, closer| {
        let (Some(app), Ok(row)) = (app_weak.upgrade(), usize::try_from(row)) else {
            return;
        };
        go_to(&state.borrow(), &app, row, closer);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (800.0, 600.0);
    const MIDDLE: (f64, f64) = (400.0, 300.0);
    const TO: Gps = Gps {
        lat: 48.85,
        lon: 2.35,
        alt: None,
    };

    fn at(zoom: f64) -> Camera {
        Camera {
            lat: 48.0,
            lon: 2.0,
            zoom,
        }
    }

    fn landing(m: Option<Move>) -> Option<Camera> {
        m.map(|m| match m {
            Move::Glide(c, ..) | Move::Jump(c) => c,
        })
    }

    #[test]
    fn a_pin_in_view_stays_where_it_is_for_a_click() {
        assert_eq!(plan(at(10.0), SIZE, (120.0, 500.0), TO, false), None);
        assert_eq!(
            plan(at(16.0), SIZE, MIDDLE, TO, true),
            None,
            "close enough already"
        );
    }

    #[test]
    fn a_pin_at_the_edge_or_out_of_view_comes_to_the_middle_at_the_same_zoom() {
        for pin in [
            (20.0, 300.0),
            (400.0, 590.0),
            (900.0, 300.0),
            (400.0, -40.0),
        ] {
            let m = plan(at(10.0), SIZE, pin, TO, false);
            assert!(matches!(m, Some(Move::Glide(..))), "{pin:?}: {m:?}");
            assert_eq!(
                landing(m),
                Some(Camera {
                    lat: TO.lat,
                    lon: TO.lon,
                    zoom: 10.0
                })
            );
        }
    }

    #[test]
    fn a_double_click_from_far_out_comes_in_close_even_to_a_pin_in_view() {
        let m = plan(at(10.0), SIZE, MIDDLE, TO, true);
        assert!(matches!(m, Some(Move::Glide(..))), "{m:?}");
        assert_eq!(landing(m).map(|c| c.zoom), Some(NEAR));
    }

    #[test]
    fn a_double_click_from_close_in_keeps_the_zoom_and_only_brings_the_pin_in() {
        assert_eq!(
            landing(plan(at(13.0), SIZE, (900.0, 300.0), TO, true)).map(|c| c.zoom),
            Some(13.0)
        );
        assert_eq!(
            landing(plan(at(17.0), SIZE, (900.0, 300.0), TO, true)).map(|c| c.zoom),
            Some(17.0)
        );
    }

    #[test]
    fn a_move_too_far_to_follow_jumps() {
        // Many screens across at the zoom it starts from.
        let far = plan(at(14.0), SIZE, (12_000.0, 300.0), TO, false);
        assert!(matches!(far, Some(Move::Jump(_))), "{far:?}");
        // The same ground zoomed out is a screen away, and glides.
        let near = plan(at(9.0), SIZE, (400.0 + 11_600.0 / 32.0, 300.0), TO, false);
        assert!(matches!(near, Some(Move::Glide(..))), "{near:?}");
        // From the whole world in to a street is too much zoom at once.
        let world = plan(at(2.0), SIZE, MIDDLE, TO, true);
        assert!(matches!(world, Some(Move::Jump(_))), "{world:?}");
    }

    #[test]
    fn a_longer_glide_takes_longer() {
        let time = |x| match plan(at(10.0), SIZE, (x, 300.0), TO, false) {
            Some(Move::Glide(_, t, _)) => t,
            m => panic!("{m:?}"),
        };
        assert!(time(1_000.0) < time(2_000.0));
        assert!(time(2_000.0) <= QUICKEST + PER_SCREEN.mul_f64(MOST));
    }

    /// Over the map, a click in the strip shows the frame's pin and a
    /// double-click shows it close, in place of Library's loupe.
    #[test]
    fn the_strip_over_the_map_goes_to_a_frames_pin() {
        use crate::testing::{folder, settle, state_for, window};
        use slint::platform::{PointerEventButton, WindowEvent};
        let app = window(3);
        let (_state, _worker) = state_for(&app, folder(3));
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        app.set_grid_open(true);
        app.set_map_open(true);
        settle(&app);
        app.set_map_consent_asked(false);
        settle(&app);
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        {
            let asked = asked.clone();
            app.on_map_go_to_frame(move |row, closer| asked.borrow_mut().push((row, closer)));
        }
        let strip =
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, "Filmstrip")
                .next()
                .expect("the strip");
        let (at, size) = (strip.absolute_position(), strip.size());
        let here = slint::LogicalPosition::new(at.x + 40.0, at.y + size.height / 2.0);
        let click = || {
            let send = |e| app.window().dispatch_event(e);
            send(WindowEvent::PointerMoved { position: here });
            send(WindowEvent::PointerPressed {
                position: here,
                button: PointerEventButton::Left,
            });
            send(WindowEvent::PointerReleased {
                position: here,
                button: PointerEventButton::Left,
            });
        };
        click();
        settle(&app);
        assert_eq!(*asked.borrow(), [(0, false)]);
        asked.borrow_mut().clear();
        i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(2));
        click();
        click();
        settle(&app);
        assert_eq!(
            asked.borrow().last(),
            Some(&(0, true)),
            "{:?}",
            asked.borrow()
        );
        assert!(app.get_grid_open(), "Library's loupe opened over the map");
    }

    #[test]
    fn a_path_is_as_long_as_its_pan_or_half_a_screen_a_level() {
        assert!((screens(2.0, 0.0) - 2.0).abs() < 1e-9);
        assert!((screens(0.0, 3.0) - 3.0 * 2f64.ln() / RHO).abs() < 1e-9);
        // A pan and a zoom together are more than the zoom alone.
        assert!(screens(1.0, 3.0) > screens(0.0, 3.0));
    }
}
