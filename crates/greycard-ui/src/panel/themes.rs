//! A theme file's palette put in force on the window (`crate::themes`).

use std::cell::RefCell;
use std::path::Path;

use slint::ComponentHandle;

use crate::App;
use crate::themes::{self, Library, Palette, Refusal};
use crate::tr;

thread_local! {
    /// The themes folder as it was read the first time it was asked
    /// for, which is as the window starts.
    static LIBRARY: RefCell<Option<Library>> = const { RefCell::new(None) };
}

/// Runs `f` on the themes folder's list, reading the folder first if
/// it has not been read. `f` must not come back here: the list is
/// borrowed while it runs.
pub(crate) fn with_library<R>(f: impl FnOnce(&mut Library) -> R) -> R {
    LIBRARY.with(|library| {
        let mut library = library.borrow_mut();
        f(library.get_or_insert_with(|| Library::load(themes::dir())))
    })
}

/// Runs the macro `$each` on the names of the colors `Tones` and
/// [`Palette`] both have, which are the same in both.
macro_rules! shared_tones {
    ($each:ident) => {
        $each!(
            canvas,
            base,
            surface,
            raised,
            hover,
            hover_veil,
            pressed,
            head,
            head_hover,
            head_control,
            head_control_pressed,
            section_body,
            section_divider,
            border,
            border_strong,
            border_on_tint,
            sheet,
            text,
            text_secondary,
            text_muted,
            text_strong,
            accent,
            accent_hover,
            accent_pressed,
            accent_muted,
            accent_dark,
            accent_dark_muted,
            selection_ring,
            fill,
            accent_text,
            selection,
            focus_ring,
            warn_red,
            warn_yellow,
            ok_green,
            scrollbar_thumb,
            scrollbar_thumb_hover,
            scrollbar_track,
            scrollbar_track_rest
        )
    };
}

fn tones(p: &Palette) -> crate::Tones {
    let c = |c: [u8; 4]| slint::Color::from_argb_u8(c[3], c[0], c[1], c[2]);
    macro_rules! tones {
        ($($field:ident),*) => {
            crate::Tones { $($field: c(p.$field)),* }
        };
    }
    shared_tones!(tones)
}

/// The palette of the built-in theme at `at` of
/// [`crate::settings::THEMES`], read from the window's own table. The
/// colors a table does not carry are those its two colors give.
fn built_in_palette(app: &App, at: usize) -> Option<Palette> {
    use slint::Model;
    let t = app
        .global::<crate::Theme>()
        .get_built_in_tones()
        .row_data(at)?;
    let c = |c: slint::Color| [c.red(), c.green(), c.blue(), c.alpha()];
    let seeds = themes::Seeds {
        background: c(t.surface),
        accent: c(t.accent),
        light: crate::settings::THEMES.get(at) == Some(&"Light"),
    };
    let mut p = themes::Theme {
        name: String::new(),
        author: None,
        seeds,
        colors: Default::default(),
    }
    .palette()
    .0;
    macro_rules! palette {
        ($($field:ident),*) => {
            $(p.$field = c(t.$field);)*
        };
    }
    shared_tones!(palette);
    Some(p)
}

/// The folder's themes on the Appearance page, as they are listed
/// now: at the start, and after the list changes.
pub(crate) fn show_cards(app: &App) {
    let cards: Vec<crate::ThemeEntry> = with_library(|library| {
        library
            .entries()
            .iter()
            .map(|entry| crate::ThemeEntry {
                id: entry.id.as_str().into(),
                name: entry.theme.name.as_str().into(),
                tones: tones(&entry.palette),
            })
            .collect()
    });
    app.set_custom_themes(slint::ModelRc::new(slint::VecModel::from(cards)));
}

/// The Appearance page as the window starts: the folder's themes as
/// cards, and a line for the files in it that could not be read.
pub(crate) fn start(app: &App) {
    show_cards(app);
    let skipped = with_library(|library| library.skipped());
    if skipped > 0 {
        app.set_theme_note(
            tr!("Could not read {n} theme file. See the log."
                | "Could not read {n} theme files. See the log." % skipped)
            .into(),
        );
    }
}

/// What the Appearance page says of the file named `file` that was
/// not imported. The reasons a person can act on are said. The rest
/// are in the log.
fn refusal_words(file: &str, why: &Refusal) -> String {
    match why {
        Refusal::Missing("appearance") | Refusal::Invalid("appearance") => tr!(
            "Could not import \"{file}\": it does not say dark or light.",
            file = file
        ),
        Refusal::Version(Some(version)) if *version > themes::VERSION => tr!(
            "Could not import \"{file}\": it is for a newer greycard.",
            file = file
        ),
        Refusal::Full => tr!(
            "Could not import \"{file}\": the themes folder is full.",
            file = file
        ),
        _ => tr!("Could not import \"{file}\". See the log.", file = file),
    }
}

/// Imports the theme file `from` into the themes folder and shows its
/// card. The theme in force stays. A file that is no theme is said on
/// the Appearance page, in place of whatever the line said before.
pub(crate) fn import_file(app: &App, from: &Path) {
    let imported = with_library(|library| library.import(from));
    match imported {
        Ok(entry) => {
            tracing::info!("theme {}: imported from {}", entry.id, from.display());
            app.set_theme_note("".into());
            show_cards(app);
        }
        Err(why) => {
            tracing::warn!("theme not imported from {}: {why}", from.display());
            let file = from
                .file_name()
                .map(|name| themes::sanitized(&name.to_string_lossy()))
                .unwrap_or_default();
            app.set_theme_note(refusal_words(&file, &why).into());
        }
    }
}

/// The file of the theme `id` shown in the file manager.
fn reveal(app: &App, id: &str) {
    let Some(file) = with_library(|library| library.get(id).map(|entry| entry.file.clone())) else {
        return;
    };
    if let Err(e) = crate::panel::menu::reveal(&file) {
        tracing::warn!(
            "reveal {}: could not start the file manager: {e}",
            file.display()
        );
        app.set_status(tr!("could not show {}: {e}", file.display(), e = e).into());
    }
}

/// Deletes the theme `id` and its file, and takes its card away. The
/// theme in force is the first built-in one if it was this one. A
/// file that could not be removed keeps its card, and the page says
/// so.
pub(crate) fn delete(app: &App, id: &str) {
    let Some(name) = with_library(|library| library.get(id).map(|entry| entry.theme.name.clone()))
    else {
        return;
    };
    if let Err(why) = with_library(|library| library.delete(id)) {
        tracing::warn!("theme {id} not deleted: {why}");
        app.set_theme_note(tr!("Could not delete \"{name}\". See the log.", name = name).into());
        return;
    }
    tracing::info!("theme {id}: deleted");
    app.set_theme_note("".into());
    show_cards(app);
    if app.get_theme().eq_ignore_ascii_case(id) {
        app.set_theme(crate::settings::THEMES[0].into());
        app.invoke_theme_changed();
    }
}

/// The Appearance page's Import... and the menu of a theme's card.
pub(crate) fn install(app: &App) {
    editor::install(app);
    let weak = app.as_weak();
    app.on_theme_reveal({
        let weak = weak.clone();
        move |id| {
            if let Some(app) = weak.upgrade() {
                reveal(&app, &id);
            }
        }
    });
    app.on_theme_delete({
        let weak = weak.clone();
        move |id| {
            if let Some(app) = weak.upgrade() {
                delete(&app, &id);
            }
        }
    });
    app.on_theme_import(move || {
        let start = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let weak = weak.clone();
        // A test opens no chooser: it answers as a cancel.
        crate::chooser::choose_open(
            tr!("Import a theme"),
            start,
            (tr!("Theme files"), vec!["*.toml".into(), "*.TOML".into()]),
            move |chosen| {
                let _ = weak.upgrade_in_event_loop(move |app| match chosen {
                    Ok(Some(file)) => import_file(&app, &file),
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!("file chooser: {e:#}");
                        app.set_status(crate::chooser::chooser_failed(&e).into());
                    }
                });
            },
        );
    });
}

/// `palette` in force, in place of whichever built-in one was.
pub(crate) fn apply(app: &App, palette: &Palette) {
    let c = |c: [u8; 4]| slint::Color::from_argb_u8(c[3], c[0], c[1], c[2]);
    let theme = app.global::<crate::Theme>();
    theme.set_custom_tones(tones(palette));
    theme.set_custom_light(palette.light);
    theme.set_custom_on_accent(c(palette.on_accent));
    theme.set_custom_knob(c(palette.knob));
    theme.set_custom_warn_fill(c(palette.warn_fill));
    theme.set_custom_on_warn(c(palette.on_warn));
    theme.set_custom(true);
}

/// The theme `name` in force: a built-in one by its name, or one of
/// the themes folder's by its id. The name the settings keep: `name`
/// for a built-in theme, the id in lower case for one in the folder,
/// and none for anything else, which the caller reads as the first
/// theme.
pub(crate) fn choose(app: &App, name: &str) -> Option<String> {
    let theme = app.global::<crate::Theme>();
    if crate::settings::THEMES.contains(&name) {
        theme.set_custom(false);
        return Some(name.into());
    }
    let listed = with_library(|library| {
        library
            .get(name)
            .map(|entry| (entry.id.clone(), entry.palette.clone()))
    });
    match listed {
        Some((id, palette)) => {
            apply(app, &palette);
            Some(id)
        }
        None => {
            tracing::warn!("theme {name:?}: no such theme");
            theme.set_custom(false);
            None
        }
    }
}

pub(crate) mod editor;

#[cfg(test)]
mod tests {
    use super::*;

    fn seeds(background: [u8; 4], accent: [u8; 4]) -> themes::Seeds {
        themes::Seeds {
            background,
            accent,
            light: background[0] > 0x80,
        }
    }

    /// A palette from Rust is the one the window reads, in place of a
    /// built-in one and whatever the name says, with its inks; a light
    /// one turns the window light; and a built-in name puts its own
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
        const CARD: &str = "SettingsSheet::custom-card";
        assert_eq!(crate::testing::count_id(&app, CARD), 1);
        assert_eq!(
            crate::testing::keyed(&app, CARD, "zone-0")
                .and_then(|card| card.accessible_label())
                .unwrap_or_default(),
            "Zone 0"
        );
        crate::testing::click_key(&app, "SettingsSheet::built-in-card", "Grey");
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
        const CARD: &str = "SettingsSheet::custom-card";
        const NOTE: &str = "SettingsSheet::theme-note-text";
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
    /// was. A built-in card has no menu.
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
        const CARD: &str = "SettingsSheet::custom-card";
        const MORE: &str = "ThemeCard::more";
        const ASK: &str = "SettingsSheet::theme-delete-words";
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
        crate::testing::click_id(&app, "SettingsSheet::theme-delete-cancel");
        assert_eq!(crate::testing::count_id(&app, ASK), 0);
        assert_eq!(crate::testing::count_id(&app, CARD), 1);
        assert!(file.exists());

        // Closed with the question up: not asked again when opened.
        ask_delete();
        app.set_settings_open(false);
        crate::testing::settle(&app);
        app.invoke_settings_asked();
        assert_eq!(crate::testing::count_id(&app, ASK), 0);

        ask_delete();
        crate::testing::click_id(&app, "SettingsSheet::theme-delete-button");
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
        let editor = app.global::<crate::ThemeEditorState>();
        assert!(editor.get_open());
        assert_eq!(editor.get_name(), "Grey copy");
        crate::settings::use_file(None);
    }

    /// The Appearance page with three themes in the folder, drawn to
    /// `appearance.png`, and the theme editor to `editor.png`. Run with `GREYCARD_THEME_CAPTURES=DIR` and
    /// `--ignored`.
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
}
