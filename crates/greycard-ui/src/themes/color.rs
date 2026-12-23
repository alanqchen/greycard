//! Color math for a derived palette: sRGB to and from CIELAB, a
//! contrast ratio, and a lightness found for a ratio.
//!
//! Steps are taken in CIELAB's lightness and not OKLab's. OKLab's is
//! too steep near black: a step that lifts Charcoal's panel to its
//! hover lifts a black one from #000000 to #010101.

/// Red, green, blue, opacity.
pub(crate) type Rgba = [u8; 4];

pub(crate) const WHITE: Rgba = [255, 255, 255, 255];
pub(crate) const BLACK: Rgba = [0, 0, 0, 255];
/// The dark ink of the built-in themes (`Theme.on-accent`).
pub(crate) const INK: Rgba = [0x10, 0x10, 0x10, 255];

/// CIELAB under D65, its lightness from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lab {
    pub(crate) l: f64,
    pub(crate) a: f64,
    pub(crate) b: f64,
}

const WHITE_POINT: [f64; 3] = [0.950_47, 1.0, 1.088_83];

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

pub(crate) fn lab(c: Rgba) -> Lab {
    let (r, g, b) = (linear(c[0]), linear(c[1]), linear(c[2]));
    let xyz = [
        0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
        0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b,
        0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b,
    ];
    let f = |t: f64| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let [x, y, z] = [
        f(xyz[0] / WHITE_POINT[0]),
        f(xyz[1] / WHITE_POINT[1]),
        f(xyz[2] / WHITE_POINT[2]),
    ];
    Lab {
        l: (116.0 * y - 16.0) / 100.0,
        a: 500.0 * (x - y),
        b: 200.0 * (y - z),
    }
}

/// Linear sRGB, which may be out of range.
fn linear_of(lab: Lab) -> [f64; 3] {
    let y = (lab.l * 100.0 + 16.0) / 116.0;
    let x = lab.a / 500.0 + y;
    let z = y - lab.b / 200.0;
    let f = |t: f64| {
        if t > 0.206_893 {
            t * t * t
        } else {
            (t - 16.0 / 116.0) / 7.787
        }
    };
    let (x, y, z) = (
        f(x) * WHITE_POINT[0],
        f(y) * WHITE_POINT[1],
        f(z) * WHITE_POINT[2],
    );
    [
        3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z,
        -0.969_266_0 * x + 1.876_010_8 * y + 0.041_556_0 * z,
        0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z,
    ]
}

fn in_range(rgb: [f64; 3]) -> bool {
    rgb.iter().all(|v| (-0.0005..=1.0005).contains(v))
}

/// The opaque color of `lab`, its lightness held to 0..1. One that
/// sRGB cannot show is brought back by lowering its chroma, which
/// keeps its lightness and hue.
pub(crate) fn color(lab: Lab) -> Rgba {
    let l = lab.l.clamp(0.0, 1.0);
    let at = |k: f64| {
        linear_of(Lab {
            l,
            a: lab.a * k,
            b: lab.b * k,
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
    let at = lab(c);
    color(Lab { l: at.l + by, ..at })
}

/// A neutral grey of this lightness.
pub(crate) fn grey(l: f64) -> Rgba {
    color(Lab { l, a: 0.0, b: 0.0 })
}

pub(crate) fn with_alpha(c: Rgba, alpha: u8) -> Rgba {
    [c[0], c[1], c[2], alpha]
}

/// `from`, moved in lightness toward `to` (0 or 1) only as far as it
/// takes to hold `ratio` against `on`: `from` itself where it holds
/// already, and the far end where nothing does. A fixed number of
/// rounds, whatever the colors.
pub(crate) fn reach(from: Lab, to: f64, on: Rgba, ratio: f64) -> Rgba {
    let at = |l: f64| color(Lab { l, ..from });
    if contrast(at(from.l), on) >= ratio {
        return at(from.l);
    }
    if contrast(at(to), on) < ratio {
        return at(to);
    }
    let (mut near, mut far) = (from.l, to);
    for _ in 0..24 {
        let mid = (near + far) / 2.0;
        if contrast(at(mid), on) >= ratio {
            far = mid;
        } else {
            near = mid;
        }
    }
    at(far)
}

/// The neutral grey that holds `ratio` against `on` and no more,
/// lighter than it or darker.
pub(crate) fn grey_at(on: Rgba, ratio: f64, lighter: bool) -> Rgba {
    let from = Lab {
        l: lab(on).l,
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

/// `#rrggbb` or `#rrggbbaa`; whether it carried an opacity.
pub(crate) fn parse_hex(text: &str) -> Option<(Rgba, bool)> {
    let hex = text.strip_prefix('#')?;
    if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some(([byte(0)?, byte(2)?, byte(4)?, alpha], hex.len() == 8))
}

pub(crate) fn hex(c: Rgba) -> String {
    if c[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
    }
}
