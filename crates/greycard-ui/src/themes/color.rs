//! Color math for a derived palette: sRGB to and from OKLab, a
//! contrast ratio, and a lightness found for a ratio.
//!
//! A color is moved in lightness with its hue kept, which OKLab does
//! well: a blue stays blue as it darkens, where CIELAB turns it toward
//! purple. OKLab's own lightness is too steep near black, though. A
//! step that lifts Charcoal's panel to its hover lifts a black one
//! from #000000 to #010101. So the lightness here is the revised one,
//! `Lr`, that OKLab's author gives for this (Björn Ottosson, "Okhsv
//! and Okhsl", 2021). It follows CIELAB's closely, and the same step
//! from black gives #0e0e0e.

/// Red, green, blue, opacity.
pub(crate) type Rgba = [u8; 4];

pub(crate) const WHITE: Rgba = [255, 255, 255, 255];
pub(crate) const BLACK: Rgba = [0, 0, 0, 255];
/// The dark ink of the built-in themes (`Theme.on-accent`).
pub(crate) const INK: Rgba = [0x10, 0x10, 0x10, 255];

/// OKLab, with the revised lightness `Lr` (0 to 1) in place of its
/// own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Oklab {
    pub(crate) l: f64,
    pub(crate) a: f64,
    pub(crate) b: f64,
}

fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Relative luminance, as WCAG has it.
pub(crate) fn luminance(c: Rgba) -> f64 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// The contrast ratio of two opaque colors, 1 to 21.
pub(crate) fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The constants of `Lr`, as its author gives them.
const K1: f64 = 0.206;
const K2: f64 = 0.03;
const K3: f64 = (1.0 + K1) / (1.0 + K2);

/// OKLab's lightness as `Lr`.
fn revised(l: f64) -> f64 {
    let x = K3 * l - K1;
    0.5 * (x + (x * x + 4.0 * K2 * K3 * l).sqrt())
}

/// `Lr` as OKLab's lightness: [`revised`] undone.
fn unrevised(lr: f64) -> f64 {
    lr * (lr + K1) / (K3 * (lr + K2))
}

pub(crate) fn oklab(c: Rgba) -> Oklab {
    let (r, g, b) = (linear(c[0]), linear(c[1]), linear(c[2]));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Oklab {
        l: revised(0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s),
        a: 1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        b: 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    }
}

/// Linear sRGB, which may be out of range.
fn linear_of(c: Oklab) -> [f64; 3] {
    let lightness = unrevised(c.l);
    let l = (lightness + 0.396_337_777_4 * c.a + 0.215_803_757_3 * c.b).powi(3);
    let m = (lightness - 0.105_561_345_8 * c.a - 0.063_854_172_8 * c.b).powi(3);
    let s = (lightness - 0.089_484_177_5 * c.a - 1.291_485_548_0 * c.b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

fn in_range(rgb: [f64; 3]) -> bool {
    rgb.iter().all(|v| (-0.0005..=1.0005).contains(v))
}

/// The opaque color of `c`, its lightness held to 0..1. One that
/// sRGB cannot show is brought back by lowering its chroma, which
/// keeps its lightness and hue.
pub(crate) fn color(c: Oklab) -> Rgba {
    let l = c.l.clamp(0.0, 1.0);
    // The two ends have no chroma. Found by the search below they
    // could come out a step short of black or white.
    if l == 0.0 {
        return BLACK;
    }
    if l == 1.0 {
        return WHITE;
    }
    let at = |k: f64| {
        linear_of(Oklab {
            l,
            a: c.a * k,
            b: c.b * k,
        })
    };
    let mut rgb = at(1.0);
    if !in_range(rgb) {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if in_range(at(mid)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        rgb = at(lo);
    }
    let byte = |v: f64| (encoded(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    [byte(rgb[0]), byte(rgb[1]), byte(rgb[2]), 255]
}

/// `c` a step lighter (or, below zero, darker), its hue kept.
pub(crate) fn step(c: Rgba, by: f64) -> Rgba {
    let at = oklab(c);
    color(Oklab { l: at.l + by, ..at })
}

/// A neutral grey of this lightness.
pub(crate) fn grey(l: f64) -> Rgba {
    color(Oklab { l, a: 0.0, b: 0.0 })
}

pub(crate) fn with_alpha(c: Rgba, alpha: u8) -> Rgba {
    [c[0], c[1], c[2], alpha]
}

/// `from`, moved in lightness toward `to` (0 or 1) only as far as it
/// takes for `holds` to be true of it: `from` itself where it holds
/// already, and the far end where nothing does. A fixed number of
/// rounds, whatever the colors.
pub(crate) fn move_until(from: Oklab, to: f64, holds: impl Fn(Rgba) -> bool) -> Rgba {
    let at = |l: f64| color(Oklab { l, ..from });
    if holds(at(from.l)) {
        return at(from.l);
    }
    if !holds(at(to)) {
        return at(to);
    }
    let (mut near, mut far) = (from.l, to);
    for _ in 0..24 {
        let mid = (near + far) / 2.0;
        if holds(at(mid)) {
            far = mid;
        } else {
            near = mid;
        }
    }
    at(far)
}

/// `from`, moved in lightness toward `to` (0 or 1) only as far as it
/// takes to hold `ratio` against `on`.
pub(crate) fn reach(from: Oklab, to: f64, on: Rgba, ratio: f64) -> Rgba {
    move_until(from, to, |c| contrast(c, on) >= ratio)
}

/// The neutral grey that holds `ratio` against `on` and no more,
/// lighter than it or darker.
pub(crate) fn grey_at(on: Rgba, ratio: f64, lighter: bool) -> Rgba {
    let from = Oklab {
        l: oklab(on).l,
        a: 0.0,
        b: 0.0,
    };
    reach(from, if lighter { 1.0 } else { 0.0 }, on, ratio)
}

/// Whichever of the dark ink and white reads better on `fill`.
pub(crate) fn ink_on(fill: Rgba) -> Rgba {
    if contrast(INK, fill) >= contrast(WHITE, fill) {
        INK
    } else {
        WHITE
    }
}

/// `#rrggbb` or `#rrggbbaa`, and whether it carried an opacity.
pub(crate) fn parse_hex(text: &str) -> Option<(Rgba, bool)> {
    let hex = text.strip_prefix('#')?;
    // Digits alone: `from_str_radix` would take a sign.
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) || (hex.len() != 6 && hex.len() != 8) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some(([byte(0)?, byte(2)?, byte(4)?, alpha], hex.len() == 8))
}

/// `c` as a file writes it: `#rrggbb`, or `#rrggbbaa` where it is
/// not opaque.
pub(crate) fn hex(c: Rgba) -> String {
    if c[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
    }
}
