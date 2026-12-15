//! The top bar's Export menu (§948): the two fixed quick exports, which
//! presets it lists and in what order, and each row's second line.
//!
//! What is here is the part with no window. The menu's exports are
//! started by `panel::export_menu`.

use crate::export_queue::{beside_said, edge_said, format_said};
use crate::sheet::{self, ExportPreset, Sheet};
use crate::tr;
use greycard_render::export::{Output, Space};

/// How many presets the menu lists itself. The rest are under More
/// presets.
pub const LISTED: usize = 3;

/// How many names the list of presets last exported with keeps.
pub const RECENT: usize = 10;

/// Small JPEG: the dialog's defaults at a long edge of 2048.
pub fn small() -> Sheet {
    Sheet {
        size: "2048".into(),
        ..Sheet::default()
    }
}

/// Full-size JPEG: the dialog's defaults, which are a JPEG at the
/// picture's own size.
pub fn full() -> Sheet {
    Sheet::default()
}

/// `name` exported with: at the front of `recent`, taken from wherever
/// it was further down, and the list cut to [`RECENT`].
pub fn used(recent: &mut Vec<String>, name: &str) {
    recent.retain(|n| n != name);
    recent.insert(0, name.to_string());
    recent.truncate(RECENT);
}

/// `recent` without the names that are no preset's any more, each as
/// its preset is written now.
pub fn pruned(recent: &[String], presets: &[ExportPreset]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in recent {
        if let Some(p) = sheet::find(presets, name)
            && !out.contains(&p.name)
        {
            out.push(p.name.clone());
        }
    }
    out
}

/// The presets the menu lists and the ones under More presets. The
/// first are those of `recent` that are still presets, the latest
/// first, filled to [`LISTED`] from the others by name. The second
/// are the others, by name. A preset named as the picker's None is in
/// neither, as the dialog's picker leaves it out.
pub fn listed<'a>(
    presets: &'a [ExportPreset],
    recent: &[String],
) -> (Vec<&'a ExportPreset>, Vec<&'a ExportPreset>) {
    let mut first: Vec<&ExportPreset> = pruned(recent, presets)
        .iter()
        .filter_map(|n| sheet::find(presets, n))
        .take(LISTED)
        .collect();
    let mut others: Vec<&ExportPreset> = presets
        .iter()
        .filter(|p| !sheet::reserved(&p.name))
        .filter(|p| !first.iter().any(|f| f.name == p.name))
        .collect();
    others.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    let fill = LISTED.saturating_sub(first.len()).min(others.len());
    first.extend(others.drain(..fill));
    (first, others)
}

/// The format and size of `sheet` in the export queue's words, the
/// picture's own size as "Full size": "JPEG, quality 92 · 2048 px".
pub fn format_and_size(sheet: &Sheet) -> String {
    let settings = sheet.settings();
    let size = edge_said(&settings).unwrap_or_else(|| {
        // The Export menu: a row's size when it exports at the picture's own size
        tr!("Full size")
    });
    format!("{} · {size}", format_said(&settings))
}

/// A quick export's or a preset's second line: its format and size,
/// then its color space when that is not sRGB, then Watermark and
/// Border when they are on.
pub fn line(sheet: &Sheet) -> String {
    let settings = sheet.settings();
    let mut parts = vec![format_and_size(sheet)];
    if !matches!(settings.space, Output::Space(Space::Srgb)) {
        parts.push(settings.space.name().into_owned());
    }
    if settings.watermark.is_some() {
        parts.push(tr!("Watermark"));
    }
    if settings.border.is_some() {
        parts.push(tr!("Border"));
    }
    parts.join(" · ")
}

/// Where `sheet` writes when it names a subfolder, as the export
/// queue says it: "proofs, next to each original". None when it
/// writes to a folder chosen.
pub fn beside(sheet: &Sheet) -> Option<String> {
    sheet
        .subfolder()
        .ok()
        .flatten()
        .map(|sub| beside_said(&sub))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str) -> ExportPreset {
        ExportPreset {
            name: name.into(),
            sheet: Sheet::default(),
        }
    }

    fn names(list: &[&ExportPreset]) -> Vec<String> {
        list.iter().map(|p| p.name.clone()).collect()
    }

    /// The two quick exports say what they write in the queue's words,
    /// and differ from the dialog's defaults by the size alone.
    #[test]
    fn the_quick_exports_are_the_defaults_at_two_sizes() {
        assert_eq!(line(&small()), "JPEG, quality 92 · 2048 px");
        assert_eq!(line(&full()), "JPEG, quality 92 · Full size");
        assert_eq!(full(), Sheet::default());
        assert_eq!(
            small(),
            Sheet {
                size: "2048".into(),
                ..Sheet::default()
            }
        );
    }

    /// A preset's line adds what tells it from another of its format
    /// and size: a color space that is not sRGB, a watermark, a
    /// border. Its subfolder is said apart.
    #[test]
    fn a_preset_s_line_adds_its_space_mark_and_border() {
        let archive = Sheet {
            format: "TIFF 16-bit".into(),
            space: "Adobe RGB".into(),
            ..Sheet::default()
        };
        assert_eq!(line(&archive), "TIFF 16-bit · Full size · Adobe RGB");
        let web = Sheet {
            size: "2048".into(),
            mark: sheet::MARK_TEXT.into(),
            mark_text: "me".into(),
            border: true,
            ..Sheet::default()
        };
        assert_eq!(
            line(&web),
            "JPEG, quality 92 · 2048 px · Watermark · Border"
        );
        assert_eq!(format_and_size(&web), "JPEG, quality 92 · 2048 px");
        let custom = Sheet {
            size: "Custom".into(),
            custom: "1080".into(),
            quality: 90.0,
            ..Sheet::default()
        };
        assert_eq!(line(&custom), "JPEG, quality 90 · 1080 px");
        assert_eq!(beside(&web), None);
        let proofs = Sheet {
            subfolder: " proofs ".into(),
            ..Sheet::default()
        };
        assert_eq!(
            beside(&proofs).as_deref(),
            Some("proofs, next to each original")
        );
    }

    /// Up to three presets are listed, the ones last exported with
    /// first and the rest by name. A fourth puts the others under More
    /// presets, by name.
    #[test]
    fn the_presets_are_listed_latest_first_then_by_name() {
        assert_eq!(listed(&[], &[]), (Vec::new(), Vec::new()));
        let two = [preset("Web"), preset("Archive")];
        let (first, more) = listed(&two, &[]);
        assert_eq!(names(&first), ["Archive", "Web"]);
        assert!(more.is_empty());
        let five = [
            preset("Web 2048"),
            preset("print"),
            preset("Archive"),
            preset("Instagram"),
            preset("Client proofs"),
            // Never listed: the picker's None in another case.
            preset("none"),
        ];
        let (first, more) = listed(&five, &[]);
        assert_eq!(names(&first), ["Archive", "Client proofs", "Instagram"]);
        assert_eq!(names(&more), ["print", "Web 2048"]);
        let recent = vec!["print".to_string(), "Web 2048".to_string()];
        let (first, more) = listed(&five, &recent);
        assert_eq!(names(&first), ["print", "Web 2048", "Archive"]);
        assert_eq!(names(&more), ["Client proofs", "Instagram"]);
        // More used than are listed: the three latest.
        let recent: Vec<String> = ["Instagram", "Archive", "print", "Web 2048"]
            .map(String::from)
            .to_vec();
        let (first, more) = listed(&five, &recent);
        assert_eq!(names(&first), ["Instagram", "Archive", "print"]);
        assert_eq!(names(&more), ["Client proofs", "Web 2048"]);
    }

    /// A preset exported with goes to the front of the list once, and
    /// a name that is no preset's any more is dropped when the list is
    /// read.
    #[test]
    fn the_recent_list_moves_a_name_up_and_drops_a_deleted_one() {
        let mut recent = Vec::new();
        used(&mut recent, "Web");
        used(&mut recent, "Print");
        used(&mut recent, "Web");
        assert_eq!(recent, ["Web", "Print"]);
        for i in 0..RECENT + 2 {
            used(&mut recent, &format!("p{i}"));
        }
        assert_eq!(recent.len(), RECENT);
        let presets = [preset("Web"), preset("Archive")];
        let recent: Vec<String> = ["Gone", "web", "Web", "Archive"].map(String::from).to_vec();
        assert_eq!(pruned(&recent, &presets), ["Web", "Archive"]);
        let (first, _) = listed(&presets, &recent);
        assert_eq!(names(&first), ["Web", "Archive"]);
    }
}
