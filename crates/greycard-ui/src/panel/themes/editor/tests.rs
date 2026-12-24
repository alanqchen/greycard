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
    click_id(&app, "SettingsSheet::theme-new-button");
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
    state.set_appearance("Light".into());
    state.invoke_details_changed();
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
    assert!(!row(&app, "section_header_hover").set);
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
    assert!(keyed(&app, "SettingsSheet::custom-card", "zone-0").is_some());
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
