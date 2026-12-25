use super::*;
use crate::testing::{click_id, click_key, count_id, keyed, label_of, state_for, window};

const DUSK: &str = "version = 1\nname = \"Dusk\"\nappearance = \"dark\"\nbackground = \"#1a2230\"\naccent = \"#e8a15c\"\n\n[colors]\nborder = \"#ff0000\"\n";

/// A window with one theme, Dusk, in its themes folder.
fn with_dusk(scratch: &str) -> (greycard_core::testing::Scratch, App) {
    let dir = greycard_core::testing::Scratch::new(scratch);
    crate::settings::use_file(Some(dir.join("settings.json")));
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    std::fs::write(dir.join("themes").join("dusk.toml"), DUSK).unwrap();
    let app = window(0);
    crate::panel::themes::start(&app);
    (dir, app)
}

fn rgb(r: u8, g: u8, b: u8) -> slint::Color {
    slint::Color::from_rgb_u8(r, g, b)
}

fn row(app: &App, key: &str) -> crate::ThemeColorRow {
    app.global::<crate::ThemeEditorState>()
        .get_colors()
        .iter()
        .find(|row| row.key == key)
        .unwrap()
}

/// New theme... opens the editor on the colors in force, with
/// Settings put away. A color typed changes the window at once and
/// one that is no color changes nothing. Cancel puts the theme that
/// was in force back and writes nothing.
#[test]
fn a_new_theme_is_tried_on_the_window_and_cancel_drops_it() {
    let (dir, app) = with_dusk("theme-editor-new");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    let charcoal = (theme.get_surface(), theme.get_accent());
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    click_id(&app, "ThemeSection::theme-new-button");
    assert!(state.get_open());
    assert!(!app.get_settings_open());
    assert_eq!(count_id(&app, "ThemeEditor::editor-save"), 1);
    assert_eq!(
        label_of(&app, "ThemeEditorFloat::editor-title"),
        "New theme"
    );
    assert_eq!(state.get_name(), "");
    assert_eq!(state.get_appearance(), "Dark");
    assert_eq!((theme.get_surface(), theme.get_accent()), charcoal);
    assert!(!state.get_any_set());

    state.invoke_seed_typed("background".into(), "#000000".into());
    assert_eq!(theme.get_surface(), rgb(0, 0, 0));
    assert_eq!(state.get_background(), "#000000");
    state.invoke_seed_typed("background".into(), "#00".into());
    state.invoke_seed_typed("accent".into(), "#ff000080".into());
    assert_eq!(theme.get_surface(), rgb(0, 0, 0));
    assert_eq!(theme.get_accent(), charcoal.1);
    // Light on black has no room for dark words: it stays dark. On a
    // grey both kinds of words read on, it is the editor's word.
    state.set_appearance("Light".into());
    state.invoke_details_changed();
    assert!(!theme.get_light());
    state.invoke_seed_typed("background".into(), "#757575".into());
    assert!(theme.get_light());

    click_id(&app, "ThemeEditor::editor-cancel");
    assert!(!state.get_open());
    assert_eq!(count_id(&app, "ThemeEditor::editor-save"), 0);
    assert_eq!((theme.get_surface(), theme.get_accent()), charcoal);
    assert!(!theme.get_light());
    assert_eq!(app.get_theme(), "Charcoal");
    assert_eq!(std::fs::read_dir(dir.join("themes")).unwrap().count(), 1);
    crate::settings::use_file(None);
}

/// A color set under More colors is marked, a group's and a row's
/// Reset put it back, and a color set where it cannot be read is
/// said to have been moved. Save writes the file, shows the card and
/// puts the theme in force. A name another theme has is not saved.
#[test]
fn a_theme_is_saved_with_the_colors_set() {
    let (dir, app) = with_dusk("theme-editor-save");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    state.invoke_seed_typed("background".into(), "#101418".into());
    state.set_more_open(true);
    crate::testing::settle(&app);
    assert_eq!(count_id(&app, "ThemeEditor::color-reset"), 0);

    state.invoke_color_typed("section_header".into(), "#000000".into());
    state.invoke_color_typed("border".into(), "#00ff00".into());
    assert_eq!(theme.get_head(), rgb(0, 0, 0));
    assert!(row(&app, "section_header").set);
    assert!(row(&app, "section_header").group_set);
    assert!(!row(&app, "section_header").moved);
    assert!(!row(&app, "section_background").set);
    assert!(state.get_any_set());
    // Words the panel's own color cannot be read, and are moved.
    state.invoke_color_typed("text".into(), "#101418".into());
    assert!(row(&app, "text").moved);
    assert_ne!(theme.get_text(), rgb(0x10, 0x14, 0x18));
    // No opacity where the color takes none: not set.
    state.invoke_color_typed("border_strong".into(), "#00ff0080".into());
    assert!(!row(&app, "border_strong").set);

    crate::testing::settle(&app);
    // By the buttons, on the rows the window is tall enough to show.
    state.invoke_color_typed("window_background".into(), "#000000".into());
    crate::testing::settle(&app);
    click_key(&app, "ThemeEditor::color-reset", "window_background");
    assert!(!row(&app, "window_background").set);
    state.invoke_color_typed("grid_background".into(), "#000000".into());
    crate::testing::settle(&app);
    click_key(&app, "ThemeEditor::group-reset", "surfaces");
    assert!(!row(&app, "grid_background").set);
    state.invoke_follow_asked("text".into());
    assert!(!row(&app, "text").set);
    state.invoke_follow_asked("borders".into());
    assert!(!row(&app, "border").set);
    assert!(row(&app, "section_header").set);

    // Dusk's name, in another case: said, and not saved.
    state.set_name("dusk".into());
    state.invoke_details_changed();
    assert_eq!(state.get_name_note(), "Another theme has this name.");
    state.invoke_save_asked();
    assert!(state.get_open());
    state.set_name("Zone 0".into());
    state.invoke_details_changed();
    assert_eq!(state.get_name_note(), "");
    click_id(&app, "ThemeEditor::editor-save");
    assert!(!state.get_open());
    assert_eq!(app.get_theme(), "zone-0");
    assert_eq!(theme.get_head(), rgb(0, 0, 0));
    assert_eq!(
        std::fs::read_to_string(dir.join("themes").join("zone-0.toml")).unwrap(),
        "version = 1\nname = \"Zone 0\"\nappearance = \"dark\"\n\nbackground = \"#101418\"\naccent = \"#6ea8ff\"\n\n[colors]\nsection_header = \"#000000\"\n"
    );
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    assert!(keyed(&app, "ThemeSection::custom-card", "zone-0").is_some());
    crate::settings::use_file(None);
}

/// Edit... shows a theme that is not in force while the editor is
/// open and saves over its file under the same id, whatever its new
/// name. Reset all drops the colors it set. A theme chosen while the
/// editor is open ends the edit.
#[test]
fn a_theme_is_edited_in_place() {
    let (dir, app) = with_dusk("theme-editor-edit");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_edit("DUSK".into());
    assert_eq!(
        label_of(&app, "ThemeEditorFloat::editor-title"),
        "Edit theme"
    );
    assert_eq!(state.get_name(), "Dusk");
    assert!(state.get_more_open());
    assert_eq!(app.get_theme(), "Charcoal");
    assert_eq!(theme.get_surface(), rgb(0x1a, 0x22, 0x30));
    assert_eq!(theme.get_border(), rgb(255, 0, 0));
    // Its own name is not another theme's.
    state.invoke_details_changed();
    assert_eq!(state.get_name_note(), "");
    // A name of spaces is none, and Save says so and keeps the editor.
    state.set_name("  ".into());
    state.invoke_details_changed();
    state.invoke_save_asked();
    assert!(state.get_open());
    assert_eq!(
        state.get_name_note(),
        crate::tr!("Type a name for the theme.")
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("themes").join("dusk.toml")).unwrap(),
        DUSK
    );

    // Another theme chosen: the editor goes, and that theme is on.
    app.set_theme("Grey".into());
    app.invoke_theme_changed();
    assert!(!state.get_open());
    assert!(!theme.get_custom());

    state.invoke_asked_edit("dusk".into());
    state.invoke_follow_asked("".into());
    assert!(!state.get_any_set());
    assert_ne!(theme.get_border(), rgb(255, 0, 0));
    state.set_name("Dusk blue".into());
    state.invoke_details_changed();
    state.invoke_seed_typed("accent".into(), "#6ea8ff".into());
    state.invoke_save_asked();
    assert_eq!(app.get_theme(), "dusk");
    assert_eq!(
        std::fs::read_to_string(dir.join("themes").join("dusk.toml")).unwrap(),
        "version = 1\nname = \"Dusk blue\"\nappearance = \"dark\"\n\nbackground = \"#1a2230\"\naccent = \"#6ea8ff\"\n"
    );
    assert_eq!(std::fs::read_dir(dir.join("themes")).unwrap().count(), 1);
    crate::settings::use_file(None);
}

/// Duplicate... on a built-in theme opens an unsaved copy with every
/// color set: the same surfaces, lines and accent, and the same words
/// wherever they hold their floor. On a theme from the folder the copy
/// has its two colors and what it set. Saved, a copy is a new file.
#[test]
fn a_copy_looks_like_its_source() {
    let (dir, app) = with_dusk("theme-editor-copy");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    for (at, name) in crate::settings::THEMES.iter().enumerate() {
        let built_in = theme.get_built_in_tones().row_data(at).unwrap();
        state.invoke_asked_duplicate((*name).into());
        assert_eq!(state.get_name(), format!("{name} copy"));
        assert!(state.get_more_open());
        assert_eq!(state.get_appearance() == "Light", *name == "Light");
        assert_eq!(theme.get_surface(), built_in.surface, "{name}");
        assert_eq!(theme.get_accent(), built_in.accent, "{name}");
        assert_eq!(theme.get_head(), built_in.head, "{name}");
        assert_eq!(theme.get_border(), built_in.border, "{name}");
        assert_eq!(theme.get_fill(), built_in.fill, "{name}");
        // Words a built-in theme has under their floor on some
        // surface (Grey's muted and accent words) are set at the
        // floor, so no row says it was moved.
        assert!(state.get_colors().iter().all(|row| !row.moved), "{name}");
        assert!(state.get_colors().iter().all(|row| row.set), "{name}");
        state.invoke_cancel_asked();
    }

    state.invoke_asked_duplicate("dusk".into());
    assert_eq!(state.get_name(), "Dusk copy");
    assert_eq!(theme.get_border(), rgb(255, 0, 0));
    assert!(row(&app, "border").set);
    assert!(!row(&app, "text").set);
    state.invoke_save_asked();
    assert_eq!(app.get_theme(), "dusk-copy");
    assert!(dir.join("themes").join("dusk-copy.toml").exists());
    assert!(dir.join("themes").join("dusk.toml").exists());
    crate::settings::use_file(None);
}

/// A press on a swatch opens the picker on that color, with the
/// color before kept. A press in the area and one on the strip change
/// the color and the window at once. The color before puts it back.
/// A press outside shuts the picker and keeps the color, and Cancel
/// shuts it with the editor.
#[test]
fn the_picker_moves_a_color_on_the_window() {
    let (_dir, app) = with_dusk("theme-editor-picker");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    let charcoal = theme.get_accent();
    crate::testing::settle(&app);
    click_key(&app, "HexField::swatch", "accent");
    assert_eq!(state.get_picking(), "accent");
    assert_eq!(state.get_pick_before(), charcoal);
    assert_eq!(state.get_pick_hex(), "#6ea8ff");
    crate::testing::settle(&app);

    // The middle of the area: half the saturation, half the brightness.
    let (at, size) = crate::testing::by_id(&app, "ThemeColorPicker::area");
    crate::testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
    let picked = theme.get_accent();
    assert_ne!(picked, charcoal);
    let hsv = picked.to_hsva();
    assert!((hsv.saturation - 0.5).abs() < 0.03, "{hsv:?}");
    assert!((hsv.value - 0.5).abs() < 0.03, "{hsv:?}");
    assert_eq!(state.get_pick_now(), picked);
    assert_eq!(state.get_accent(), state.get_pick_hex());
    assert_eq!(state.get_pick_before(), charcoal);

    // A third along the strip: green, at the same place in the area.
    let (at, size) = crate::testing::by_id(&app, "ThemeColorPicker::hues");
    crate::testing::click(&app, at.x + size.width / 3.0, at.y + size.height / 2.0);
    let green = theme.get_accent().to_hsva();
    assert!((green.hue - 120.0).abs() < 4.0, "{green:?}");
    assert!((green.saturation - 0.5).abs() < 0.03, "{green:?}");

    click_id(&app, "ThemeColorPicker::before");
    assert_eq!(theme.get_accent(), charcoal);

    // Outside the card: shut, the color kept.
    crate::testing::click(&app, at.x + size.width / 3.0, at.y + size.height / 2.0);
    let kept = theme.get_accent();
    let window = app.window().size().to_logical(app.window().scale_factor());
    crate::testing::click(&app, window.width - 4.0, window.height - 4.0);
    assert_eq!(state.get_picking(), "");
    assert!(state.get_open());
    assert_eq!(theme.get_accent(), kept);

    // Esc shuts the picker first and keeps the editor, then cancels.
    state.invoke_pick_asked("background".into());
    crate::testing::settle(&app);
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert_eq!(state.get_picking(), "");
    assert!(state.get_open());
    assert_eq!(theme.get_accent(), kept);

    // The picker's own field had the keys and went with it. Esc still
    // shuts the next picker, and then reaches the editor.
    click_key(&app, "HexField::swatch", "accent");
    crate::testing::settle(&app);
    click_id(&app, "ThemeColorPicker::pick-field");
    crate::testing::click(&app, window.width - 4.0, window.height - 4.0);
    assert_eq!(state.get_picking(), "");
    crate::testing::settle(&app);
    click_key(&app, "HexField::swatch", "accent");
    crate::testing::settle(&app);
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert_eq!(state.get_picking(), "");
    assert!(state.get_open());
    crate::testing::settle(&app);
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert!(!state.get_open());
    assert_eq!(theme.get_accent(), charcoal);
    crate::settings::use_file(None);
}

/// A color under More colors picked is set, and one that keeps an
/// opacity keeps the one it had. A value typed that has to be moved
/// to be read stays in its field as typed.
#[test]
fn a_picked_color_keeps_its_opacity_and_a_typed_one_its_value() {
    let (_dir, app) = with_dusk("theme-editor-picked");
    let (_state, _worker) = state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    let ring = theme.get_focus_ring();
    assert!(ring.alpha() < 255);
    state.invoke_pick_asked("focus_ring".into());
    state.invoke_color_picked("focus_ring".into(), rgb(0, 255, 0));
    assert!(row(&app, "focus_ring").set);
    assert_eq!(
        theme.get_focus_ring(),
        slint::Color::from_argb_u8(ring.alpha(), 0, 255, 0)
    );
    state.invoke_color_picked("border".into(), rgb(1, 2, 3));
    assert_eq!(theme.get_border(), rgb(1, 2, 3));
    // A color that is no color of a theme is nothing.
    state.invoke_pick_asked("mauve".into());
    assert_eq!(state.get_picking(), "focus_ring");

    state.invoke_color_typed("text".into(), "#202020".into());
    assert!(row(&app, "text").moved);
    assert_eq!(row(&app, "text").hex, "#202020");
    assert_ne!(row(&app, "text").shown, rgb(0x20, 0x20, 0x20));
    crate::settings::use_file(None);
}

/// Pick from the window names the color drawn at a point and goes to
/// it in the editor: a panel is the background, the editor's Save is
/// the accent, a section's header is its row under More colors, which
/// opens. The window's colors are as they were afterwards. Esc and a
/// press where there is no theme color leave with nothing found.
#[test]
fn a_color_is_picked_from_the_window() {
    let dir = greycard_core::testing::Scratch::new("theme-editor-window-pick");
    crate::settings::use_file(Some(dir.join("settings.json")));
    crate::testing::drawing_backend();
    let app = window(3);
    let (_state, _worker) = state_for(&app, Vec::new());
    app.window()
        .set_size(slint::LogicalSize::new(1440.0, 900.0));
    let theme = app.global::<crate::Theme>();
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    state.set_name("Zone 0".into());
    crate::testing::settle(&app);
    let before = (theme.get_surface(), theme.get_head(), theme.get_text());
    let middle = |id: &str| {
        let e = i_slint_backend_testing::ElementHandle::find_by_element_id(&app, id)
            .next()
            .unwrap_or_else(|| panic!("no {id}"));
        let (at, size) = (e.absolute_position(), e.size());
        (at.x + size.width / 2.0, at.y + size.height / 2.0)
    };
    // In the fill of Save, clear of its words.
    let save = i_slint_backend_testing::ElementHandle::find_by_element_id(
        &app,
        "ThemeEditor::editor-save",
    )
    .next()
    .unwrap();
    let on_save = (
        save.absolute_position().x + 5.0,
        save.absolute_position().y + save.size().height / 2.0,
    );
    // In the editor's card, under its title and left of everything.
    let title = middle("ThemeEditorFloat::editor-title");
    let on_card = (title.0, title.1 + 200.0);

    // Drawn once first, as a window on screen has been: a color that
    // fades to its new value is then at its old one until time passes.
    let drawn_at = |(x, y): (f32, f32)| {
        let drawn = app.window().take_snapshot().unwrap();
        let scale = drawn.width() as f32 / 1440.0;
        let at = (y * scale) as usize * drawn.width() as usize + (x * scale) as usize;
        drawn.as_slice()[at]
    };
    let save_before = drawn_at(on_save);
    click_id(&app, "ThemeEditorFloat::editor-window-pick");
    assert!(state.get_window_picking());
    assert_eq!(
        (theme.get_surface(), theme.get_head(), theme.get_text()),
        before
    );
    // The window itself is back in the theme's colors at once.
    assert_eq!(drawn_at(on_save), save_before);
    state.invoke_window_pick_moved(on_save.0, on_save.1);
    assert_eq!(state.get_window_pick_words(), crate::tr!("Accent"));
    state.invoke_window_pick_moved(on_card.0, on_card.1);
    assert_eq!(state.get_window_pick_words(), crate::tr!("Background"));
    state.invoke_window_pick_pressed(on_save.0, on_save.1);
    assert!(!state.get_window_picking());
    assert_eq!(state.get_found(), "accent");
    assert!(!state.get_more_open());

    // A color of More colors, set first so that it is drawn somewhere
    // known: the editor's own card is the background, so the header
    // color is looked for along a section's header in the panel.
    state.invoke_window_pick_asked();
    let mut header = None;
    for y in (40..880).step_by(4) {
        state.invoke_window_pick_moved(1200.0, y as f32);
        if state.get_window_pick_words() == crate::tr!("Header") {
            header = Some(y as f32);
            break;
        }
    }
    let header = header.expect("a section's header in the right panel");
    let found_before = state.get_found_ticket();
    state.invoke_window_pick_pressed(1200.0, header);
    assert_eq!(state.get_found(), "section_header");
    assert!(state.get_more_open());
    // The same color again is one more pick, and is scrolled to again.
    state.invoke_window_pick_asked();
    state.invoke_window_pick_pressed(1200.0, header);
    assert_eq!(state.get_found(), "section_header");
    assert_eq!(state.get_found_ticket(), found_before + 2);

    // Where the pointer is off the drawing there is no theme color.
    state.invoke_window_pick_asked();
    state.invoke_window_pick_moved(-10.0, -10.0);
    assert_eq!(
        state.get_window_pick_words(),
        crate::tr!("No theme color here")
    );
    state.invoke_window_pick_pressed(-10.0, -10.0);
    assert!(!state.get_window_picking());
    assert_eq!(state.get_found(), "section_header");

    // The window resized while picking: the drawing is stale, so it ends.
    state.invoke_window_pick_asked();
    crate::testing::settle(&app);
    app.window()
        .set_size(slint::LogicalSize::new(1200.0, 800.0));
    crate::testing::settle(&app);
    assert!(!state.get_window_picking());

    state.invoke_window_pick_asked();
    state.invoke_cancel_asked();
    assert!(!state.get_window_picking());
    assert_eq!(state.get_found(), "");
    crate::settings::use_file(None);
}

/// The color as the picker opened is the whole of it: a color that
/// followed the two follows them again, and one set with an opacity
/// has its opacity back.
#[test]
fn the_color_before_is_put_back_as_it_was() {
    use slint::Model;
    let (_dir, app) = with_dusk("theme-editor-before");
    let (_state, _worker) = state_for(&app, Vec::new());
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    let row = |key: &str| {
        state
            .get_colors()
            .iter()
            .find(|row| row.key == key)
            .unwrap()
    };
    let red = slint::Color::from_rgb_u8(200, 0, 0);

    let followed = row("focus_ring");
    assert!(!followed.set);
    state.invoke_pick_asked("focus_ring".into());
    state.invoke_color_picked("focus_ring".into(), red);
    assert!(row("focus_ring").set);
    state.invoke_pick_put_back();
    assert_eq!(row("focus_ring"), followed);
    assert_eq!(state.get_pick_now(), followed.shown);
    state.set_picking("".into());

    state.invoke_color_typed("focus_ring".into(), "#11223344".into());
    let sheer = row("focus_ring");
    assert_eq!(sheer.hex, "#11223344");
    state.invoke_pick_asked("focus_ring".into());
    state.invoke_color_typed("focus_ring".into(), "#112233".into());
    assert_eq!(row("focus_ring").hex, "#112233");
    state.invoke_pick_put_back();
    assert_eq!(row("focus_ring"), sheer);
    crate::settings::use_file(None);
}

/// The tone curve is a picture, its chosen point ringed in the
/// accent. It is drawn again as the editor changes the accent, and
/// again at Cancel.
#[test]
fn the_tone_curve_is_drawn_in_the_colors_tried() {
    let (_dir, app) = with_dusk("theme-editor-curve");
    let (_state, _worker) = state_for(&app, Vec::new());
    let state = app.global::<crate::ThemeEditorState>();
    let curve = || {
        let pixels = app.get_curve_image().to_rgba8().unwrap();
        pixels.as_bytes().to_vec()
    };
    app.set_curve_side(256.0);
    app.set_curve_mode("Point".into());
    app.set_curve_channel("RGB".into());
    app.set_curve_selected(0);
    app.invoke_theme_changed();
    let charcoal = curve();
    state.invoke_asked_new();
    assert!(curve() == charcoal);
    state.invoke_seed_typed("accent".into(), "#ff8000".into());
    assert!(curve() != charcoal, "the ring is not in the new accent");
    click_id(&app, "ThemeEditor::editor-cancel");
    assert!(curve() == charcoal, "the ring is not back");
    crate::settings::use_file(None);
}

/// The editor is moved by the handle along its top and by its title,
/// and stays inside the window however far it is dragged.
#[test]
fn the_editor_is_dragged_by_its_handle_and_its_title() {
    let (_dir, app) = with_dusk("theme-editor-drag");
    let (_state, _worker) = state_for(&app, Vec::new());
    app.window()
        .set_size(slint::LogicalSize::new(1440.0, 900.0));
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_asked_new();
    crate::testing::settle(&app);
    let middle = |id: &str| {
        let (at, size) = crate::testing::by_id(&app, id);
        (at.x + size.width / 2.0, at.y + size.height / 2.0)
    };
    let title = || crate::testing::by_id(&app, "ThemeEditorFloat::editor-title").0;

    let was = title();
    let handle = middle("Float::float-handle");
    // In two moves: the second starts from where the first left it.
    crate::testing::drag(
        &app,
        &[
            handle,
            (handle.0 - 80.0, handle.1 + 10.0),
            (handle.0 - 200.0, handle.1 + 50.0),
        ],
    );
    let by_handle = title();
    assert!((by_handle.x - (was.x - 200.0)).abs() < 1.0, "{by_handle:?}");
    assert!((by_handle.y - (was.y + 50.0)).abs() < 1.0, "{by_handle:?}");

    let grip = (by_handle.x + 4.0, by_handle.y + 4.0);
    crate::testing::drag(&app, &[grip, (grip.0 + 100.0, grip.1 - 20.0)]);
    let by_title = title();
    assert!(
        (by_title.x - (by_handle.x + 100.0)).abs() < 1.0,
        "{by_title:?}"
    );
    assert!(
        (by_title.y - (by_handle.y - 20.0)).abs() < 1.0,
        "{by_title:?}"
    );

    // Past each corner of the window: it stops a margin inside.
    let handle = middle("Float::float-handle");
    crate::testing::drag(&app, &[handle, (-500.0, -500.0)]);
    let (at, size) = crate::testing::by_id(&app, "Float::float-handle");
    assert!(
        (at.x - 12.0).abs() < 1.0 && (at.y - 12.0).abs() < 1.0,
        "{at:?}"
    );
    let handle = middle("Float::float-handle");
    crate::testing::drag(&app, &[handle, (3000.0, 3000.0)]);
    let (at, _) = crate::testing::by_id(&app, "Float::float-handle");
    assert!((at.x + size.width - (1440.0 - 12.0)).abs() < 1.0, "{at:?}");
    let (save, save_size) = crate::testing::by_id(&app, "ThemeEditor::editor-save");
    assert!(save.y + save_size.height < 900.0 - 12.0, "{save:?}");
    assert!(save.y + save_size.height > 900.0 - 12.0 - 40.0, "{save:?}");

    // Esc is still the editor's after a drag.
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert!(!state.get_open());
    crate::settings::use_file(None);
}
