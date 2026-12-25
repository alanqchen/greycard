//! Themes from files (the custom themes RFC).
//!
//! A theme is `<config dir>/themes/<id>.toml`: a name, whether it is
//! dark or light, a background (the panel's surface) and an accent,
//! from which [`derive`] makes the whole palette, and `[colors]` to
//! set single ones. The settings' `theme` holds a built-in theme's
//! name or such a file's id.
//!
//! greycard owns the folder. [`Library`] reads it once, and after
//! that only its own import, save and delete change it.
//!
//! The Appearance page's cards and the editor are in `panel::themes`.

pub(crate) mod color;
mod derive;
mod library;

use std::collections::BTreeMap;
use std::path::PathBuf;

use color::Rgba;
pub(crate) use color::hex;
pub(crate) use derive::Seeds;
pub(crate) use library::Library;

/// The file format's version this build reads.
pub(crate) const VERSION: i64 = 1;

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
/// The names say where a color is, then what part, and
/// are not `theme.slint`'s tokens, which are free to change. A color
/// that follows from another well enough (the ink on the accent, a
/// switch's knob, the accent at a quarter) has no name here, and
/// neither has a color under the pointer or a press, which steps from
/// the color at rest.
const COLORS: [&str; 23] = [
    "window_background",
    "surface_sunken",
    "grid_background",
    "control_background",
    "slider_fill",
    "section_header",
    "section_background",
    "section_divider",
    "border",
    "border_strong",
    "text",
    "text_secondary",
    "text_muted",
    "text_active",
    "accent_text",
    "selection_background",
    "selection_border",
    "focus_ring",
    "error_text",
    "warning_text",
    "success_text",
    "scrollbar_thumb",
    "scrollbar_track",
];

/// [`COLORS`] in the groups the editor lists them in, each under the
/// group's key.
pub(crate) const GROUPS: [(&str, &[&str]); 9] = [
    (
        "surfaces",
        &["window_background", "surface_sunken", "grid_background"],
    ),
    ("controls", &["control_background", "slider_fill"]),
    (
        "sections",
        &["section_header", "section_background", "section_divider"],
    ),
    ("borders", &["border", "border_strong"]),
    (
        "text",
        &["text", "text_secondary", "text_muted", "text_active"],
    ),
    ("accent", &["accent_text"]),
    (
        "selection",
        &["selection_background", "selection_border", "focus_ring"],
    ),
    ("status", &["error_text", "warning_text", "success_text"]),
    ("scrollbars", &["scrollbar_thumb", "scrollbar_track"]),
];

/// The veils and rings, which alone keep an opacity.
const WITH_OPACITY: [&str; 3] = ["selection_background", "selection_border", "focus_ring"];

/// The keys a theme file has outside `[colors]`.
const TOP_LEVEL_KEYS: [&str; 7] = [
    "version",
    "name",
    "appearance",
    "background",
    "accent",
    "author",
    "colors",
];

/// The most characters of a name or an author that are kept.
const MAX_NAME_CHARS: usize = 60;

/// The most lines a file's notes run to in the log.
const MAX_NOTES: usize = 20;

/// File names Windows keeps for devices, whatever their extension. An
/// id is a file name, and the folder may be shared with Windows.
const WINDOWS_DEVICE_NAMES: [&str; 24] = [
    "con", "prn", "aux", "nul", "com0", "lpt0", "com1", "com2", "com3", "com4", "com5", "com6",
    "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The colors of [`COLORS`] by the names a file calls them, each with
/// its field in [`Palette`].
macro_rules! named_colors {
    ($($name:literal => $field:ident),* $(,)?) => {
        impl Palette {
            /// The color a file calls `name`, or none where it is no
            /// name of [`COLORS`].
            pub(crate) fn color(&self, name: &str) -> Option<Rgba> {
                match name {
                    $($name => Some(self.$field),)*
                    _ => None,
                }
            }

            /// [`Self::color`], to set it.
            pub(crate) fn color_mut(&mut self, name: &str) -> Option<&mut Rgba> {
                match name {
                    $($name => Some(&mut self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

named_colors! {
    "window_background" => canvas,
    "surface_sunken" => base,
    "grid_background" => sheet,
    "control_background" => raised,
    "slider_fill" => fill,
    "section_header" => head,
    "section_background" => section_body,
    "section_divider" => section_divider,
    "border" => border,
    "border_strong" => border_strong,
    "text" => text,
    "text_secondary" => text_secondary,
    "text_muted" => text_muted,
    "text_active" => text_strong,
    "accent_text" => accent_text,
    "selection_background" => selection,
    "selection_border" => selection_ring,
    "focus_ring" => focus_ring,
    "error_text" => warn_red,
    "warning_text" => warn_yellow,
    "success_text" => ok_green,
    "scrollbar_thumb" => scrollbar_thumb,
    "scrollbar_track" => scrollbar_track,
}

/// What a theme file says, and enough to write the file again.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Theme {
    pub(crate) name: String,
    pub(crate) author: Option<String>,
    pub(crate) seeds: Seeds,
    /// The colors set under `[colors]`, by their names there.
    pub(crate) colors: BTreeMap<String, Rgba>,
}

impl Theme {
    /// A theme named `name` that looks as `palette` does: its panel
    /// and accent as the two colors, and every color of [`COLORS`]
    /// set to what it is there, so none follows the two.
    pub(crate) fn matching(name: &str, palette: &Palette) -> Self {
        Self {
            name: name.into(),
            author: None,
            seeds: Seeds {
                background: color::with_alpha(palette.surface, 255),
                accent: color::with_alpha(palette.accent, 255),
                light: palette.light,
            },
            colors: COLORS
                .iter()
                .filter_map(|name| {
                    let c = palette.color(name)?;
                    let c = if takes_opacity(name) {
                        c
                    } else {
                        color::with_alpha(c, 255)
                    };
                    Some((name.to_string(), c))
                })
                .collect(),
        }
    }

    /// Sets the color `name` to the hex `text`, as a line under
    /// `[colors]` would. False, and nothing set, where `name` is no
    /// color, `text` is no hex color, or it has an opacity `name`
    /// does not take.
    pub(crate) fn set_color(&mut self, name: &str, text: &str) -> bool {
        let Some((c, sheer)) = color::parse_hex(text) else {
            return false;
        };
        if !COLORS.contains(&name) || (sheer && !WITH_OPACITY.contains(&name)) {
            return false;
        }
        self.colors.insert(name.into(), c);
        true
    }

    /// Puts the colors `names` back to follow the two colors.
    pub(crate) fn follow(&mut self, names: &[&str]) {
        for name in names {
            self.colors.remove(*name);
        }
    }

    /// The theme's palette, and a line for each thing the file set
    /// that is not shown as set: a color moved to hold its contrast
    /// floor, and an appearance the background has no room for.
    pub(crate) fn palette(&self) -> (Palette, Vec<String>) {
        let mut palette = derive::derive(&self.seeds, &self.colors);
        let mut moved = derive::hold_floors(&mut palette);
        if palette.light != self.seeds.light {
            let (said, shown) = if self.seeds.light {
                ("light", "dark")
            } else {
                ("dark", "light")
            };
            moved.insert(
                0,
                format!(
                    "appearance is \"{said}\", but words of that kind do not read on background {}; shown as {shown}",
                    color::hex(self.seeds.background),
                ),
            );
        }
        (palette, moved)
    }

    /// The theme as the text of its file. [`parse`] reads it back as
    /// the same theme.
    pub(crate) fn to_toml(&self) -> String {
        let quoted = |text: &str| toml::Value::String(text.into()).to_string();
        let mut out = format!("version = {VERSION}\nname = {}\n", quoted(&self.name));
        if let Some(author) = &self.author {
            out += &format!("author = {}\n", quoted(author));
        }
        let appearance = if self.seeds.light { "light" } else { "dark" };
        out += &format!(
            "appearance = \"{appearance}\"\n\nbackground = \"{}\"\naccent = \"{}\"\n",
            color::hex(color::with_alpha(self.seeds.background, 255)),
            color::hex(color::with_alpha(self.seeds.accent, 255)),
        );
        // In the order of `COLORS`, which groups them as the editor does.
        let set: Vec<_> = COLORS
            .iter()
            .filter_map(|name| Some((name, self.colors.get(*name)?)))
            .collect();
        if !set.is_empty() {
            out += "\n[colors]\n";
            for (name, c) in set {
                let c = if WITH_OPACITY.contains(name) {
                    *c
                } else {
                    color::with_alpha(*c, 255)
                };
                out += &format!("{name} = \"{}\"\n", color::hex(c));
            }
        }
        out
    }
}

/// Why a file is no theme, or why a theme could not be kept.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Refusal {
    /// Not a regular file, too large, or the disk refused: the reason.
    File(String),
    /// Not TOML: the parser's reason.
    Syntax(String),
    /// `version` is absent (`None`) or not one this build reads.
    Version(Option<i64>),
    /// A required key is absent.
    Missing(&'static str),
    /// A required key's value is not one the key takes.
    Invalid(&'static str),
    /// The folder already holds as many themes as are read.
    Full,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(why) | Self::Syntax(why) => write!(f, "{why}"),
            Self::Version(None) => write!(f, "no version"),
            Self::Version(Some(v)) if *v > VERSION => {
                write!(f, "version {v} is newer than {VERSION}")
            }
            Self::Version(Some(v)) => write!(f, "version {v} is not {VERSION}"),
            Self::Missing(key) => write!(f, "no {key}"),
            Self::Invalid(key) => write!(f, "{key} is not valid"),
            Self::Full => write!(f, "there are already {} themes", library::MAX_THEMES),
        }
    }
}

/// A theme file as read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parsed {
    pub(crate) theme: Theme,
    pub(crate) palette: Palette,
    /// What the file asked for and did not get, for the log.
    pub(crate) notes: Vec<String>,
}

/// The palette of two colors, nothing else set.
#[cfg(test)]
pub(crate) fn derived(seeds: &Seeds) -> Palette {
    derive::derive(seeds, &BTreeMap::new())
}

/// A name or an author as it is safe to show and to log: no control
/// characters, none that turn the direction of the text around it or
/// break its line, no space at either end, and no longer than
/// [`MAX_NAME_CHARS`]. Empty where nothing of it would be seen.
pub(crate) fn sanitized(text: &str) -> String {
    // Marks, embeddings and isolates of direction, the line and
    // paragraph separators, and spaces of no width.
    let unseen = |c: &char| {
        matches!(
            c,
            '\u{061c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
    };
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() && !unseen(c))
        .collect();
    // The joiners are kept for the scripts and emoji that need them,
    // but are no name alone.
    if kept
        .chars()
        .all(|c| c.is_whitespace() || matches!(c, '\u{200c}' | '\u{200d}'))
    {
        return String::new();
    }
    kept.trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim_end()
        .into()
}

/// A theme file's text as a theme, or why it is none.
pub(crate) fn parse(text: &str) -> Result<Parsed, Refusal> {
    // The parser's reason alone: its whole message quotes the line.
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| Refusal::Syntax(sanitized(e.message())))?;
    let mut notes = Vec::new();
    match table.get("version") {
        None => return Err(Refusal::Version(None)),
        Some(v) => match v.as_integer() {
            Some(VERSION) => {}
            Some(other) => return Err(Refusal::Version(Some(other))),
            None => return Err(Refusal::Invalid("version")),
        },
    }
    // A required key's text: absent and of the wrong kind are told apart.
    let text_of = |key: &'static str| -> Result<&str, Refusal> {
        table
            .get(key)
            .ok_or(Refusal::Missing(key))?
            .as_str()
            .ok_or(Refusal::Invalid(key))
    };
    let name = sanitized(text_of("name")?);
    if name.is_empty() {
        return Err(Refusal::Invalid("name"));
    }
    let author = match table.get("author").map(toml::Value::as_str) {
        Some(None) => {
            notes.push("author is not text".into());
            None
        }
        Some(Some(author)) => Some(sanitized(author)).filter(|a| !a.is_empty()),
        None => None,
    };
    let light = match text_of("appearance")? {
        "light" => true,
        "dark" => false,
        _ => return Err(Refusal::Invalid("appearance")),
    };
    let mut seed = |key: &'static str| -> Result<Rgba, Refusal> {
        let (c, sheer) = color::parse_hex(text_of(key)?).ok_or(Refusal::Invalid(key))?;
        if sheer {
            notes.push(format!("{key} takes no opacity. It is dropped"));
        }
        Ok(color::with_alpha(c, 255))
    };
    let seeds = Seeds {
        background: seed("background")?,
        accent: seed("accent")?,
        light,
    };
    let mut colors = BTreeMap::new();
    match table.get("colors") {
        None => {}
        Some(toml::Value::Table(set)) => {
            for (key, value) in set {
                if !COLORS.contains(&key.as_str()) {
                    notes.push(format!("{} is no color here", sanitized(key)));
                    continue;
                }
                let Some((c, sheer)) = value.as_str().and_then(color::parse_hex) else {
                    notes.push(format!(
                        "{key} = {} is not a color",
                        sanitized(&value.to_string())
                    ));
                    continue;
                };
                let keeps = WITH_OPACITY.contains(&key.as_str());
                if sheer && !keeps {
                    notes.push(format!("{key} takes no opacity. It is dropped"));
                }
                colors.insert(
                    key.clone(),
                    if keeps { c } else { color::with_alpha(c, 255) },
                );
            }
        }
        Some(_) => notes.push("colors is not a table".into()),
    }
    for key in table.keys() {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            notes.push(format!("{} is no key here", sanitized(key)));
        }
    }
    let theme = Theme {
        name,
        author,
        seeds,
        colors,
    };
    let (palette, moved) = theme.palette();
    notes.extend(moved);
    if notes.len() > MAX_NOTES {
        let more = notes.len() - MAX_NOTES;
        notes.truncate(MAX_NOTES);
        notes.push(format!("and {more} more"));
    }
    Ok(Parsed {
        theme,
        palette,
        notes,
    })
}

/// Whether the color `name` of [`COLORS`] keeps an opacity.
pub(crate) fn takes_opacity(name: &str) -> bool {
    WITH_OPACITY.contains(&name)
}

/// A background or an accent from the hex `text`, which takes no
/// opacity.
pub(crate) fn seed_color(text: &str) -> Option<Rgba> {
    match color::parse_hex(text)? {
        (c, false) => Some(c),
        (_, true) => None,
    }
}

/// Whether `id` can name a theme file: ASCII letters, digits, hyphens
/// and underscores, no built-in theme's name in any case, and no name
/// Windows keeps for a device.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !crate::settings::THEMES
            .iter()
            .any(|t| t.eq_ignore_ascii_case(id))
        && !WINDOWS_DEVICE_NAMES
            .iter()
            .any(|d| d.eq_ignore_ascii_case(id))
}

/// `text` (a theme's name, or a file's) as the start of an id: lower
/// case, each run of anything an id cannot hold as one hyphen, and
/// short enough to take a number after it. Empty where nothing of
/// `text` can be kept.
pub(crate) fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if out.len() == 48 {
            break;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').into()
}

/// The themes folder, beside the settings file.
pub(crate) fn dir() -> Option<PathBuf> {
    Some(crate::settings::path()?.parent()?.join("themes"))
}

#[cfg(test)]
mod tests;
