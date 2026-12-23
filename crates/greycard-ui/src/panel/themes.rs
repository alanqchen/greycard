//! A theme file's palette put in force on the window (`crate::themes`).

use std::cell::RefCell;

use slint::ComponentHandle;

use crate::App;
use crate::themes::{self, Palette};

thread_local! {
    /// The id and bytes of the theme file last put in force, to tell a
    /// file that changed from one that did not and to keep its colors
    /// while a later save of it will not read.
    static LAST: RefCell<Option<(String, Vec<u8>)>> = const { RefCell::new(None) };
}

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
/// by its id. The name the settings keep: `name` for a built-in theme,
/// the id in lower case for a file that read (or read before and will
/// not now, its colors kept), and none for anything else, which the
/// caller reads as the first theme.
pub(crate) fn choose(app: &App, name: &str) -> Option<String> {
    let theme = app.global::<crate::Theme>();
    if crate::settings::THEMES.contains(&name) {
        theme.set_custom(false);
        LAST.with(|l| *l.borrow_mut() = None);
        return Some(name.into());
    }
    let id = name.to_ascii_lowercase();
    let kept = LAST.with(|l| l.borrow().as_ref().is_some_and(|(was, _)| *was == id));
    let read = themes::dir()
        .and_then(|dir| themes::find(&dir, &id))
        .ok_or_else(|| "no such file".to_string())
        .and_then(|path| themes::read(&path));
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(why) if kept => {
            tracing::warn!("theme {id}: {why}; its colors kept from the last time it loaded");
            return Some(id);
        }
        Err(why) => {
            tracing::warn!("theme {id}: {why}");
            theme.set_custom(false);
            return None;
        }
    };
    if kept && LAST.with(|l| l.borrow().as_ref().is_some_and(|(_, was)| *was == bytes)) {
        return Some(id);
    }
    match std::str::from_utf8(&bytes)
        .map_err(|e| format!("{e}"))
        .and_then(themes::parse)
    {
        Ok(custom) => {
            for note in &custom.notes {
                tracing::warn!("theme {id}: {note}");
            }
            apply(app, &custom.palette);
            tracing::info!("theme {id}: {:?} loaded", custom.name);
            LAST.with(|l| *l.borrow_mut() = Some((id.clone(), bytes)));
            Some(id)
        }
        Err(why) if kept => {
            tracing::warn!("theme {id}: {why}; its colors kept from the last time it loaded");
            // The bytes that would not read are kept too, so the same
            // save is not read and refused again at every focus.
            LAST.with(|l| *l.borrow_mut() = Some((id.clone(), bytes)));
            Some(id)
        }
        Err(why) => {
            tracing::warn!("theme {id}: {why}");
            theme.set_custom(false);
            None
        }
    }
}

/// The window has the focus again: a theme file in force is read
/// again, and one that changed is put in force as the theme row's
/// click would, the curve drawn again with it.
pub(crate) fn refocused(app: &App) {
    let Some((id, was)) = LAST.with(|l| l.borrow().clone()) else {
        return;
    };
    let now = themes::dir()
        .and_then(|dir| themes::find(&dir, &id))
        .and_then(|path| themes::read(&path).ok());
    if now.as_ref() != Some(&was) {
        app.invoke_theme_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeds(background: [u8; 4], accent: [u8; 4]) -> themes::Seeds {
        themes::Seeds {
            background,
            accent,
            light: None,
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

    /// A theme file is chosen by its id in any case, read again when
    /// it changes, and keeps its colors through a save that will not
    /// read. An id with no file is no theme.
    #[test]
    fn a_theme_file_is_chosen_and_read_again() {
        let dir = greycard_core::testing::Scratch::new("panel-themes");
        crate::settings::use_file(Some(dir.join("settings.json")));
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        let file = dir.join("themes").join("Zone-0.toml");
        let text = |background: &str| {
            format!(
                "version = 1\nname = \"Zone 0\"\nbackground = \"{background}\"\naccent = \"#6ea8ff\"\n"
            )
        };
        std::fs::write(&file, text("#000000")).unwrap();
        let app = crate::testing::window(0);
        let (_state, _worker) = crate::testing::state_for(&app, Vec::new());
        let theme = app.global::<crate::Theme>();
        app.set_theme("ZONE-0".into());
        app.invoke_theme_changed();
        assert_eq!(app.get_theme(), "zone-0");
        assert_eq!(theme.get_surface(), slint::Color::from_rgb_u8(0, 0, 0));
        // Saved with another background: in force at the next focus.
        std::fs::write(&file, text("#102030")).unwrap();
        refocused(&app);
        assert_eq!(
            theme.get_surface(),
            slint::Color::from_rgb_u8(0x10, 0x20, 0x30)
        );
        // Saved half finished: the colors stay, and so does the theme.
        std::fs::write(&file, "version = 1\nname = ").unwrap();
        refocused(&app);
        assert_eq!(app.get_theme(), "zone-0");
        assert_eq!(
            theme.get_surface(),
            slint::Color::from_rgb_u8(0x10, 0x20, 0x30)
        );
        // Mended: read again.
        std::fs::write(&file, text("#d4d4d4")).unwrap();
        refocused(&app);
        assert!(theme.get_light());
        // No such file: the first theme, as any unknown name.
        app.set_theme("mauve".into());
        app.invoke_theme_changed();
        assert_eq!(app.get_theme(), "Charcoal");
        assert!(!theme.get_light());
        crate::settings::use_file(None);
    }
}
