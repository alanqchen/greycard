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
