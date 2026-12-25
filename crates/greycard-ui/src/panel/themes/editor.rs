//! The theme editor: a theme held while its colors are tried on the
//! window, and written to the themes folder by Save. Nothing is kept
//! until then. Cancel puts the theme that was in force back.

use std::cell::RefCell;

use slint::{ComponentHandle, Model};

use super::{apply, built_in_palette, choose, show_cards, with_library};
use crate::App;
use crate::themes::{self, Refusal, Theme};
use crate::tr;

/// The theme the editor holds.
struct Editing {
    /// Its id in the themes folder, or none for one not saved yet.
    id: Option<String>,
    theme: Theme,
    /// The color the picker is open on, as it was when the picker
    /// opened: its key, and what was set for it. None set is a color
    /// of More colors that followed the two.
    before: Option<(String, Option<[u8; 4]>)>,
}

thread_local! {
    static EDITING: RefCell<Option<Editing>> = const { RefCell::new(None) };
    /// The window drawn in markers, while it is picked from.
    static SHOT: RefCell<Option<window_pick::Shot>> = const { RefCell::new(None) };
}

/// The words for the editor's key of a color: one of the two colors,
/// or a color of More colors.
fn key_words(key: &str) -> String {
    match key {
        "background" => tr!("Background"),
        "accent" => tr!("Accent"),
        name => color_words(name),
    }
}

/// Pick from the window, on: the window drawn once in markers, off
/// screen. The palette is put back before anything is drawn on
/// screen, so the window does not change. Nothing where the editor is
/// not open or the window cannot be drawn.
fn window_pick_asked(app: &App) {
    let state = app.global::<crate::ThemeEditorState>();
    let Some(palette) = EDITING.with(|e| e.borrow().as_ref().map(|e| e.theme.palette().0)) else {
        return;
    };
    state.set_picking("".into());
    // A color that fades to a new value is still at the old one in a
    // drawing made at once, so nothing fades for the two drawings. The
    // second puts the theme's colors back with no fade from a marker.
    let theme = app.global::<crate::Theme>();
    theme.set_still(true);
    apply(app, &window_pick::marked(&palette));
    let drawn = app.window().take_snapshot();
    apply(app, &palette);
    if let Err(e) = app.window().take_snapshot() {
        tracing::warn!("pick from the window: the window could not be drawn again: {e}");
    }
    theme.set_still(false);
    let pixels = match drawn {
        Ok(pixels) => pixels,
        Err(e) => {
            tracing::warn!("pick from the window: the window could not be drawn: {e}");
            return;
        }
    };
    let points = app.window().size().to_logical(app.window().scale_factor());
    if pixels.width() == 0 || points.width <= 0.0 {
        return;
    }
    SHOT.with(|s| {
        *s.borrow_mut() = Some(window_pick::Shot {
            width: pixels.width(),
            height: pixels.height(),
            rgba: pixels.as_bytes().to_vec(),
            scale: pixels.width() as f32 / points.width,
        });
    });
    state.set_window_pick_words("".into());
    state.set_window_picking(true);
}

fn key_at(x: f32, y: f32) -> Option<&'static str> {
    SHOT.with(|s| s.borrow().as_ref().and_then(|shot| shot.key_at(x, y)))
}

/// A press while picking from the window: picking ends, and the color
/// there, if it is a theme color, is marked in the editor, under More
/// colors unless it is one of the two.
fn window_pick_pressed(app: &App, x: f32, y: f32) {
    let state = app.global::<crate::ThemeEditorState>();
    let key = key_at(x, y);
    state.set_window_picking(false);
    SHOT.with(|s| *s.borrow_mut() = None);
    let Some(key) = key else {
        return;
    };
    if key != "background" && key != "accent" {
        state.set_more_open(true);
    }
    state.set_found(key.into());
    state.set_found_ticket(state.get_found_ticket().wrapping_add(1));
}

/// Picking from the window ended with no color picked.
fn window_pick_ended(app: &App) {
    app.global::<crate::ThemeEditorState>()
        .set_window_picking(false);
    SHOT.with(|s| *s.borrow_mut() = None);
}

/// A group's heading under More colors, by its key in [`themes::GROUPS`].
fn group_words(group: &str) -> String {
    match group {
        "surfaces" => tr!("Surfaces"),
        "controls" => tr!("Controls"),
        "sections" => tr!("Sections"),
        "borders" => tr!("Borders"),
        "text" => tr!("Text"),
        "accent" => tr!("Accent"),
        "selection" => tr!("Selection and focus"),
        "status" => tr!("Status"),
        "scrollbars" => tr!("Scroll bars"),
        other => other.into(),
    }
}

/// A color's words under More colors, by its name in a theme file.
fn color_words(name: &str) -> String {
    match name {
        "window_background" => tr!("Window"),
        "surface_sunken" => tr!("Sunken surface"),
        "grid_background" => tr!("Grid"),
        "control_background" => tr!("Control"),
        "slider_fill" => tr!("Slider fill"),
        "section_header" => tr!("Header"),
        "section_background" => tr!("Section"),
        "section_divider" => tr!("Divider"),
        "border" => tr!("Border"),
        "border_strong" => tr!("Strong border"),
        "text" => tr!("Text"),
        "text_secondary" => tr!("Secondary text"),
        "text_muted" => tr!("Muted text"),
        "text_active" => tr!("Active text"),
        "accent_text" => tr!("Accent text"),
        "selection_background" => tr!("Selection"),
        "selection_border" => tr!("Selection border"),
        "focus_ring" => tr!("Focus ring"),
        "error_text" => tr!("Problem text"),
        "warning_text" => tr!("Warning text"),
        "success_text" => tr!("Success text"),
        "scrollbar_thumb" => tr!("Thumb"),
        "scrollbar_track" => tr!("Track"),
        other => other.into(),
    }
}

/// The color the editor holds under `key`: one of the two colors, or
/// a color of More colors as it was set or as it follows.
fn color_of(editing: &Editing, palette: &themes::Palette, key: &str) -> Option<[u8; 4]> {
    match key {
        "background" => Some(editing.theme.seeds.background),
        "accent" => Some(editing.theme.seeds.accent),
        name => editing
            .theme
            .colors
            .get(name)
            .copied()
            .or_else(|| palette.color(name)),
    }
}

/// The theme's palette on the window and its colors in the editor.
/// The rows are changed in place, so a field being typed in keeps the
/// keys.
fn show(app: &App, editing: &Editing) {
    let (palette, _) = editing.theme.palette();
    apply(app, &palette);
    let state = app.global::<crate::ThemeEditorState>();
    state.invoke_previewed();
    state.set_background(themes::hex(editing.theme.seeds.background).into());
    state.set_accent(themes::hex(editing.theme.seeds.accent).into());
    state.set_any_set(!editing.theme.colors.is_empty());
    let c = |c: [u8; 4]| slint::Color::from_argb_u8(c[3], c[0], c[1], c[2]);
    let mut rows = Vec::new();
    for (group, names) in themes::GROUPS {
        let group_set = names
            .iter()
            .any(|name| editing.theme.colors.contains_key(*name));
        for (at, name) in names.iter().enumerate() {
            let Some(shown) = palette.color(name) else {
                continue;
            };
            let set = editing.theme.colors.get(*name);
            rows.push(crate::ThemeColorRow {
                key: (*name).into(),
                label: color_words(name).into(),
                group: group.into(),
                heading: if at == 0 {
                    group_words(group).into()
                } else {
                    "".into()
                },
                group_set,
                // What was typed, where it had to be moved to be read.
                hex: themes::hex(set.copied().unwrap_or(shown)).into(),
                shown: c(shown),
                set: set.is_some(),
                moved: set.is_some_and(|set| *set != shown),
            });
        }
    }
    let picking = state.get_picking();
    if let Some(now) = color_of(editing, &palette, &picking) {
        state.set_pick_now(c(now));
        state.set_pick_hex(themes::hex(now).into());
    }
    let shown = state.get_colors();
    if shown.row_count() == rows.len() {
        for (at, row) in rows.into_iter().enumerate() {
            if shown.row_data(at).as_ref() != Some(&row) {
                shown.set_row_data(at, row);
            }
        }
    } else {
        state.set_colors(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
}

/// The editor opened on `editing` under `title`, with Settings put
/// away so the window is in view.
fn open(app: &App, title: String, editing: Editing, more_open: bool) {
    let state = app.global::<crate::ThemeEditorState>();
    state.set_title(title.into());
    state.set_name(editing.theme.name.as_str().into());
    state.set_name_note("".into());
    state.set_note("".into());
    state.set_appearance(
        if editing.theme.seeds.light {
            "Light"
        } else {
            "Dark"
        }
        .into(),
    );
    state.set_more_open(more_open);
    state.set_picking("".into());
    state.set_window_picking(false);
    state.set_found("".into());
    show(app, &editing);
    EDITING.with(|e| *e.borrow_mut() = Some(editing));
    app.set_settings_open(false);
    state.set_open(true);
}

/// The palette of the theme in force: a built-in one's table, or the
/// palette of one from the folder.
fn palette_in_force(app: &App) -> Option<themes::Palette> {
    let name = app.get_theme();
    match crate::settings::THEMES
        .iter()
        .position(|t| *t == name.as_str())
    {
        Some(at) => built_in_palette(app, at),
        None => with_library(|library| library.get(&name).map(|entry| entry.palette.clone())),
    }
}

/// New theme...: a theme with no name yet and the two colors and the
/// appearance of the theme in force. Every other color follows the
/// two, so the window changes as far as the theme in force set its
/// own.
fn asked_new(app: &App) {
    let Some(palette) = palette_in_force(app) else {
        return;
    };
    let theme = Theme {
        colors: Default::default(),
        ..Theme::matching("", &palette)
    };
    open(
        app,
        tr!("New theme"),
        Editing {
            id: None,
            theme,
            before: None,
        },
        false,
    );
}

/// Edit...: the theme `id` of the folder, shown in the window while
/// the editor is open.
fn asked_edit(app: &App, id: &str) {
    let Some((id, theme)) =
        with_library(|library| library.get(id).map(|e| (e.id.clone(), e.theme.clone())))
    else {
        return;
    };
    let more_open = !theme.colors.is_empty();
    open(
        app,
        tr!("Edit theme"),
        Editing {
            id: Some(id),
            theme,
            before: None,
        },
        more_open,
    );
}

/// Duplicate...: an unsaved copy of the theme `key`, named after it.
/// A copy of a theme from the folder has its two colors and the
/// colors it set. A built-in theme was not made from two colors, so
/// its copy sets every color to keep its look. Words a built-in theme
/// has under their floor are the exception, and are set at the floor.
fn asked_duplicate(app: &App, key: &str) {
    let built_in = crate::settings::THEMES.iter().position(|t| *t == key);
    let source = match built_in {
        Some(at) => built_in_palette(app, at).map(|palette| {
            // The name as the card shows it.
            let name = match crate::settings::THEMES[at] {
                "Light" => crate::i18n::text_in("theme", "Light", &[]),
                name => crate::i18n::text(name),
            };
            // A built-in color under its floor is set at the floor,
            // which is where the editor would draw it anyway.
            let (held, _) = Theme::matching(&name, &palette).palette();
            Theme::matching(&name, &held)
        }),
        None => with_library(|library| library.get(key).map(|entry| entry.theme.clone())),
    };
    let Some(source) = source else {
        return;
    };
    let theme = Theme {
        name: themes::sanitized(&tr!("{name} copy", name = source.name)),
        author: None,
        ..source
    };
    let more_open = !theme.colors.is_empty();
    open(
        app,
        tr!("New theme"),
        Editing {
            id: None,
            theme,
            before: None,
        },
        more_open,
    );
}

/// Runs `change` on the theme held and shows the result. Nothing
/// where the editor is not open.
fn edit(app: &App, change: impl FnOnce(&mut Editing)) {
    EDITING.with(|e| {
        if let Some(editing) = e.borrow_mut().as_mut() {
            change(editing);
            show(app, editing);
        }
    });
}

/// The name and the appearance as the editor has them now. A name
/// another theme has is said beside it.
fn details_changed(app: &App) {
    let state = app.global::<crate::ThemeEditorState>();
    let name = state.get_name().to_string();
    let light = state.get_appearance() == "Light";
    edit(app, |editing| {
        let taken = with_library(|library| library.name_taken(&name, editing.id.as_deref()));
        state.set_name_note(
            if taken {
                tr!("Another theme has this name.")
            } else {
                String::new()
            }
            .into(),
        );
        editing.theme.name = name;
        editing.theme.seeds.light = light;
    });
}

/// Save: the theme written to the folder, shown as a card, and put in
/// force. A save that fails keeps the editor open as it is and says
/// so there.
fn save(app: &App) {
    let state = app.global::<crate::ThemeEditorState>();
    let Some((id, theme)) = EDITING.with(|e| {
        e.borrow()
            .as_ref()
            .map(|editing| (editing.id.clone(), editing.theme.clone()))
    }) else {
        return;
    };
    state.set_note("".into());
    let name = themes::sanitized(&theme.name);
    if name.is_empty() {
        state.set_name_note(tr!("Type a name for the theme.").into());
        return;
    }
    if with_library(|library| library.name_taken(&name, id.as_deref())) {
        state.set_name_note(tr!("Another theme has this name.").into());
        return;
    }
    match with_library(|library| library.save(id.as_deref(), theme)) {
        Ok(entry) => {
            tracing::info!("theme {}: saved", entry.id);
            close(app);
            show_cards(app);
            app.set_theme(entry.id.as_str().into());
            app.invoke_theme_changed();
        }
        Err(why) => {
            tracing::warn!("theme not saved: {why}");
            state.set_note(
                match why {
                    Refusal::Full => tr!("Could not save the theme: the themes folder is full."),
                    _ => tr!("Could not save the theme. See the log."),
                }
                .into(),
            );
        }
    }
}

/// The editor put away and its theme dropped. The window keeps the
/// colors it has until a theme is chosen.
pub(crate) fn close(app: &App) {
    EDITING.with(|e| *e.borrow_mut() = None);
    let state = app.global::<crate::ThemeEditorState>();
    state.set_picking("".into());
    state.set_window_picking(false);
    state.set_found("".into());
    SHOT.with(|s| *s.borrow_mut() = None);
    state.set_open(false);
}

/// Whether the editor is open on the theme `id` of the folder.
pub(crate) fn is_editing(id: &str) -> bool {
    EDITING.with(|e| {
        e.borrow()
            .as_ref()
            .and_then(|editing| editing.id.as_deref())
            .is_some_and(|editing| editing.eq_ignore_ascii_case(id))
    })
}

/// Cancel, Esc and the close button: the changes dropped, and the
/// theme that was in force back on the window.
pub(crate) fn cancel(app: &App) {
    close(app);
    // No theme of that name any more is the first theme, as at the start.
    let _ = choose(app, &app.get_theme());
    app.global::<crate::ThemeEditorState>().invoke_previewed();
}

pub(crate) fn install(app: &App) {
    let state = app.global::<crate::ThemeEditorState>();
    // Each handler runs with the window, which outlives none of them.
    let with_app = |run: fn(&App)| {
        let weak = app.as_weak();
        move || {
            if let Some(app) = weak.upgrade() {
                run(&app);
            }
        }
    };
    let with_key = |run: fn(&App, &str)| {
        let weak = app.as_weak();
        move |key: slint::SharedString| {
            if let Some(app) = weak.upgrade() {
                run(&app, &key);
            }
        }
    };
    state.on_asked_new(with_app(asked_new));
    state.on_asked_edit(with_key(asked_edit));
    state.on_asked_duplicate(with_key(asked_duplicate));
    state.on_details_changed(with_app(details_changed));
    state.on_save_asked(with_app(save));
    state.on_cancel_asked(with_app(cancel));
    state.on_follow_asked(with_key(|app, key| {
        edit(app, |editing| {
            match themes::GROUPS.iter().find(|(group, _)| *group == key) {
                Some((_, names)) => editing.theme.follow(names),
                None if key.is_empty() => editing.theme.colors.clear(),
                None => editing.theme.follow(&[key]),
            }
        });
    }));
    let weak = app.as_weak();
    state.on_seed_typed(move |which, text| {
        let (Some(app), Some(color)) = (weak.upgrade(), themes::seed_color(&text)) else {
            return;
        };
        edit(&app, |editing| match which.as_str() {
            "background" => editing.theme.seeds.background = color,
            _ => editing.theme.seeds.accent = color,
        });
    });
    state.on_window_pick_asked(with_app(window_pick_asked));
    state.on_window_pick_ended(with_app(window_pick_ended));
    let weak = app.as_weak();
    state.on_window_pick_moved(move |x, y| {
        if let Some(app) = weak.upgrade() {
            let words = match key_at(x, y) {
                Some(key) => key_words(key),
                None => tr!("No theme color here"),
            };
            app.global::<crate::ThemeEditorState>()
                .set_window_pick_words(words.into());
        }
    });
    let weak = app.as_weak();
    state.on_window_pick_pressed(move |x, y| {
        if let Some(app) = weak.upgrade() {
            window_pick_pressed(&app, x, y);
        }
    });
    state.on_pick_asked(with_key(|app, key| {
        let state = app.global::<crate::ThemeEditorState>();
        let before = EDITING.with(|e| {
            let mut editing = e.borrow_mut();
            let editing = editing.as_mut()?;
            let set = match key {
                "background" => Some(editing.theme.seeds.background),
                "accent" => Some(editing.theme.seeds.accent),
                name => editing.theme.colors.get(name).copied(),
            };
            editing.before = Some((key.into(), set));
            color_of(editing, &editing.theme.palette().0, key)
        });
        let Some(before) = before else {
            return;
        };
        let shown = slint::Color::from_argb_u8(before[3], before[0], before[1], before[2]);
        state.set_pick_before(shown);
        state.set_pick_now(shown);
        state.set_pick_hex(themes::hex(before).into());
        state.set_picking(key.into());
    }));
    state.on_pick_put_back(with_app(|app| {
        edit(app, |editing| {
            let Some((key, set)) = editing.before.clone() else {
                return;
            };
            match (key.as_str(), set) {
                ("background", Some(c)) => editing.theme.seeds.background = c,
                ("accent", Some(c)) => editing.theme.seeds.accent = c,
                (name, Some(c)) => {
                    editing.theme.colors.insert(name.into(), c);
                }
                (name, None) => editing.theme.follow(&[name]),
            }
        });
    }));
    let weak = app.as_weak();
    state.on_color_picked(move |key, picked| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let rgb = [picked.red(), picked.green(), picked.blue()];
        edit(&app, |editing| match key.as_str() {
            "background" => editing.theme.seeds.background = [rgb[0], rgb[1], rgb[2], 255],
            "accent" => editing.theme.seeds.accent = [rgb[0], rgb[1], rgb[2], 255],
            name => {
                // The picker has no opacity: a veil or a ring keeps its own.
                let alpha = if themes::takes_opacity(name) {
                    color_of(editing, &editing.theme.palette().0, name).map_or(255, |c| c[3])
                } else {
                    255
                };
                editing
                    .theme
                    .set_color(name, &themes::hex([rgb[0], rgb[1], rgb[2], alpha]));
            }
        });
    });
    let weak = app.as_weak();
    state.on_color_typed(move |key, text| {
        if let Some(app) = weak.upgrade() {
            edit(&app, |editing| {
                editing.theme.set_color(&key, &text);
            });
        }
    });
}

mod window_pick;

#[cfg(test)]
mod tests;
