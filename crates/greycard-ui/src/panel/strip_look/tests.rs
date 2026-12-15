use i_slint_backend_testing::ElementHandle;
use slint::platform::PointerEventButton;

use super::*;
use crate::testing::{folder, state_for, window};
use crate::{Thumb, cells};

/// The window put in `tiling`.
fn lay(app: &App, tiling: Tiling) {
    app.global::<StripLook>().set_tiling(shown(tiling));
}

/// A window 1500 wide over `count` frames, its strip laid out.
fn strip(count: usize) -> App {
    let app = window(count);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    app
}

/// The window's `changed` handlers run, and the layout they ask for.
fn settle() {
    for _ in 0..10 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        slint::platform::update_timers_and_animations();
    }
}

/// How many of `id` are drawn with a size.
fn drawn(app: &App, id: &str) -> usize {
    ElementHandle::find_by_element_id(app, id)
        .filter(|e| e.size().width > 0.0 && e.size().height > 0.0)
        .count()
}

/// The row is laid out in the look the window has: tiles with the
/// lines chosen, or fitted, which has neither whatever is chosen.
#[test]
fn the_row_is_laid_out_in_the_windows_look() {
    let app = strip(4);
    assert_eq!(look(&app), strip::Look::default());
    let kept = settings::StripLook {
        layout: Tiling::Even,
        names: false,
        ratings: true,
        marks: false,
        dividers: false,
    };
    show(&app, kept);
    assert_eq!(
        look(&app),
        strip::Look::new(Tiling::Even, false, true).with_dividers(false)
    );
    assert_eq!(chosen(&app), kept);
    let kept = settings::StripLook {
        layout: Tiling::Fitted,
        ..kept
    };
    show(&app, kept);
    assert_eq!(look(&app), strip::Look::fitted().with_dividers(false));
    // The lines chosen are kept for the tiles' return.
    assert_eq!(chosen(&app), kept);
}

/// The strip is as tall as its look needs: each line put away gives
/// its 18 px to the viewport, a cell with no line takes 3 for a
/// label's band, and a fitted picture has no ring's room round it and
/// starts right under the bar.
#[test]
fn the_strip_is_as_tall_as_its_look_needs() {
    let app = strip(4);
    let (_state, _worker) = state_for(&app, folder(4));
    let look = app.global::<StripLook>();
    let all = app.get_strip_h();
    let foot = all - 4.0 - 18.0 - (strip::PHOTO + 2.0 * strip::RING) - 18.0;
    assert!(foot >= 12.0, "{foot}");
    assert_eq!(app.get_strip_photo_top(), 4.0 + 18.0 + strip::RING);
    look.set_ratings(false);
    assert_eq!(app.get_strip_h(), all - 18.0);
    look.set_names(false);
    assert_eq!(app.get_strip_h(), all - 36.0 + 3.0);
    assert_eq!(app.get_strip_photo_top(), 4.0 + strip::RING);
    lay(&app, Tiling::Fitted);
    assert_eq!(app.get_strip_h(), strip::PHOTO + 3.0 + foot);
    assert_eq!(app.get_strip_photo_top(), 0.0);
    // The lines chosen add nothing to a fitted strip.
    look.set_names(true);
    look.set_ratings(true);
    assert_eq!(app.get_strip_h(), strip::PHOTO + 3.0 + foot);
    lay(&app, Tiling::Shaped);
    assert_eq!(app.get_strip_h(), all);
}

/// A cell draws the lines its look has and no others, and the cells
/// are where the layout of that look puts them, a divider apart:
/// tiles from the pad, fitted pictures from the row's start.
#[test]
fn a_cell_draws_the_lines_its_look_has() {
    let app = strip(6);
    let (_state, _worker) = state_for(&app, folder(6));
    let look = app.global::<StripLook>();
    settle();
    let cells_drawn = drawn(&app, "Filmstrip::cell");
    assert_eq!(cells_drawn, 6);
    assert_eq!(drawn(&app, "Filmstrip::name-text"), 6);
    assert_eq!(drawn(&app, "Filmstrip::strip-stack"), 0, "no stack");
    let lefts = |app: &App| {
        let mut xs: Vec<(f32, f32)> = ElementHandle::find_by_element_id(app, "Filmstrip::cell")
            .map(|e| (e.absolute_position().x, e.size().width))
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        xs
    };
    let placed = |app: &App| {
        let layout = cells::strip_layout(app);
        (0..6)
            .map(|row| {
                let (left, width) = layout.place(row).unwrap();
                (app.get_edge_l() + left, width)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(lefts(&app), placed(&app));
    assert_eq!(lefts(&app)[1].0 - lefts(&app)[0].0, 141.0 + strip::DIVIDER);
    look.set_names(false);
    settle();
    assert_eq!(drawn(&app, "Filmstrip::name-text"), 0);
    assert_eq!(drawn(&app, "Filmstrip::cell"), 6);
    look.set_names(true);
    lay(&app, Tiling::Fitted);
    settle();
    assert_eq!(drawn(&app, "Filmstrip::name-text"), 0);
    assert_eq!(
        ElementHandle::find_by_element_id(&app, "Filmstrip::strip-stars").count(),
        0
    );
    assert_eq!(lefts(&app), placed(&app));
    assert_eq!(lefts(&app)[0], (app.get_edge_l(), 137.0));
    assert_eq!(lefts(&app)[1].0 - lefts(&app)[0].0, 137.0 + strip::DIVIDER);
    look.set_dividers(false);
    settle();
    assert_eq!(lefts(&app), placed(&app));
    assert_eq!(lefts(&app)[1].0 - lefts(&app)[0].0, 137.0);
}

/// With no bottom line a rating and a flag are read on the picture,
/// the stars as a count, and a frame with neither shows nothing there.
#[test]
fn a_rating_is_read_on_the_picture_where_its_line_is_away() {
    let app = strip(3);
    cells::set_rows(
        &app,
        (0..3)
            .map(|i| Thumb {
                name: "IMG_0000.CR3".into(),
                image: slint::Image::default(),
                rating: if i == 1 { 4 } else { 0 },
                flag: if i == 1 { 1 } else { 0 },
                ..Default::default()
            })
            .collect(),
    );
    let (_state, _worker) = state_for(&app, folder(3));
    let look = app.global::<StripLook>();
    settle();
    let marks = |app: &App| {
        ElementHandle::find_by_element_id(app, "Filmstrip::over-marks")
            .filter(|e| e.size().width > 0.0)
            .map(|e| {
                (
                    e.absolute_position().x,
                    e.size().width,
                    e.accessible_label().unwrap_or_default().to_string(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert!(marks(&app).is_empty(), "the bottom line holds them");
    for fitted in [false, true] {
        lay(
            &app,
            if fitted {
                Tiling::Fitted
            } else {
                Tiling::Shaped
            },
        );
        look.set_ratings(false);
        settle();
        let said = marks(&app);
        assert_eq!(said.len(), 1, "{said:?}");
        let (x, width, label) = &said[0];
        assert_eq!(label, "4 stars, pick");
        // On the second frame's picture, and narrow enough for the
        // narrowest the strip draws.
        let layout = cells::strip_layout(&app);
        let (left, _) = layout.place(1).unwrap();
        let (inset, photo, _) = layout.photo(1).unwrap();
        let ring = look.get_ring();
        let picture = app.get_edge_l() + left + inset + ring;
        assert!(*x >= picture && x + width <= picture + photo, "{said:?}");
        assert!(
            *width + 4.0 <= strip::photo_width(10.0, strip::PHOTO),
            "{width}"
        );
    }
}

/// Another look is another layout of the row: the selected frame
/// stays where it was on screen, as under a late shape.
#[test]
fn another_look_keeps_the_selected_frame_where_it_was() {
    let app = strip(200);
    let (state, _worker) = state_for(&app, folder(200));
    let look = app.global::<StripLook>();
    state.borrow_mut().current = Some(100);
    app.set_selected(100);
    crate::testing::press(&app, slint::platform::Key::Shift);
    settle();
    let at = |app: &App| cells::strip_layout(app).place(100).unwrap().0 - app.get_strip_scroll();
    let was = at(&app);
    assert!(app.get_strip_scroll() > 0.0);
    assert!(was > 0.0 && was < app.get_strip_view(), "{was}");
    lay(&app, Tiling::Fitted);
    settle();
    assert_eq!(at(&app), was, "to fitted");
    lay(&app, Tiling::Shaped);
    look.set_names(false);
    settle();
    assert_eq!(at(&app), was, "back to tiles");
}

/// A right-click on the strip's bar lists the two layouts, the three
/// things a cell may show and the way to shut the strip. Under Fitted
/// the tiles' two lines stay listed, greyed and as they were chosen.
#[test]
fn the_bars_menu_chooses_the_look() {
    let app = strip(6);
    let (_state, _worker) = state_for(&app, folder(6));
    let look = app.global::<StripLook>();
    settle();
    let open = |app: &App| {
        let bar = ElementHandle::find_by_element_id(app, "StripBar::summary")
            .next()
            .expect("the bar's count");
        let (at, size) = (bar.absolute_position(), bar.size());
        crate::testing::click_with(
            app,
            PointerEventButton::Right,
            at.x + size.width - 4.0,
            at.y + size.height / 2.0,
        );
        crate::testing::menu_entries(app)
    };
    let said = |entries: &[ElementHandle]| {
        entries
            .iter()
            .map(|e| {
                (
                    e.accessible_label().unwrap_or_default().to_string(),
                    e.accessible_checked().unwrap_or(false),
                    e.accessible_enabled().unwrap_or(true),
                )
            })
            .collect::<Vec<_>>()
    };
    let row = |name: &str, checked: bool, enabled: bool| (name.to_string(), checked, enabled);
    let entries = open(&app);
    assert_eq!(
        said(&entries),
        vec![
            row("Fixed tiles", false, true),
            row("Flexible tiles", true, true),
            row("Edge-to-edge", false, true),
            row("File names", true, true),
            row("Ratings and flags", true, true),
            row("Photo badges", true, true),
            row("Divider lines", true, true),
            row("Hide filmstrip", false, true),
        ]
    );
    entries[4].invoke_accessible_default_action();
    settle();
    assert!(!look.get_ratings());
    assert_eq!(
        super::look(&app),
        strip::Look::new(Tiling::Shaped, true, false)
    );
    let entries = open(&app);
    entries[0].invoke_accessible_default_action();
    settle();
    assert_eq!(
        super::look(&app),
        strip::Look::new(Tiling::Even, true, false)
    );
    let entries = open(&app);
    entries[2].invoke_accessible_default_action();
    settle();
    assert!(look.get_fitted());
    assert_eq!(super::look(&app), strip::Look::fitted());
    let entries = open(&app);
    assert_eq!(
        said(&entries),
        vec![
            row("Fixed tiles", false, true),
            row("Flexible tiles", false, true),
            row("Edge-to-edge", true, true),
            // Edge-to-edge has no names, and its ratings and flags
            // always show, on the picture: both greyed, whatever the
            // tiles' choice.
            row("File names", false, false),
            row("Ratings and flags", true, false),
            row("Photo badges", true, true),
            row("Divider lines", true, true),
            row("Hide filmstrip", false, true),
        ]
    );
    entries[5].invoke_accessible_default_action();
    settle();
    assert!(!look.get_marks());
    assert!(look.get_fitted());
    let entries = open(&app);
    entries[6].invoke_accessible_default_action();
    settle();
    assert!(!look.get_dividers());
    assert_eq!(
        super::look(&app),
        strip::Look::fitted().with_dividers(false)
    );
    // Back in tiles the lines are as they were chosen: the name's on,
    // the rating's still off.
    let entries = open(&app);
    entries[1].invoke_accessible_default_action();
    settle();
    let entries = open(&app);
    assert_eq!(said(&entries)[3], row("File names", true, true));
    assert_eq!(said(&entries)[4], row("Ratings and flags", false, true));
}

/// Right-clicking a filmstrip thumbnail includes the Filmstrip submenu
/// in the frame menu so layout and display options are reachable there.
#[test]
fn a_thumbnail_right_click_offers_the_filmstrip_submenu() {
    let app = strip(4);
    let (_state, _worker) = state_for(&app, folder(4));
    settle();
    let cell = ElementHandle::find_by_element_id(&app, "Filmstrip::cell")
        .next()
        .expect("a filmstrip cell");
    let (at, size) = (cell.absolute_position(), cell.size());
    crate::testing::click_with(
        &app,
        PointerEventButton::Right,
        at.x + size.width / 2.0,
        at.y + size.height / 2.0,
    );
    let labels: Vec<String> = crate::testing::menu_entries(&app)
        .iter()
        .map(|e| e.accessible_label().unwrap_or_default().to_string())
        .collect();
    assert!(
        labels.iter().any(|l| l == "Filmstrip"),
        "expected Filmstrip submenu in {labels:?}"
    );
}
