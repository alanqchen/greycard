//! A whole palette from two colors: the panel's surface and the
//! accent. Every other color is a step from one of the two, or a
//! lightness found for a contrast ratio, so a color the file sets
//! carries to the ones that step from it.

use std::collections::BTreeMap;

use super::Palette;
use super::color::{
    BLACK, INK, Rgba, WHITE, contrast, grey, grey_at, hex, ink_on, lab, reach, step, with_alpha,
};

/// What a theme file gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seeds {
    pub(crate) background: Rgba,
    pub(crate) accent: Rgba,
    /// Whether the theme is a light one. The file says so, and the
    /// background's own lightness is never used to guess it.
    pub(crate) light: bool,
}

/// The surfaces' steps from the panel's, in CIELAB lightness, and the
/// ratios the greys are found for.
struct Ladder {
    canvas: f64,
    base: f64,
    section_body: f64,
    raised: f64,
    hover: f64,
    pressed: f64,
    head: f64,
    head_hover: f64,
    head_control: f64,
    head_control_pressed: f64,
    section_divider: f64,
    border: f64,
    border_strong: f64,
    border_on_tint: f64,
    sheet: f64,
    track: f64,
    track_rest: f64,
    text: f64,
    text_secondary: f64,
    text_muted: f64,
    thumb: f64,
    thumb_hover: f64,
}

/// Charcoal's and Grey's, which agree to 0.01 on every step.
const DARK: Ladder = Ladder {
    canvas: -0.073,
    base: -0.035,
    section_body: 0.023,
    raised: 0.040,
    hover: 0.075,
    pressed: 0.111,
    head: 0.065,
    head_hover: 0.100,
    head_control: 0.143,
    head_control_pressed: 0.182,
    section_divider: -0.065,
    border: 0.085,
    border_strong: 0.143,
    border_on_tint: 0.278,
    sheet: 0.023,
    track: 0.060,
    track_rest: 0.060,
    text: 14.0,
    text_secondary: 7.0,
    text_muted: 3.5,
    thumb: 6.4,
    thumb_hover: 9.5,
};

/// Light's, whose hover, pressed and borders step darker.
const LIGHT: Ladder = Ladder {
    canvas: -0.131,
    base: -0.058,
    section_body: 0.028,
    raised: 0.050,
    hover: -0.043,
    pressed: -0.087,
    head: 0.085,
    head_hover: 0.116,
    head_control: 0.0,
    head_control_pressed: -0.050,
    section_divider: -0.116,
    border: -0.094,
    border_strong: -0.175,
    border_on_tint: -0.274,
    sheet: -0.032,
    track: -0.083,
    track_rest: -0.094,
    text: 12.2,
    text_secondary: 6.6,
    text_muted: 3.9,
    thumb: 3.9,
    thumb_hover: 6.2,
};

/// The lightest a dark theme's words go (Grey's), and the darkest a
/// light one's (Light's): past them the words glare.
const TEXT_LIGHTEST: f64 = 0.955;
const TEXT_DARKEST: f64 = 0.072;

/// The accent's hover and pressed, in lightness.
const ACCENT_HOVER: f64 = 0.066;
const ACCENT_PRESSED: f64 = -0.068;

/// The label colors the warning words start from (`Theme.label-*`).
const RED: Rgba = [0xe0, 0x64, 0x5c, 255];
const YELLOW: Rgba = [0xdc, 0xb6, 0x3c, 255];
const GREEN: Rgba = [0x55, 0xb4, 0x6e, 255];

/// Two surfaces closer than this read as one.
const APART: f64 = 1.06;

/// The least contrast for words, and for the dimmer things that only
/// have to be seen (muted words, the scroll bar's thumb).
const WORDS: f64 = 4.5;
const SEEN: f64 = 3.0;

/// The lightness words go toward to stand out from `surface`: 1.0
/// (white) on a dark theme and 0.0 (black) on a light one. A file can
/// call a black background light, or a white one dark, and then that
/// way has no room for [`WORDS`], so the words go the other way. One
/// of the two always has room: no color is under 4.5:1 against both
/// black and white.
fn words_toward(light: bool, surface: Rgba) -> f64 {
    let (end, toward) = if light { (BLACK, 0.0) } else { (WHITE, 1.0) };
    if contrast(end, surface) >= WORDS {
        toward
    } else {
        1.0 - toward
    }
}

/// The palette of `seeds`, with the colors `set` names (by their
/// names in a theme file) taken as given and the ones that step from
/// them following.
pub(crate) fn derive(seeds: &Seeds, set: &BTreeMap<String, Rgba>) -> Palette {
    let light = seeds.light;
    let k = if light { &LIGHT } else { &DARK };
    let pick = |name: &str, derived: Rgba| set.get(name).copied().unwrap_or(derived);
    let surface = with_alpha(seeds.background, 255);
    let accent = with_alpha(seeds.accent, 255);
    let toward = words_toward(light, surface);
    let lighter = toward == 1.0;

    let canvas = pick("window_background", step(surface, k.canvas));
    let base = pick("surface_sunken", step(surface, k.base));
    let raised = pick("control_background", step(surface, k.raised));
    let hover = pick("control_hover", step(surface, k.hover));
    let pressed = pick("control_pressed", step(surface, k.pressed));
    let section_body = pick("section_background", step(surface, k.section_body));
    let head = pick("section_header", step(surface, k.head));
    let head_hover = pick("section_header_hover", step(head, k.head_hover - k.head));
    let head_control = pick(
        "section_header_control",
        step(head, k.head_control - k.head),
    );
    let head_control_pressed = step(head_control, k.head_control_pressed - k.head_control);
    // The line under a section is a groove, darker than the panel.
    // Where there is no room for one (a black panel) or the header is
    // as dark as the groove, it is a line the other way.
    let groove = step(surface, k.section_divider);
    let section_divider = pick(
        "section_divider",
        if contrast(groove, head) >= APART {
            groove
        } else {
            let by = k.border_strong.abs();
            step(head, if light { -by } else { by })
        },
    );
    let border = pick("border", step(surface, k.border));
    let border_strong = pick("border_strong", step(surface, k.border_strong));
    let border_on_tint = step(surface, k.border_on_tint);
    let sheet = pick("grid_background", step(surface, k.sheet));

    // The main words stop short of pure white or black.
    let softened = |c: Rgba| {
        let l = lab(c).l;
        grey(if lighter {
            l.min(TEXT_LIGHTEST)
        } else {
            l.max(TEXT_DARKEST)
        })
    };
    let text = pick("text", softened(grey_at(surface, k.text, lighter)));
    let text_secondary = pick(
        "text_secondary",
        grey_at(surface, k.text_secondary, lighter),
    );
    let text_muted = pick("text_muted", grey_at(surface, k.text_muted, lighter));
    let text_strong = pick("text_active", if lighter { WHITE } else { BLACK });

    let accent_hover = pick("accent_hover", step(accent, ACCENT_HOVER));
    let accent_pressed = pick("accent_pressed", step(accent, ACCENT_PRESSED));
    let accent_muted = with_alpha(accent, 0x40);
    let accent_text = pick("accent_text", reach(lab(accent), toward, surface, WORDS));
    let accent_dark = reach(lab(accent), 0.0, WHITE, 8.0);
    let accent_dark_muted = with_alpha(accent_dark, 0x66);
    let fill = pick("slider_fill", accent);
    let selection_ring = pick("selection_border", with_alpha(accent, 0x99));
    let selection = pick(
        "selection_background",
        if light {
            with_alpha(accent_text, 0x38)
        } else {
            with_alpha(accent, 0x26)
        },
    );
    let focus_ring = pick(
        "focus_ring",
        if light {
            accent_text
        } else {
            with_alpha(accent, 0x99)
        },
    );
    let on_accent = ink_on(accent);
    // White, as every built-in theme's, until it would be lost on the
    // fill. (White on the built-in blue is 2.4:1.)
    let knob = if contrast(WHITE, fill) >= 2.0 {
        WHITE
    } else {
        INK
    };

    let word = |c: Rgba| reach(lab(c), toward, surface, WORDS);
    let warn_red = pick("error_text", word(RED));
    let warn_yellow = pick("warning_text", word(YELLOW));
    let ok_green = pick("success_text", word(GREEN));
    let warn_fill = if light { warn_red } else { RED };
    let on_warn = ink_on(warn_fill);

    let scrollbar_thumb = pick("scrollbar_thumb", grey_at(surface, k.thumb, lighter));
    let scrollbar_thumb_hover = pick(
        "scrollbar_thumb_hover",
        grey_at(surface, k.thumb_hover, lighter),
    );
    let scrollbar_track = pick("scrollbar_track", step(surface, k.track));
    let scrollbar_track_rest = step(surface, k.track_rest);
    let hover_veil = pick(
        "grid_hover",
        if light {
            [0, 0, 0, 0x10]
        } else {
            [255, 255, 255, 0x0d]
        },
    );

    Palette {
        light,
        surface,
        accent,
        warn_fill,
        on_warn,
        canvas,
        base,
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
        scrollbar_track_rest,
        on_accent,
        knob,
    }
}

/// Holds each color a file can set to its least contrast against the
/// panel, whatever the file set: [`WORDS`] for words and warnings,
/// [`SEEN`] for muted words and the scroll bar's thumb. A color under
/// its floor is moved in lightness until it holds. Returns one line
/// for each color moved, with what it was.
///
/// The ink on the accent is not held: no file sets it, and it is
/// already the better of the two inks.
pub(crate) fn hold_floors(p: &mut Palette) -> Vec<String> {
    let surface = p.surface;
    let toward = words_toward(p.light, surface);
    let mut moved = Vec::new();
    let mut hold = |name: &str, c: &mut Rgba, floor: f64| {
        let was = *c;
        let opaque = with_alpha(was, 255);
        if contrast(opaque, surface) >= floor {
            *c = opaque;
            return;
        }
        *c = reach(lab(opaque), toward, surface, floor);
        moved.push(format!(
            "{name} {} is {:.1}:1, under {floor}:1; shown as {}",
            hex(was),
            contrast(opaque, surface),
            hex(*c),
        ));
    };
    hold("text", &mut p.text, WORDS);
    hold("text_secondary", &mut p.text_secondary, WORDS);
    hold("text_active", &mut p.text_strong, WORDS);
    hold("accent_text", &mut p.accent_text, WORDS);
    hold("error_text", &mut p.warn_red, WORDS);
    hold("warning_text", &mut p.warn_yellow, WORDS);
    hold("success_text", &mut p.ok_green, WORDS);
    hold("text_muted", &mut p.text_muted, SEEN);
    hold("scrollbar_thumb", &mut p.scrollbar_thumb, SEEN);
    moved
}
