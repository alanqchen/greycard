use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;
use slint::platform::Key;

use std::rc::Rc;

use slint::platform::PointerEventButton;

use crate::filter::Saved;
use crate::i18n::text;
use crate::testing::{click_with, folder, press, settle, state_for, window};
use crate::{App, Shared};

/// The rows of the menus up, in order: the window's own, not a
/// system menu's, so they are found as any element is.
fn rows(app: &App) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_type_name(app, "PopItem").collect()
}

fn row_words(app: &App) -> Vec<String> {
    rows(app)
        .iter()
        .map(|r| r.accessible_label().unwrap_or_default().to_string())
        .collect()
}

/// The Library filter's saved filters dropdown open over the grid,
/// with one filter saved beside No filter, which is on.
fn preset_menu() -> (App, Rc<Shared>) {
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (state, _worker) = state_for(&app, folder(3));
    {
        let mut st = state.borrow_mut();
        let night = Saved {
            text: "night".into(),
            ..Saved::default()
        };
        crate::panel::filter_presets::saved(&mut st, &app, "Night shots", night);
    }
    app.set_grid_open(true);
    settle(&app);
    open_presets(&app);
    (app, state)
}

fn open_presets(app: &App) {
    ElementHandle::find_by_element_id(app, "FilterPresets::preset-drop")
        .next()
        .expect("the saved filters' dropdown")
        .invoke_accessible_default_action();
    settle(app);
}

#[test]
fn a_dropdown_opens_a_menu_drawn_in_the_window_with_its_choice_checked() {
    let (app, _state) = preset_menu();
    let words = row_words(&app);
    assert_eq!(words, [text("No filter"), "Night shots".into()]);
    let checked: Vec<bool> = rows(&app)
        .iter()
        .map(|r| r.accessible_checked().unwrap_or(false))
        .collect();
    assert_eq!(checked, [true, false], "the filter on show");
}

#[test]
fn a_rows_click_chooses_and_shuts_the_menu() {
    let (app, state) = preset_menu();
    let night = rows(&app)
        .into_iter()
        .find(|r| r.accessible_label().as_deref() == Some("Night shots"))
        .expect("Night shots");
    night.invoke_accessible_default_action();
    settle(&app);
    assert_eq!(state.borrow().views.filter.text, "night");
    assert!(rows(&app).is_empty(), "shut");
}

#[test]
fn down_and_return_choose_by_the_keys_and_esc_shuts() {
    let (app, state) = preset_menu();
    // Down to the first row, then to the second.
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::Return);
    settle(&app);
    assert_eq!(state.borrow().views.filter.text, "night");
    assert!(rows(&app).is_empty(), "shut by the choice");

    open_presets(&app);
    assert_eq!(
        row_words(&app)[..2],
        [text("No filter"), "Night shots".into()],
        "open again"
    );
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by Esc");
    assert_eq!(state.borrow().views.filter.text, "night", "nothing chosen");

    // UpArrow from initial menu focus jumps straight to the last row.
    open_presets(&app);
    press(&app, Key::UpArrow);
    settle(&app);
    press(&app, Key::Return);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by Up+Return");
    assert_eq!(state.borrow().views.filter.text, "night");
}

/// A submenu opens with Right, closes back to its parent row with Left,
/// and closes together with its parent on Esc.
#[test]
fn submenu_opens_with_right_closes_with_left_and_esc_closes_all() {
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (_state, _worker) = state_for(&app, folder(3));
    app.invoke_select(0);
    settle(&app);
    let (x, y) = crate::testing::strip_cell(&app, 1);
    click_with(&app, PointerEventButton::Right, x, y);
    settle(&app);
    let parent_count = rows(&app).len();
    assert!(parent_count > 0);
    let first_sub = ElementHandle::find_by_element_type_name(&app, "PopSub")
        .next()
        .expect("frame menu has a submenu");
    first_sub.invoke_accessible_default_action();
    settle(&app);
    assert!(
        rows(&app).len() > parent_count,
        "submenu rows added beside parent menu"
    );
    // Left closes the submenu while keeping the parent menu open.
    press(&app, Key::LeftArrow);
    settle(&app);
    assert_eq!(rows(&app).len(), parent_count, "submenu closed by Left");
    // Right reopens it from the focused parent submenu row, and Esc closes both.
    press(&app, Key::RightArrow);
    settle(&app);
    assert!(rows(&app).len() > parent_count, "submenu reopened by Right");
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "Esc closes submenu and parent menu");
}

/// A text field's right-click menu is drawn in the window too, and
/// the selection the field had is still there for Copy after a pick:
/// the menu's taking the keys does not clear it.
#[test]
fn a_text_fields_right_click_menu_keeps_its_selection() {
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (_state, _worker) = state_for(&app, folder(3));
    app.set_grid_open(true);
    app.set_filter_text_open(true);
    app.global::<crate::FilterState>().set_text("harbor".into());
    settle(&app);
    let field = ElementHandle::find_by_element_id(&app, "FilterBar::field")
        .find(|e| e.size().height > 0.0)
        .expect("the filter's field");
    let (at, size) = (field.absolute_position(), field.size());
    let right_click = || {
        click_with(
            &app,
            PointerEventButton::Right,
            at.x + size.width / 2.0,
            at.y + size.height / 2.0,
        );
        settle(&app);
    };
    right_click();
    let words = row_words(&app);
    assert_eq!(
        words,
        ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"].map(text),
        "the field's menu"
    );
    let copy_on = |app: &App| {
        rows(app)
            .iter()
            .find(|r| r.accessible_label().as_deref() == Some(text("Copy").as_str()))
            .and_then(|r| r.accessible_enabled())
            .expect("Copy")
    };
    assert!(!copy_on(&app), "nothing selected");
    // Select All, the sixth row, by the keys.
    for _ in 0..6 {
        press(&app, Key::DownArrow);
    }
    press(&app, Key::Return);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by the pick");
    right_click();
    assert!(copy_on(&app), "the field's words still selected");
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by Esc");
}

fn point(app: &App, x: f32, y: f32) {
    app.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
    slint::platform::update_timers_and_animations();
}

/// The menus' cards up, bottom first: their places in the window and
/// sizes. A menu's popup covers the window, so an element's place in
/// it is its place in the window.
fn cards(app: &App) -> Vec<(slint::LogicalPosition, slint::LogicalSize)> {
    ElementHandle::find_by_element_id(app, "PopMenu::card")
        .map(|c| (c.absolute_position(), c.size()))
        .collect()
}

fn row_middle(app: &App, label: &str) -> (f32, f32) {
    let row = ElementHandle::find_by_accessible_label(app, label)
        .find(|e| matches!(e.type_name().as_deref(), Some("PopItem" | "PopSub")))
        .unwrap_or_else(|| panic!("no {label:?} row"));
    let (at, size) = (row.absolute_position(), row.size());
    (at.x + size.width / 2.0, at.y + size.height / 2.0)
}

fn frame_menu(width: f32) -> (App, Rc<Shared>, Rc<crate::worker::Worker>) {
    let app = window(3);
    app.window().set_size(slint::LogicalSize::new(width, 950.0));
    let (state, worker) = state_for(&app, folder(3));
    app.invoke_select(0);
    settle(&app);
    let (x, y) = crate::testing::strip_cell(&app, 1);
    click_with(&app, PointerEventButton::Right, x, y);
    settle(&app);
    (app, state, worker)
}

#[test]
fn a_menu_taller_than_the_window_scrolls_to_the_row_the_keys_reach() {
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (state, _worker) = state_for(&app, folder(3));
    {
        let mut st = state.borrow_mut();
        for i in 0..15 {
            let saved = Saved {
                text: format!("f{i:02}"),
                ..Saved::default()
            };
            crate::panel::filter_presets::saved(&mut st, &app, &format!("Filter {i:02}"), saved);
        }
    }
    app.set_grid_open(true);
    settle(&app);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 250.0));
    settle(&app);
    open_presets(&app);
    let [(at, size)] = cards(&app)[..] else {
        panic!("one menu up");
    };
    assert!(size.height <= 250.0 - 10.0 + 0.5, "cut: {size:?}");
    assert!(
        at.y >= 0.0 && at.y + size.height <= 250.5,
        "in the window: {at:?}"
    );
    // The search leaves out a row its menu's scroller hides.
    let last = |app: &App| {
        ElementHandle::find_by_accessible_label(app, "Filter 14")
            .next()
            .map(|row| (row.absolute_position().y, row.size().height))
    };
    assert_eq!(last(&app), None, "the last row starts out of view");

    press(&app, Key::UpArrow);
    let (top, high) = last(&app).expect("the last row in view");
    assert!(
        top >= at.y && top + high <= at.y + size.height + 0.5,
        "the last row scrolled into view: {top} + {high} in {at:?} {size:?}"
    );
    press(&app, Key::Return);
    settle(&app);
    assert_eq!(state.borrow().views.filter.text, "f14");
}

#[test]
fn a_submenu_opens_to_the_left_at_the_windows_right_edge() {
    for (width, right) in [(1500.0, true), (560.0, false)] {
        let (app, _state, _worker) = frame_menu(width);
        ElementHandle::find_by_element_type_name(&app, "PopSub")
            .next()
            .expect("frame menu has a submenu")
            .invoke_accessible_default_action();
        settle(&app);
        let [(menu_at, menu), (sub_at, sub)] = cards(&app)[..] else {
            panic!("a menu and its submenu up");
        };
        assert!(sub_at.x + sub.width <= width + 0.5, "in the window");
        if right {
            assert!(
                (sub_at.x - (menu_at.x + menu.width - 2.0)).abs() < 0.5,
                "right of the menu at {width}: {menu_at:?} {menu:?}, {sub_at:?} {sub:?}"
            );
        } else {
            assert!(
                (sub_at.x + sub.width - (menu_at.x + 2.0)).abs() < 0.5,
                "left of the menu at {width}: {menu_at:?} {menu:?}, {sub_at:?} {sub:?}"
            );
        }
    }
}

fn field_menu() -> (App, Rc<Shared>, Rc<crate::worker::Worker>) {
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (state, worker) = state_for(&app, folder(3));
    app.set_grid_open(true);
    app.set_filter_text_open(true);
    app.global::<crate::FilterState>().set_text("harbor".into());
    settle(&app);
    open_field_menu(&app);
    (app, state, worker)
}

fn open_field_menu(app: &App) {
    let field = ElementHandle::find_by_element_id(app, "FilterBar::field")
        .find(|e| e.size().height > 0.0)
        .expect("the filter's field");
    let (at, size) = (field.absolute_position(), field.size());
    click_with(
        app,
        PointerEventButton::Right,
        at.x + size.width / 2.0,
        at.y + size.height / 2.0,
    );
    settle(app);
}

fn copy_on(app: &App) -> bool {
    rows(app)
        .iter()
        .find(|r| r.accessible_label().as_deref() == Some(text("Copy").as_str()))
        .and_then(|r| r.accessible_enabled())
        .expect("Copy")
}

#[test]
fn the_keys_pass_over_rows_that_are_off() {
    let (app, _state, _worker) = field_menu();
    assert!(!copy_on(&app), "Cut and Copy off");
    // Undo, Redo, Paste, Select All.
    for _ in 0..4 {
        press(&app, Key::DownArrow);
    }
    press(&app, Key::Return);
    settle(&app);
    open_field_menu(&app);
    assert!(copy_on(&app), "Select All picked");
    press(&app, Key::Escape);
    settle(&app);

    let (app, _state, _worker) = field_menu();
    // Select All, Paste, Redo, Undo, and Undo again: none above it.
    for _ in 0..5 {
        press(&app, Key::UpArrow);
    }
    // Redo, Paste, Select All.
    for _ in 0..3 {
        press(&app, Key::DownArrow);
    }
    press(&app, Key::Return);
    settle(&app);
    open_field_menu(&app);
    assert!(copy_on(&app), "Select All picked");
}

#[test]
fn the_pointer_on_a_row_that_is_off_does_not_take_the_keys() {
    let (app, _state, _worker) = field_menu();
    press(&app, Key::DownArrow);
    let (x, y) = row_middle(&app, &text("Cut"));
    point(&app, x, y);
    // From Undo: Redo, then Paste, which with nothing copied does
    // nothing. From Cut it would be Paste, then Select All.
    press(&app, Key::DownArrow);
    press(&app, Key::DownArrow);
    press(&app, Key::Return);
    settle(&app);
    open_field_menu(&app);
    assert!(!copy_on(&app), "Select All not picked");
}

/// The `changed` handlers a pass-on sets off, each a turn of the loop:
/// the row's, then the shut submenu's.
fn turns() {
    for _ in 0..3 {
        slint::platform::update_timers_and_animations();
    }
}

fn left_click(app: &App, (x, y): (f32, f32)) {
    click_with(app, PointerEventButton::Left, x, y);
    turns();
}

fn wait(ms: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
    turns();
}

fn has_row(app: &App, label: &str) -> bool {
    row_words(app).iter().any(|w| w == label)
}

/// The frame menu with Rating's submenu opened by a click.
fn rating_open() -> (App, Rc<Shared>, Rc<crate::worker::Worker>) {
    let (app, state, worker) = frame_menu(1500.0);
    left_click(&app, row_middle(&app, &text("Rating")));
    assert!(has_row(&app, &text("No stars")), "Rating's submenu up");
    (app, state, worker)
}

#[test]
fn a_click_on_another_row_under_a_submenu_opens_its_submenu() {
    let (app, _state, _worker) = rating_open();
    left_click(&app, row_middle(&app, &text("Label")));
    assert!(has_row(&app, &text("Red")), "Label's submenu up");
    assert!(!has_row(&app, &text("No stars")), "Rating's shut");
    assert_eq!(cards(&app).len(), 2);
}

#[test]
fn a_click_on_a_row_under_a_submenu_picks_it() {
    let (app, _state, _worker) = rating_open();
    left_click(&app, row_middle(&app, &text("Pick")));
    settle(&app);
    assert!(rows(&app).is_empty(), "picked and shut");
}

/// The frame menu with Rating's submenu opened by a rest of the
/// pointer on its row, so not pinned.
fn rating_rested() -> (App, Rc<Shared>, Rc<crate::worker::Worker>) {
    rating_rested_in(1500.0)
}

fn rating_rested_in(width: f32) -> (App, Rc<Shared>, Rc<crate::worker::Worker>) {
    let (app, state, worker) = frame_menu(width);
    let rating = row_middle(&app, &text("Rating"));
    point(&app, rating.0, rating.1);
    wait(250);
    assert!(has_row(&app, &text("No stars")), "Rating's submenu up");
    (app, state, worker)
}

#[test]
fn a_rest_on_another_row_under_a_submenu_switches_and_a_pass_does_not() {
    let (app, _state, _worker) = rating_rested();
    // On the way to the submenu, slowly across Pick.
    let pick = row_middle(&app, &text("Pick"));
    for step in 0..6 {
        point(&app, pick.0 + step as f32 * 10.0, pick.1);
        wait(100);
    }
    assert!(
        has_row(&app, &text("No stars")),
        "nothing switched on the way"
    );
    let star = row_middle(&app, &text("No stars"));
    point(&app, star.0, star.1);
    wait(700);
    assert!(has_row(&app, &text("No stars")), "Rating's still up");

    // Straight down the menu, away from the submenu: Label's opens
    // after a submenu's rest.
    let label = row_middle(&app, &text("Label"));
    point(&app, label.0, label.1);
    wait(100);
    assert!(has_row(&app, &text("No stars")), "not at once");
    wait(150);
    assert!(has_row(&app, &text("Red")), "Label's submenu up");
    assert!(!has_row(&app, &text("No stars")), "Rating's shut");
}

/// At the window's right edge the submenu is left of its menu, and
/// the way to it is leftward.
#[test]
fn the_way_to_a_submenu_on_the_left_is_leftward() {
    let (app, _state, _worker) = rating_rested_in(560.0);
    let pick = row_middle(&app, &text("Pick"));
    for step in 0..6 {
        point(&app, pick.0 - step as f32 * 10.0, pick.1);
        wait(100);
    }
    assert!(
        has_row(&app, &text("No stars")),
        "nothing switched on the way"
    );
    // Rightward across the same row is away from it.
    for step in 0..6 {
        point(&app, pick.0 - 50.0 + step as f32 * 10.0, pick.1);
        wait(100);
    }
    assert!(!has_row(&app, &text("No stars")), "Rating's shut");
}

#[test]
fn a_stop_on_the_way_to_a_submenu_is_a_stop_on_the_row() {
    let (app, _state, _worker) = rating_rested();
    let pick = row_middle(&app, &text("Pick"));
    point(&app, pick.0, pick.1);
    point(&app, pick.0 + 10.0, pick.1);
    // Still taken as on its way.
    wait(250);
    assert!(has_row(&app, &text("No stars")), "Rating's up yet");
    // The stop seen, then the moment a submenu stays after it.
    wait(100);
    assert!(has_row(&app, &text("No stars")), "and through the moment");
    wait(350);
    assert!(!has_row(&app, &text("No stars")), "Rating's shut");
    assert!(has_row(&app, &text("Pick")), "its menu up");
}

#[test]
fn a_submenu_stays_a_moment_for_the_pointer_to_come_back() {
    let (app, _state, _worker) = rating_rested();
    // Down to Pick, not toward the submenu.
    let rating = row_middle(&app, &text("Rating"));
    let pick = row_middle(&app, &text("Pick"));
    point(&app, rating.0, pick.1);
    wait(200);
    assert!(has_row(&app, &text("No stars")), "up through the moment");
    let star = row_middle(&app, &text("No stars"));
    point(&app, star.0, star.1);
    wait(600);
    assert!(has_row(&app, &text("No stars")), "kept by coming back");

    point(&app, rating.0, pick.1);
    wait(350);
    assert!(!has_row(&app, &text("No stars")), "shut after the moment");
    assert!(has_row(&app, &text("Pick")), "its menu up");
}

#[test]
fn a_clicked_submenu_is_pinned_until_another_row_is_clicked() {
    let (app, _state, _worker) = rating_open();
    let label = row_middle(&app, &text("Label"));
    point(&app, label.0, label.1);
    wait(700);
    assert!(has_row(&app, &text("No stars")), "Rating's pinned");
    assert!(!has_row(&app, &text("Red")), "Label's not opened beside it");
    let pick = row_middle(&app, &text("Pick"));
    point(&app, pick.0, pick.1);
    wait(700);
    assert!(has_row(&app, &text("No stars")), "nor shut by a plain row");

    // A click on Label's row moves the pin to its submenu.
    left_click(&app, label);
    assert!(has_row(&app, &text("Red")), "Label's submenu up");
    assert!(!has_row(&app, &text("No stars")), "Rating's shut");
    let rating = row_middle(&app, &text("Rating"));
    point(&app, rating.0, rating.1);
    wait(700);
    assert!(has_row(&app, &text("Red")), "Label's pinned in its turn");
}

#[test]
fn a_click_on_its_row_pins_a_submenu_the_pointer_opened() {
    let (app, _state, _worker) = rating_rested();
    left_click(&app, row_middle(&app, &text("Rating")));
    assert!(has_row(&app, &text("No stars")), "still up");
    let label = row_middle(&app, &text("Label"));
    point(&app, label.0, label.1);
    wait(700);
    assert!(has_row(&app, &text("No stars")), "Rating's pinned");
    assert!(!has_row(&app, &text("Red")));
}

#[test]
fn a_submenu_the_keys_opened_is_pinned() {
    let (app, _state, _worker) = frame_menu(1500.0);
    let rating = row_middle(&app, &text("Rating"));
    point(&app, rating.0, rating.1);
    press(&app, Key::RightArrow);
    settle(&app);
    turns();
    assert!(has_row(&app, &text("No stars")), "Rating's submenu up");
    let label = row_middle(&app, &text("Label"));
    point(&app, label.0, label.1);
    wait(700);
    assert!(has_row(&app, &text("No stars")), "Rating's pinned");
    assert!(!has_row(&app, &text("Red")));
}

#[test]
fn a_click_outside_the_menus_shuts_them_all() {
    let (app, _state, _worker) = rating_open();
    let [(menu_at, menu), (sub_at, sub)] = cards(&app)[..] else {
        panic!("a menu and its submenu up");
    };
    let x = sub_at.x.max(menu_at.x) + sub.width.max(menu.width) + 20.0;
    let y = menu_at.y + 10.0;
    assert!(x < 1500.0, "room right of the menus");
    left_click(&app, (x, y));
    assert!(rows(&app).is_empty(), "both shut");
}

/// The strip's filter popover holds the saved filters' dropdown. An
/// element in a popover is placed from the popover's corner, and the
/// menu is placed in the window, so it opens under its button and not
/// that far from the window's corner.
#[test]
fn a_dropdown_in_a_popover_opens_its_menu_under_its_button() {
    use i_slint_core::window::PopupWindowLocation;
    use slint::private_unstable_api::re_exports::WindowInner;
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (_state, _worker) = state_for(&app, folder(3));
    settle(&app);
    ElementHandle::find_by_element_id(&app, "StripFilter::filter-btn")
        .next()
        .expect("the strip's filter button")
        .invoke_accessible_default_action();
    settle(&app);
    let popover = WindowInner::from_pub(app.window())
        .active_popups()
        .iter()
        .map(|p| match &p.location {
            PopupWindowLocation::ChildWindow(at) => (at.x, at.y),
            PopupWindowLocation::TopLevel(_) => panic!("a popover in a window of its own"),
        })
        .next_back()
        .expect("the filter popover up");
    assert!(popover.0 > 200.0 && popover.1 > 200.0, "{popover:?}");
    let drop = ElementHandle::find_by_element_id(&app, "FilterPresets::preset-drop")
        .next()
        .expect("the saved filters' dropdown");
    let (at, size) = (drop.absolute_position(), drop.size());
    let (left, top) = (popover.0 + at.x, popover.1 + at.y);
    drop.invoke_accessible_default_action();
    settle(&app);
    let [(card_at, card)] = cards(&app)[..] else {
        panic!("one menu up");
    };
    assert!(
        card_at.x < left + size.width && card_at.x + card.width > left,
        "under its button: the card {card_at:?} {card:?}, the button at {left}, {top}, {size:?}"
    );
    assert!(
        (card_at.y - (top + size.height)).abs() < 12.0,
        "at its button's foot: the card {card_at:?}, the button at {left}, {top}, {size:?}"
    );
    // Shut by Esc, the popover left up.
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty());
    assert_eq!(WindowInner::from_pub(app.window()).active_popups().len(), 1);
}

#[test]
fn metadata_presets_dropdown_opens_under_section_header() {
    use slint::Model;
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (_state, _worker) = state_for(&app, folder(3));
    app.set_library_right_away(false);
    app.set_grid_open(true);
    app.invoke_select(0);
    settle(&app);

    // Beside the grid, METADATA's Presets is the one header action
    // drawn as a chip.
    let find_presets_btn = |app: &App| {
        let mut chips: Vec<_> = crate::testing::all_by_id(app, "Section::action-chip")
            .into_iter()
            .filter(|e| e.size().width > 0.0 && e.size().height > 0.0)
            .collect();
        assert_eq!(chips.len(), 1, "one header action beside the grid");
        chips.remove(0)
    };

    for collapsed in [false, true] {
        app.set_collapsed_metadata(collapsed);
        wait(200);
        settle(&app);
        let btn = find_presets_btn(&app);
        let (btn_at, btn_size) = (btn.absolute_position(), btn.size());
        btn.invoke_accessible_default_action();
        settle(&app);
        // When collapsed, fold-box clips the menu's declaring element so
        // ElementHandle skips its popup; read the card's window rect from
        // MenuState.cards[0] (and cross-check via ElementHandle when open).
        let card = app
            .global::<crate::MenuState>()
            .get_cards()
            .row_data(0)
            .expect("root menu card recorded");
        if !collapsed {
            let [(card_at, card_size)] = cards(&app)[..] else {
                panic!("one menu up");
            };
            assert!((card.x - card_at.x).abs() < 0.5 && (card.y - card_at.y).abs() < 0.5);
            assert!(
                (card.width - card_size.width).abs() < 0.5
                    && (card.height - card_size.height).abs() < 0.5
            );
        }
        assert!(
            card.x < btn_at.x + btn_size.width && card.x + card.width > btn_at.x,
            "horizontally aligned with Presets button (collapsed={collapsed}): card ({}, {}, {}, {}), button {btn_at:?} {btn_size:?}",
            card.x,
            card.y,
            card.width,
            card.height
        );
        assert!(
            (card.y - (btn_at.y + btn_size.height)).abs() < 12.0,
            "anchored under Presets button (collapsed={collapsed}): card y={}, button {btn_at:?} {btn_size:?}",
            card.y
        );
        press(&app, Key::Escape);
        settle(&app);
        assert!(rows(&app).is_empty());
    }
}
