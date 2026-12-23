//! Themes from files: a proof of concept of the custom themes RFC.
//!
//! A theme is `<config dir>/themes/<id>.toml`: a name, a background
//! (the panel's surface) and an accent, from which [`derive`] makes
//! the whole palette, and `[colors]` to set single ones. The settings'
//! `theme` holds a built-in theme's name or such a file's id.
//!
//! Not here yet: the Appearance page and its cards, Import, the
//! editor. A theme is chosen by its id typed into `settings.json`.

pub(crate) mod color;
mod derive;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use color::Rgba;
pub(crate) use derive::Seeds;

/// The file format's version this build reads.
const VERSION: i64 = 1;
/// The most of a theme file that is read.
const LARGEST: u64 = 64 * 1024;

/// A whole palette: `Tones` in `theme.slint`, the two seeds, and the
/// inks a table there does not carry.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Palette {
    pub(crate) light: bool,
    pub(crate) surface: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) warn_fill: Rgba,
    pub(crate) on_warn: Rgba,
    pub(crate) canvas: Rgba,
    pub(crate) base: Rgba,
    pub(crate) raised: Rgba,
    pub(crate) hover: Rgba,
    pub(crate) hover_veil: Rgba,
    pub(crate) pressed: Rgba,
    pub(crate) head: Rgba,
    pub(crate) head_hover: Rgba,
    pub(crate) head_control: Rgba,
    pub(crate) head_control_pressed: Rgba,
    pub(crate) section_body: Rgba,
    pub(crate) section_divider: Rgba,
    pub(crate) border: Rgba,
    pub(crate) border_strong: Rgba,
    pub(crate) border_on_tint: Rgba,
    pub(crate) sheet: Rgba,
    pub(crate) text: Rgba,
    pub(crate) text_secondary: Rgba,
    pub(crate) text_muted: Rgba,
    pub(crate) text_strong: Rgba,
    pub(crate) accent_hover: Rgba,
    pub(crate) accent_pressed: Rgba,
    pub(crate) accent_muted: Rgba,
    pub(crate) accent_dark: Rgba,
    pub(crate) accent_dark_muted: Rgba,
    pub(crate) selection_ring: Rgba,
    pub(crate) fill: Rgba,
    pub(crate) accent_text: Rgba,
    pub(crate) selection: Rgba,
    pub(crate) focus_ring: Rgba,
    pub(crate) warn_red: Rgba,
    pub(crate) warn_yellow: Rgba,
    pub(crate) ok_green: Rgba,
    pub(crate) scrollbar_thumb: Rgba,
    pub(crate) scrollbar_thumb_hover: Rgba,
    pub(crate) scrollbar_track: Rgba,
    pub(crate) scrollbar_track_rest: Rgba,
    pub(crate) on_accent: Rgba,
    pub(crate) knob: Rgba,
}

/// The colors a file can set under `[colors]`, by the names it uses.
/// The names say where a color is, then what part, then its state, and
/// are not `theme.slint`'s tokens, which are free to change.
const COLORS: [&str; 39] = [
    "canvas",
    "chrome",
    "surface_raised",
    "hover_background",
    "pressed_background",
    "thumbnail_hover",
    "grid_background",
    "header_background",
    "header_hover_background",
    "header_control_background",
    "header_control_pressed_background",
    "section_background",
    "section_divider",
    "border",
    "border_strong",
    "border_on_tint",
    "text",
    "text_secondary",
    "text_muted",
    "text_strong",
    "accent_hover",
    "accent_pressed",
    "accent_muted",
    "accent_text",
    "accent_on_light",
    "accent_on_light_muted",
    "text_on_accent",
    "slider_fill",
    "switch_knob",
    "selection_background",
    "selection_ring",
    "focus_ring",
    "error_text",
    "warning_text",
    "success_text",
    "scrollbar_thumb",
    "scrollbar_thumb_hover",
    "scrollbar_track",
    "scrollbar_track_rest",
];

/// The veils and rings, which alone keep an opacity.
const SHEER: [&str; 6] = [
    "thumbnail_hover",
    "accent_muted",
    "accent_on_light_muted",
    "selection_background",
    "selection_ring",
    "focus_ring",
];

/// A theme read from a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Custom {
    pub(crate) name: String,
    pub(crate) palette: Palette,
    /// What the file asked for and did not get, for the log.
    pub(crate) notes: Vec<String>,
}

/// The palette of two colors, nothing else set.
#[cfg(test)]
pub(crate) fn derived(seeds: &Seeds) -> Palette {
    derive::derive(seeds, &BTreeMap::new())
}

/// A theme file's text as a theme, or why it is none.
pub(crate) fn parse(text: &str) -> Result<Custom, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("{e}"))?;
    let mut notes = Vec::new();
    match table.get("version").and_then(toml::Value::as_integer) {
        Some(v) if v == VERSION => {}
        Some(v) if v > VERSION => return Err(format!("version {v} is newer than {VERSION}")),
        Some(v) => return Err(format!("version {v} is not one")),
        None => return Err("no version".into()),
    }
    let text_of = |key: &str| table.get(key).and_then(toml::Value::as_str);
    let name = text_of("name").ok_or("no name")?;
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !('\u{202a}'..='\u{202e}').contains(c))
        .filter(|c| !('\u{2066}'..='\u{2069}').contains(c))
        .take(60)
        .collect();
    let seed = |key: &str| -> Result<Rgba, String> {
        let text = text_of(key).ok_or(format!("no {key}"))?;
        let (c, _) = color::parse_hex(text).ok_or(format!("{key} {text:?} is not a color"))?;
        Ok(color::with_alpha(c, 255))
    };
    let light = match text_of("appearance") {
        Some("light") => Some(true),
        Some("dark") => Some(false),
        Some(other) => {
            notes.push(format!("appearance {other:?} is neither dark nor light"));
            None
        }
        None => None,
    };
    let seeds = Seeds {
        background: seed("background")?,
        accent: seed("accent")?,
        light,
    };
    let mut set = BTreeMap::new();
    if let Some(colors) = table.get("colors").and_then(toml::Value::as_table) {
        for (key, value) in colors {
            if !COLORS.contains(&key.as_str()) {
                notes.push(format!("{key} is no color here"));
                continue;
            }
            let Some((c, sheer)) = value.as_str().and_then(color::parse_hex) else {
                notes.push(format!("{key} = {value} is not a color"));
                continue;
            };
            let keeps = SHEER.contains(&key.as_str());
            if sheer && !keeps {
                notes.push(format!("{key} takes no opacity; it is dropped"));
            }
            set.insert(
                key.clone(),
                if keeps { c } else { color::with_alpha(c, 255) },
            );
        }
    }
    for key in table.keys() {
        if ![
            "version",
            "name",
            "background",
            "accent",
            "appearance",
            "author",
            "colors",
        ]
        .contains(&key.as_str())
        {
            notes.push(format!("{key} is no key here"));
        }
    }
    let mut palette = derive::derive(&seeds, &set);
    notes.extend(derive::hold_floors(&mut palette));
    Ok(Custom {
        name,
        palette,
        notes,
    })
}

/// Whether `id` can name a theme file: ASCII letters, digits, hyphens
/// and underscores, and no built-in theme's name in any case.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !crate::settings::THEMES
            .iter()
            .any(|t| t.eq_ignore_ascii_case(id))
}

/// The themes folder, beside the settings file.
pub(crate) fn dir() -> Option<PathBuf> {
    Some(crate::settings::path()?.parent()?.join("themes"))
}

/// The file of the theme `id` in `dir`, its case not counted: found
/// by listing the folder, never by joining the id onto a path. Of two
/// files that differ only in case, the first by byte order.
pub(crate) fn find(dir: &Path, id: &str) -> Option<PathBuf> {
    if !is_id(id) {
        return None;
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(id))
        })
        .collect();
    found.sort();
    if found.len() > 1 {
        tracing::warn!("themes: {found:?} differ only in case; the first");
    }
    found.into_iter().next()
}

/// A theme file's bytes: a regular file of no more than [`LARGEST`].
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|e| format!("{e}"))?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    if meta.len() > LARGEST {
        return Err(format!("{} bytes, over {LARGEST}", meta.len()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| format!("{e}"))?
        .take(LARGEST)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{e}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;
