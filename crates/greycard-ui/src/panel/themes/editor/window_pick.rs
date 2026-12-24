//! Pick from the window: which of a theme's colors is drawn at a
//! point. The window is drawn once, off screen, with each color
//! replaced by a flat marker color of its own, and the marker under
//! the pointer names the color. What is drawn in no theme color (the
//! picture, a color every theme shares, a blend of two) has no marker
//! and so no name.

use crate::themes::{self, Palette};

type Rgba = [u8; 4];

/// The colors a table has that a file cannot name, each with the
/// named color it is made from, whose marker it takes.
const MADE_FROM: [(&str, &str); 13] = [
    ("hover", "control_background"),
    ("pressed", "control_background"),
    ("head_hover", "section_header"),
    ("head_control", "section_header"),
    ("head_control_pressed", "section_header"),
    ("border_on_tint", "border_strong"),
    ("accent_hover", "accent"),
    ("accent_pressed", "accent"),
    ("accent_muted", "accent"),
    ("accent_dark", "accent"),
    ("accent_dark_muted", "accent"),
    ("scrollbar_thumb_hover", "scrollbar_thumb"),
    ("scrollbar_track_rest", "scrollbar_track"),
];

/// The colors drawn as words or thin marks. Under the pointer they
/// cover few pixels beside the surface they are on, and are what was
/// pointed at.
const WORDS: [&str; 8] = [
    "text",
    "text_secondary",
    "text_muted",
    "text_active",
    "accent_text",
    "error_text",
    "warning_text",
    "success_text",
];

/// How far from the pointer a marker is looked for, in the drawing's
/// pixels, and the fewest pixels of words that count as words.
const REACH: i64 = 3;
const FEWEST_WORD_PIXELS: usize = 3;

/// The keys the editor knows a color by: the two colors, then the
/// names a file can set.
fn keys() -> impl Iterator<Item = &'static str> {
    ["background", "accent"].into_iter().chain(
        themes::GROUPS
            .iter()
            .flat_map(|(_, names)| names.iter().copied()),
    )
}

/// The marker of the key at `at` of [`keys`]: opaque, never a grey,
/// and different from every other.
fn marker(at: usize) -> Rgba {
    // In range for the 25 keys there are: the red alone tells them apart.
    let at = at as u32;
    [
        (16 + at * 7) as u8,
        (250 - at * 5) as u8,
        (20 + (at * 53) % 200) as u8,
        255,
    ]
}

fn marker_of(key: &str) -> Option<Rgba> {
    keys().position(|k| k == key).map(marker)
}

/// `palette` with every theme color replaced by its marker. The inks
/// on the accent and on a warning stay as they are, since they follow
/// from a color and are not set.
pub(crate) fn marked(palette: &Palette) -> Palette {
    let mut p = palette.clone();
    for (at, key) in keys().enumerate() {
        match key {
            "background" => p.surface = marker(at),
            "accent" => p.accent = marker(at),
            name => {
                if let Some(slot) = p.color_mut(name) {
                    *slot = marker(at);
                }
            }
        }
    }
    for (field, from) in MADE_FROM {
        let Some(m) = marker_of(from) else { continue };
        let slot = match field {
            "hover" => &mut p.hover,
            "pressed" => &mut p.pressed,
            "head_hover" => &mut p.head_hover,
            "head_control" => &mut p.head_control,
            "head_control_pressed" => &mut p.head_control_pressed,
            "border_on_tint" => &mut p.border_on_tint,
            "accent_hover" => &mut p.accent_hover,
            "accent_pressed" => &mut p.accent_pressed,
            "accent_muted" => &mut p.accent_muted,
            "accent_dark" => &mut p.accent_dark,
            "accent_dark_muted" => &mut p.accent_dark_muted,
            "scrollbar_thumb_hover" => &mut p.scrollbar_thumb_hover,
            _ => &mut p.scrollbar_track_rest,
        };
        *slot = m;
    }
    p
}

/// The window as drawn in markers.
pub(crate) struct Shot {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Four bytes a pixel, in rows from the top.
    pub(crate) rgba: Vec<u8>,
    /// The drawing's pixels to one of the window's points.
    pub(crate) scale: f32,
}

impl Shot {
    fn key_of_pixel(&self, x: i64, y: i64) -> Option<&'static str> {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 4;
        let px = self.rgba.get(at..at + 3)?;
        keys()
            .enumerate()
            .find(|(i, _)| marker(*i)[..3] == *px)
            .map(|(_, key)| key)
    }

    /// The key of the color at the window's point `x`, `y`, or none
    /// where what is drawn there is no theme color. Words within
    /// [`REACH`] win over the surface they are on. Otherwise it is the
    /// color under the point itself, or the most common one around it
    /// where the point is on a blended edge.
    pub(crate) fn key_at(&self, x: f32, y: f32) -> Option<&'static str> {
        let (cx, cy) = ((x * self.scale) as i64, (y * self.scale) as i64);
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        for dy in -REACH..=REACH {
            for dx in -REACH..=REACH {
                if let Some(key) = self.key_of_pixel(cx + dx, cy + dy) {
                    match counts.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, n)) => *n += 1,
                        None => counts.push((key, 1)),
                    }
                }
            }
        }
        let most = |words: bool| {
            counts
                .iter()
                .filter(|(key, _)| WORDS.contains(key) == words)
                .max_by_key(|(_, n)| *n)
                .copied()
        };
        if let Some((key, n)) = most(true)
            && n >= FEWEST_WORD_PIXELS
        {
            return Some(key);
        }
        self.key_of_pixel(cx, cy)
            .or_else(|| most(false).map(|(key, _)| key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(width: u32, height: u32, fill: &str) -> Shot {
        let m = marker_of(fill).unwrap();
        Shot {
            width,
            height,
            rgba: m.repeat((width * height) as usize),
            scale: 1.0,
        }
    }

    fn put(shot: &mut Shot, x: u32, y: u32, c: Rgba) {
        let at = ((y * shot.width + x) * 4) as usize;
        shot.rgba[at..at + 4].copy_from_slice(&c);
    }

    /// Every key has a marker of its own that is no grey, and a
    /// marked palette has a marker in every named color.
    #[test]
    fn every_color_has_its_own_marker() {
        let all: Vec<Rgba> = (0..keys().count()).map(marker).collect();
        for (at, m) in all.iter().enumerate() {
            assert!(!all[..at].contains(m), "{at}");
            assert!(!(m[0] == m[1] && m[1] == m[2]), "{at}");
        }
        let real = themes::derived(&themes::Seeds {
            background: [0x20, 0x20, 0x20, 255],
            accent: [0x6e, 0xa8, 0xff, 255],
            light: false,
        });
        let p = marked(&real);
        assert_eq!(p.surface, marker_of("background").unwrap());
        assert_eq!(p.accent, marker_of("accent").unwrap());
        for (_, names) in themes::GROUPS {
            for name in names {
                assert_eq!(p.color(name), marker_of(name), "{name}");
            }
        }
        assert_eq!(p.accent_muted, p.accent);
        assert_eq!(p.border_on_tint, p.border_strong);
        assert_eq!(p.on_accent, real.on_accent);
        assert_eq!(p.light, real.light);
    }

    /// The color under the point is named. A few pixels of words near
    /// it win over their surface, one stray pixel does not, a blended
    /// pixel takes the color around it, and what is no marker or is
    /// off the drawing has no name. A point is scaled to the drawing.
    #[test]
    fn the_marker_under_the_point_names_the_color() {
        let mut s = shot(20, 20, "section_header");
        assert_eq!(s.key_at(10.0, 10.0), Some("section_header"));
        put(&mut s, 12, 10, marker_of("text").unwrap());
        assert_eq!(s.key_at(10.0, 10.0), Some("section_header"));
        put(&mut s, 12, 11, marker_of("text").unwrap());
        put(&mut s, 12, 12, marker_of("text").unwrap());
        assert_eq!(s.key_at(10.0, 10.0), Some("text"));
        assert_eq!(s.key_at(3.0, 3.0), Some("section_header"));

        let mut edge = shot(20, 20, "border");
        put(&mut edge, 10, 10, [1, 2, 3, 255]);
        assert_eq!(edge.key_at(10.0, 10.0), Some("border"));

        let photo = Shot {
            width: 20,
            height: 20,
            rgba: [90, 90, 90, 255].repeat(400),
            scale: 1.0,
        };
        assert_eq!(photo.key_at(10.0, 10.0), None);
        assert_eq!(s.key_at(-50.0, 10.0), None);
        assert_eq!(s.key_at(500.0, 500.0), None);

        let mut dense = shot(40, 40, "border");
        dense.scale = 2.0;
        for y in 20..40 {
            for x in 0..40 {
                put(&mut dense, x, y, marker_of("accent").unwrap());
            }
        }
        assert_eq!(dense.key_at(10.0, 5.0), Some("border"));
        assert_eq!(dense.key_at(10.0, 15.0), Some("accent"));
    }
}
