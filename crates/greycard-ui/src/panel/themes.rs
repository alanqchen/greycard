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
/// theme in force is the first built-in one if it was this one, and
/// the editor is put away if it was open on it. A file that could not
/// be removed keeps its card, and the page says so.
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
    // Left open, its Save would write the theme back.
    if editor::is_editing(id) {
        editor::cancel(app);
    }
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
mod tests;
