use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;
use slint::platform::Key;

use crate::App;
use crate::testing::{folder, press, settle, state_for, window};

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

/// The scopes' picker open over a frame on Develop.
fn scope_menu() -> App {
    let app = window(1);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (_state, _worker) = state_for(&app, folder(1));
    app.invoke_select(0);
    // What startup offers.
    let scopes: Vec<slint::SharedString> =
        ["RGB", "Wave", "Parade", "Vector"].map(Into::into).to_vec();
    app.set_scopes(slint::ModelRc::new(slint::VecModel::from(scopes)));
    let drop = ElementHandle::find_by_element_id(&app, "PanelHead::scope-drop")
        .next()
        .expect("the scopes' picker");
    drop.invoke_accessible_default_action();
    settle(&app);
    app
}

#[test]
fn a_dropdown_opens_a_menu_drawn_in_the_window_with_its_choice_checked() {
    let app = scope_menu();
    let words = row_words(&app);
    assert_eq!(words.len(), 4, "{words:?}");
    assert!(words.iter().any(|w| w == "Wave"), "{words:?}");
    let checked: Vec<bool> = rows(&app)
        .iter()
        .map(|r| r.accessible_checked().unwrap_or(false))
        .collect();
    assert_eq!(
        checked.iter().filter(|c| **c).count(),
        1,
        "the scope in use"
    );
    assert!(checked[words.iter().position(|w| w == "RGB").unwrap()]);
}

#[test]
fn a_rows_click_chooses_and_shuts_the_menu() {
    let app = scope_menu();
    let wave = rows(&app)
        .into_iter()
        .find(|r| r.accessible_label().as_deref() == Some("Wave"))
        .expect("Wave");
    wave.invoke_accessible_default_action();
    settle(&app);
    assert_eq!(app.get_scope(), "Wave");
    assert!(rows(&app).is_empty(), "shut");
}

#[test]
fn down_and_return_choose_by_the_keys_and_esc_shuts() {
    let app = scope_menu();
    let words = row_words(&app);
    // Down to the first row, then to the second.
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::Return);
    settle(&app);
    assert_eq!(app.get_scope(), words[1].as_str());
    assert!(rows(&app).is_empty(), "shut by the choice");

    let drop = ElementHandle::find_by_element_id(&app, "PanelHead::scope-drop")
        .next()
        .unwrap();
    drop.invoke_accessible_default_action();
    settle(&app);
    assert_eq!(rows(&app).len(), 4);
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by Esc");
    assert_eq!(app.get_scope(), words[1].as_str(), "nothing chosen");
}

/// The menus drawn in software for the change's screenshots: with
/// `GREYCARD_MENU_CAPTURES` set to a folder, the strip's source menu,
/// the scopes' picker, and the frame menu with a submenu open, at the
/// strip and in the window's middle.
#[test]
#[ignore = "draws screenshots; run by hand"]
fn capture_the_menus() {
    let Some(dir) = std::env::var_os("GREYCARD_MENU_CAPTURES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    crate::testing::drawing_backend();
    let app = window(3);
    app.window()
        .set_size(slint::LogicalSize::new(1512.0, 945.0));
    let (_state, _worker) = state_for(&app, folder(3));
    app.invoke_select(0);
    let scopes: Vec<slint::SharedString> =
        ["RGB", "Wave", "Parade", "Vector"].map(Into::into).to_vec();
    app.set_scopes(slint::ModelRc::new(slint::VecModel::from(scopes)));
    let recent: Vec<crate::RecentFolder> = [
        ("Downloads", "/Users/me/Downloads", false),
        ("Maple Pass - October 2024", "/Users/me/raw/maple", false),
        ("raw-examples", "/Users/me/Documents/raw-examples", true),
    ]
    .map(|(t, p, open)| crate::RecentFolder {
        title: t.into(),
        path: p.into(),
        open,
    })
    .to_vec();
    app.set_recent_folders(slint::ModelRc::new(slint::VecModel::from(recent)));
    let shot = |name: &str| {
        settle(&app);
        let s = app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(s.width(), s.height(), s.as_bytes().to_vec())
            .unwrap()
            .save(dir.join(format!("{name}.png")))
            .unwrap();
    };
    let open = |id: &str| {
        ElementHandle::find_by_element_id(&app, id)
            .next()
            .unwrap_or_else(|| panic!("no {id}"))
            .invoke_accessible_default_action();
        settle(&app);
    };
    open("StripBar::strip-source");
    shot("strip-source");
    press(&app, Key::Escape);
    open("PanelHead::scope-drop");
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::DownArrow);
    shot("scopes");
    press(&app, Key::Escape);
    let (x, y) = crate::testing::strip_cell(&app, 1);
    crate::testing::click_with(&app, slint::platform::PointerEventButton::Right, x, y);
    settle(&app);
    if let Some(sub) = ElementHandle::find_by_element_type_name(&app, "PopSub").next() {
        sub.invoke_accessible_default_action();
    }
    shot("frame-menu");
    press(&app, Key::Escape);
    settle(&app);
    // Away from the window's edges.
    crate::testing::click_with(
        &app,
        slint::platform::PointerEventButton::Right,
        600.0,
        200.0,
    );
    settle(&app);
    if let Some(sub) = ElementHandle::find_by_element_type_name(&app, "PopSub").next() {
        sub.invoke_accessible_default_action();
    }
    shot("frame-menu-middle");
}
