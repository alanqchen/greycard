use super::*;

fn seeds(background: [u8; 4], accent: [u8; 4]) -> themes::Seeds {
    themes::Seeds {
        background,
        accent,
        light: background[0] > 0x80,
    }
}

/// A palette from Rust is the one the window reads, in place of a
/// built-in one and whatever the name says, with its inks. A light
/// one turns the window light, and a built-in name puts its own
/// table back.
#[test]
fn a_palette_from_rust_is_in_force() {
    let app = crate::testing::window(0);
    let theme = app.global::<crate::Theme>();
    let charcoal = theme.get_surface();
    let black = themes::derived(&seeds([0, 0, 0, 255], [0x3a, 0x1a, 0x6a, 255]));
    apply(&app, &black);
    assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
    assert_eq!(
        theme.get_accent(),
        slint::Color::from_rgb_u8(0x3a, 0x1a, 0x6a)
    );
    assert_eq!(
        theme.get_on_accent(),
        slint::Color::from_rgb_u8(255, 255, 255)
    );
    assert!(!theme.get_light());
    let pale = themes::derived(&seeds([0xd4, 0xd4, 0xd4, 255], [0x6e, 0xa8, 0xff, 255]));
    apply(&app, &pale);
    assert!(theme.get_light());
    assert_eq!(
        theme.get_surface(),
        slint::Color::from_rgb_u8(0xd4, 0xd4, 0xd4)
    );
    assert_eq!(choose(&app, "Charcoal").as_deref(), Some("Charcoal"));
    assert_eq!(theme.get_surface(), charcoal);
    assert!(!theme.get_light());
}

/// A theme in the folder is chosen by its id in any case. Its
/// file changed on the disk afterwards changes nothing, and a
/// save through the library does. An id with no theme is none.
#[test]
fn a_theme_in_the_folder_is_chosen_by_its_id() {
    let dir = greycard_core::testing::Scratch::new("panel-themes");
    crate::settings::use_file(Some(dir.join("settings.json")));
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    let file = dir.join("themes").join("Zone-0.toml");
    let text = |background: &str, appearance: &str| {
        format!(
            "version = 1\nname = \"Zone 0\"\nappearance = \"{appearance}\"\nbackground = \"{background}\"\naccent = \"#6ea8ff\"\n"
        )
    };
    std::fs::write(&file, text("#000000", "dark")).unwrap();
    let app = crate::testing::window(0);
    let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    app.set_theme("ZONE-0".into());
    app.invoke_theme_changed();
    assert_eq!(app.get_theme(), "zone-0");
    assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
    // Its card is on the Appearance page, after the built-in
    // ones, and a click on it is the same choice.
    show_cards(&app);
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    const CARD: &str = "ThemeSection::custom-card";
    assert_eq!(crate::testing::count_id(&app, CARD), 1);
    assert_eq!(
        crate::testing::keyed(&app, CARD, "zone-0")
            .and_then(|card| card.accessible_label())
            .unwrap_or_default(),
        "Zone 0"
    );
    crate::testing::click_key(&app, "ThemeSection::built-in-card", "Grey");
    assert_eq!(app.get_theme(), "Grey");
    crate::testing::click_key(&app, CARD, "zone-0");
    assert_eq!(app.get_theme(), "zone-0");
    assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
    // Changed on the disk: not read again, even when chosen again.
    std::fs::write(&file, text("#d4d4d4", "light")).unwrap();
    app.invoke_theme_changed();
    assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
    // Saved through the library: in force when chosen.
    with_library(|library| {
        let mut pale = library.get("zone-0").unwrap().theme.clone();
        pale.seeds.background = [0xd4, 0xd4, 0xd4, 255];
        pale.seeds.light = true;
        library.save(Some("zone-0"), pale).unwrap();
    });
    app.invoke_theme_changed();
    assert!(theme.get_light());
    // No such theme: the first, as any unknown name.
    app.set_theme("mauve".into());
    app.invoke_theme_changed();
    assert_eq!(app.get_theme(), "Charcoal");
    assert!(!theme.get_light());
    crate::settings::use_file(None);
}

/// An imported theme file is a card on the Appearance page, and
/// the theme in force stays. The same file again is a second
/// theme. A file that is no theme is said under the heading, and
/// the next import that works takes the line away. A file in the
/// folder that could not be read is said as the window starts.
#[test]
fn an_imported_file_is_a_card() {
    let dir = greycard_core::testing::Scratch::new("panel-themes-import");
    crate::settings::use_file(Some(dir.join("settings.json")));
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    std::fs::write(dir.join("themes").join("torn.toml"), "version = ").unwrap();
    let dusk = dir.join("Dusk Theme.toml");
    std::fs::write(
        &dusk,
        "version = 1\nname = \"Dusk\"\nappearance = \"dark\"\nbackground = \"#1a2230\"\naccent = \"#e8a15c\"\n",
    )
    .unwrap();
    let unsaid = dir.join("unsaid.toml");
    std::fs::write(
        &unsaid,
        "version = 1\nname = \"Unsaid\"\nbackground = \"#1a2230\"\naccent = \"#e8a15c\"\n",
    )
    .unwrap();
    let app = crate::testing::window(0);
    let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
    start(&app);
    assert_eq!(
        app.get_theme_note(),
        "Could not read 1 theme file. See the log."
    );
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    const CARD: &str = "ThemeSection::custom-card";
    const NOTE: &str = "ThemeSection::theme-note-text";
    assert_eq!(crate::testing::count_id(&app, CARD), 0);
    assert_eq!(crate::testing::count_id(&app, NOTE), 1);

    import_file(&app, &dusk);
    assert_eq!(app.get_theme_note(), "");
    assert_eq!(crate::testing::count_id(&app, NOTE), 0);
    assert_eq!(app.get_theme(), "Charcoal");
    assert_eq!(
        crate::testing::keyed(&app, CARD, "dusk-theme")
            .and_then(|card| card.accessible_label())
            .unwrap_or_default(),
        "Dusk"
    );
    assert!(dir.join("themes").join("dusk-theme.toml").exists());

    import_file(&app, &unsaid);
    assert_eq!(
        app.get_theme_note(),
        "Could not import \"unsaid.toml\": it does not say dark or light."
    );
    assert_eq!(crate::testing::count_id(&app, CARD), 1);
    import_file(&app, &dir.join("gone.toml"));
    assert_eq!(
        app.get_theme_note(),
        "Could not import \"gone.toml\". See the log."
    );

    import_file(&app, &dusk);
    assert_eq!(app.get_theme_note(), "");
    assert_eq!(crate::testing::count_id(&app, CARD), 2);
    assert!(crate::testing::keyed(&app, CARD, "dusk-theme-2").is_some());
    crate::settings::use_file(None);
}

/// A card's More button opens its menu, whose Delete... asks
/// first. Cancel keeps the theme. Delete removes the card and the
/// file, and puts the first theme in force when the deleted one
/// was. The editor open on the deleted theme is put away. A built-in
/// card's menu has Duplicate... alone.
#[test]
fn a_cards_menu_deletes_its_theme_after_asking() {
    let dir = greycard_core::testing::Scratch::new("panel-themes-delete");
    crate::settings::use_file(Some(dir.join("settings.json")));
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    let file = dir.join("themes").join("dusk.toml");
    std::fs::write(
        &file,
        "version = 1\nname = \"Dusk\"\nappearance = \"dark\"\nbackground = \"#1a2230\"\naccent = \"#e8a15c\"\n",
    )
    .unwrap();
    let app = crate::testing::window(0);
    let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
    start(&app);
    app.set_theme("dusk".into());
    app.invoke_theme_changed();
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    const CARD: &str = "ThemeSection::custom-card";
    const MORE: &str = "ThemeCard::more";
    const ASK: &str = "ThemeSection::theme-delete-words";
    // Each built-in card has a menu too, to duplicate it.
    assert_eq!(
        crate::testing::count_id(&app, MORE),
        crate::settings::THEMES.len() + 1
    );
    let ask_delete = || {
        crate::testing::click_key(&app, MORE, "dusk");
        let titles: Vec<String> = crate::testing::menu_entries(&app)
            .iter()
            .filter_map(|e| e.accessible_label().map(|l| l.to_string()))
            .collect();
        assert_eq!(
            titles,
            [
                "Edit...",
                "Duplicate...",
                "Reveal in file manager",
                "Delete..."
            ]
        );
        // By the keys: the testing backend places a menu's
        // entries where a pointer would miss them.
        for _ in 0..4 {
            crate::testing::press(&app, slint::platform::Key::DownArrow);
        }
        crate::testing::press(&app, slint::platform::Key::Return);
    };
    ask_delete();
    assert_eq!(
        crate::testing::label_of(&app, ASK),
        crate::tr!("Delete {}?", "Dusk")
    );
    crate::testing::click_id(&app, "ThemeSection::theme-delete-cancel");
    assert_eq!(crate::testing::count_id(&app, ASK), 0);
    assert_eq!(crate::testing::count_id(&app, CARD), 1);
    assert!(file.exists());

    // Escape is Cancel, and is the question's alone: Settings stays.
    ask_delete();
    assert_eq!(crate::testing::count_id(&app, ASK), 1);
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert_eq!(crate::testing::count_id(&app, ASK), 0);
    assert!(app.get_settings_open());
    assert!(file.exists());

    // Deleted while the editor is open on it: the editor goes too,
    // or its Save would write the theme back.
    let editor = app.global::<crate::ThemeEditorState>();
    editor.invoke_asked_edit("dusk".into());
    assert!(editor.get_open() && app.global::<crate::Theme>().get_custom());
    app.set_theme("dusk".into());
    app.invoke_theme_changed();
    editor.invoke_asked_edit("dusk".into());
    app.invoke_settings_asked();
    ask_delete();
    crate::testing::click_id(&app, "ThemeSection::theme-delete-button");
    assert!(!editor.get_open());
    assert_eq!(crate::testing::count_id(&app, ASK), 0);
    assert_eq!(crate::testing::count_id(&app, CARD), 0);
    assert!(!file.exists());
    assert_eq!(app.get_theme(), "Charcoal");
    assert!(!app.global::<crate::Theme>().get_custom());

    // A built-in card's menu only duplicates.
    crate::testing::click_key(&app, MORE, "Grey");
    let titles: Vec<String> = crate::testing::menu_entries(&app)
        .iter()
        .filter_map(|e| e.accessible_label().map(|l| l.to_string()))
        .collect();
    assert_eq!(titles, ["Duplicate..."]);
    crate::testing::press(&app, slint::platform::Key::DownArrow);
    crate::testing::press(&app, slint::platform::Key::Return);
    assert!(editor.get_open());
    assert_eq!(editor.get_name(), "Grey copy");
    crate::settings::use_file(None);
}

/// The built-in themes are in one order in the settings' names, the
/// window's tables and the page's cards: each name puts its own table
/// in force and is the key of the card at its place.
#[test]
fn the_built_in_themes_are_in_one_order() {
    use slint::Model;
    let dir = greycard_core::testing::Scratch::new("panel-themes-order");
    crate::settings::use_file(Some(dir.join("settings.json")));
    let app = crate::testing::window(0);
    let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
    let theme = app.global::<crate::Theme>();
    assert_eq!(
        theme.get_built_in_tones().row_count(),
        crate::settings::THEMES.len()
    );
    for (at, name) in crate::settings::THEMES.iter().enumerate() {
        let table = theme.get_built_in_tones().row_data(at).unwrap();
        assert_eq!(choose(&app, name).as_deref(), Some(*name));
        app.set_theme((*name).into());
        assert_eq!(theme.get_surface(), table.surface, "{name}");
        assert_eq!(theme.get_text(), table.text, "{name}");
        assert_eq!(built_in_palette(&app, at).unwrap().light, theme.get_light());
    }
    // No two tables are one, so a table says which theme it is.
    let surfaces: std::collections::BTreeSet<String> = (0..crate::settings::THEMES.len())
        .map(|at| {
            let t = theme.get_built_in_tones().row_data(at).unwrap();
            format!("{:?}{:?}", t.surface, t.accent)
        })
        .collect();
    assert_eq!(surfaces.len(), crate::settings::THEMES.len());
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    crate::testing::settle(&app);
    let cards: Vec<String> = i_slint_backend_testing::ElementHandle::find_by_element_id(
        &app,
        "ThemeSection::built-in-card",
    )
    .filter_map(|card| card.accessible_id().map(|id| id.to_string()))
    .collect();
    assert_eq!(cards, crate::settings::THEMES);
    crate::settings::use_file(None);
}

/// The Appearance page with three themes in the folder, drawn to
/// `appearance.png`, and the theme editor to `editor.png`. Run with
/// `GREYCARD_THEME_CAPTURES=DIR` and `--ignored`.
#[test]
#[ignore]
fn capture_the_appearance_page() {
    let Some(out) = std::env::var_os("GREYCARD_THEME_CAPTURES") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = greycard_core::testing::Scratch::new("theme-captures");
    crate::settings::use_file(Some(dir.join("settings.json")));
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    for (id, name, appearance, background, accent) in [
        ("zone-0", "Zone 0", "dark", "#000000", "#6ea8ff"),
        ("dusk", "Dusk", "dark", "#1a2230", "#e8a15c"),
        ("paper", "Paper", "light", "#e8e4dc", "#b5532a"),
    ] {
        let text = format!(
            "version = 1\nname = \"{name}\"\nappearance = \"{appearance}\"\nbackground = \"{background}\"\naccent = \"{accent}\"\n"
        );
        std::fs::write(dir.join("themes").join(format!("{id}.toml")), text).unwrap();
    }
    crate::testing::drawing_backend();
    let app = crate::testing::window(3);
    let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
    app.window()
        .set_size(slint::LogicalSize::new(1440.0, 900.0));
    show_cards(&app);
    app.set_settings_category("Appearance".into());
    app.invoke_settings_asked();
    for (theme, file) in [
        ("Charcoal", "appearance.png"),
        ("zone-0", "appearance-zone-0.png"),
    ] {
        app.set_theme(theme.into());
        app.invoke_theme_changed();
        crate::testing::settle(&app);
        let shot = app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(out.join(file))
            .unwrap();
    }
    // The editor, on a new theme and on a copy with every color set.
    let editor = app.global::<crate::ThemeEditorState>();
    app.set_theme("Charcoal".into());
    app.invoke_theme_changed();
    for (file, copy) in [("editor.png", false), ("editor-more.png", true)] {
        if copy {
            editor.invoke_asked_duplicate("zone-0".into());
            editor.invoke_color_typed("section_header".into(), "#000000".into());
            editor.set_more_open(true);
        } else {
            editor.invoke_asked_new();
            editor.set_name("Zone 0".into());
            editor.invoke_seed_typed("background".into(), "#000000".into());
        }
        crate::testing::settle(&app);
        let shot = app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(out.join(file))
            .unwrap();
        editor.invoke_cancel_asked();
    }
    // A color found by a pick from the window: its row marked.
    editor.invoke_asked_duplicate("zone-0".into());
    editor.set_more_open(true);
    editor.set_found("section_header".into());
    crate::testing::settle(&app);
    let shot = app.window().take_snapshot().expect("a drawing backend");
    image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
        .unwrap()
        .save(out.join("editor-found.png"))
        .unwrap();
    editor.invoke_cancel_asked();
    // The picker, open on the accent of a new theme.
    editor.invoke_asked_new();
    editor.set_name("Zone 0".into());
    editor.invoke_seed_typed("background".into(), "#000000".into());
    crate::testing::settle(&app);
    crate::testing::click_key(&app, "HexField::swatch", "accent");
    crate::testing::settle(&app);
    let shot = app.window().take_snapshot().expect("a drawing backend");
    image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
        .unwrap()
        .save(out.join("picker.png"))
        .unwrap();
    editor.invoke_cancel_asked();
    crate::settings::use_file(None);
}
