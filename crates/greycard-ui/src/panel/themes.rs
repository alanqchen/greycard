//! A theme file's palette put in force on the window (`crate::themes`).

use slint::ComponentHandle;

use crate::App;
use crate::themes::{self, Palette};

fn tones(p: &Palette) -> crate::Tones {
    let c = |c: [u8; 4]| slint::Color::from_argb_u8(c[3], c[0], c[1], c[2]);
    crate::Tones {
        canvas: c(p.canvas),
        base: c(p.base),
        surface: c(p.surface),
        raised: c(p.raised),
        hover: c(p.hover),
        hover_veil: c(p.hover_veil),
        pressed: c(p.pressed),
        head: c(p.head),
        head_hover: c(p.head_hover),
        head_control: c(p.head_control),
        head_control_pressed: c(p.head_control_pressed),
        section_body: c(p.section_body),
        section_divider: c(p.section_divider),
        border: c(p.border),
        border_strong: c(p.border_strong),
        border_on_tint: c(p.border_on_tint),
        sheet: c(p.sheet),
        text: c(p.text),
        text_secondary: c(p.text_secondary),
        text_muted: c(p.text_muted),
        text_strong: c(p.text_strong),
        accent: c(p.accent),
        accent_hover: c(p.accent_hover),
        accent_pressed: c(p.accent_pressed),
        accent_muted: c(p.accent_muted),
        accent_dark: c(p.accent_dark),
        accent_dark_muted: c(p.accent_dark_muted),
        selection_ring: c(p.selection_ring),
        fill: c(p.fill),
        accent_text: c(p.accent_text),
        selection: c(p.selection),
        focus_ring: c(p.focus_ring),
        warn_red: c(p.warn_red),
        warn_yellow: c(p.warn_yellow),
        ok_green: c(p.ok_green),
        scrollbar_thumb: c(p.scrollbar_thumb),
        scrollbar_thumb_hover: c(p.scrollbar_thumb_hover),
        scrollbar_track: c(p.scrollbar_track),
        scrollbar_track_rest: c(p.scrollbar_track_rest),
    }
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

/// The theme `name` in force: a built-in one by its name, or a file's
/// by its id, read now. The name the settings keep: `name` for a
/// built-in theme, the id in lower case for a file that read, and none
/// for anything else, which the caller reads as the first theme.
pub(crate) fn choose(app: &App, name: &str) -> Option<String> {
    let theme = app.global::<crate::Theme>();
    theme.set_custom(false);
    if crate::settings::THEMES.contains(&name) {
        return Some(name.into());
    }
    let id = name.to_ascii_lowercase();
    let custom = themes::dir()
        .and_then(|dir| themes::find(&dir, &id))
        .ok_or_else(|| "no such file".to_string())
        .and_then(|path| themes::read(&path))
        .and_then(|bytes| String::from_utf8(bytes).map_err(|e| format!("{e}")))
        .and_then(|text| themes::parse(&text));
    match custom {
        Ok(custom) => {
            for note in &custom.notes {
                tracing::warn!("theme {id}: {note}");
            }
            apply(app, &custom.palette);
            tracing::info!("theme {id}: {:?} loaded", custom.name);
            Some(id)
        }
        Err(why) => {
            tracing::warn!("theme {id}: {why}");
            None
        }
    }
}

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

    /// A theme file is chosen by its id in any case and read then,
    /// not again when it changes on disk. One that will not read, or
    /// an id with no file, is no theme.
    #[test]
    fn a_theme_file_is_read_when_it_is_chosen() {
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
        // Changed on disk: nothing until it is chosen again.
        std::fs::write(&file, text("#d4d4d4", "light")).unwrap();
        assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
        app.invoke_theme_changed();
        assert!(theme.get_light());
        // A file that will not read: the first theme.
        std::fs::write(&file, "version = 1\nname = ").unwrap();
        app.invoke_theme_changed();
        assert_eq!(app.get_theme(), "Charcoal");
        assert!(!theme.get_light());
        // No such file: the first theme, as any unknown name.
        app.set_theme("mauve".into());
        app.invoke_theme_changed();
        assert_eq!(app.get_theme(), "Charcoal");
        assert!(!theme.get_light());
        crate::settings::use_file(None);
    }
}
