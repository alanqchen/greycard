//! A whole palette from two colors: the panel's surface and the
//! accent. Every other color is a step from one of the two, or a
//! lightness found for a contrast ratio, so a color the file sets
//! carries to the ones that step from it.

use std::collections::BTreeMap;

use super::Palette;
use super::color::{
    BLACK, INK, Rgba, WHITE, contrast, grey, grey_at, hex, ink_on, lab, luminance, reach, step,
    with_alpha,
};

/// What a theme file gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seeds {
    pub(crate) background: Rgba,
    pub(crate) accent: Rgba,
    /// None for the background's own word.
    pub(crate) light: Option<bool>,
}

/// A background under this luminance is a dark theme's: where black
/// words and white ones read equally well on it.
const DARK_UNDER: f64 = 0.179;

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

/// The palette of `seeds`, with the colors `set` names (by their
/// names in a theme file) taken as given and the ones that step from
/// them following.
pub(crate) fn derive(seeds: &Seeds, set: &BTreeMap<String, Rgba>) -> Palette {
    let light = seeds
        .light
        .unwrap_or_else(|| luminance(seeds.background) >= DARK_UNDER);
    let k = if light { &LIGHT } else { &DARK };
    let pick = |name: &str, derived: Rgba| set.get(name).copied().unwrap_or(derived);
    let surface = with_alpha(seeds.background, 255);
    let accent = with_alpha(seeds.accent, 255);
    // Toward the words: lighter on a dark theme.
    let away = if light { 0.0 } else { 1.0 };

    let canvas = pick("canvas", step(surface, k.canvas));
    let base = pick("chrome", step(surface, k.base));
    let raised = pick("surface_raised", step(surface, k.raised));
    let hover = pick("hover_background", step(surface, k.hover));
    let pressed = pick("pressed_background", step(surface, k.pressed));
    let section_body = pick("section_background", step(surface, k.section_body));
    let head = pick("header_background", step(surface, k.head));
    let head_hover = pick("header_hover_background", step(head, k.head_hover - k.head));
    let head_control = pick(
        "header_control_background",
        step(head, k.head_control - k.head),
    );
    let head_control_pressed = pick(
        "header_control_pressed_background",
        step(head_control, k.head_control_pressed - k.head_control),
    );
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
    let border_on_tint = pick("border_on_tint", step(surface, k.border_on_tint));
    let sheet = pick("grid_background", step(surface, k.sheet));

    let held = |c: Rgba| {
        let l = lab(c).l;
        grey(if light {
            l.max(TEXT_DARKEST)
        } else {
            l.min(TEXT_LIGHTEST)
        })
    };
    let text = pick("text", held(grey_at(surface, k.text, !light)));
    let text_secondary = pick("text_secondary", grey_at(surface, k.text_secondary, !light));
    let text_muted = pick("text_muted", grey_at(surface, k.text_muted, !light));
    let text_strong = pick("text_strong", if light { BLACK } else { WHITE });

    let accent_hover = pick("accent_hover", step(accent, ACCENT_HOVER));
    let accent_pressed = pick("accent_pressed", step(accent, ACCENT_PRESSED));
    let accent_muted = pick("accent_muted", with_alpha(accent, 0x40));
    let accent_text = pick("accent_text", reach(lab(accent), away, surface, 4.5));
    let accent_dark = pick("accent_on_light", reach(lab(accent), 0.0, WHITE, 8.0));
    let accent_dark_muted = pick("accent_on_light_muted", with_alpha(accent_dark, 0x66));
    let fill = pick("slider_fill", accent);
    let selection_ring = pick("selection_ring", with_alpha(accent, 0x99));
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
    let on_accent = pick("text_on_accent", ink_on(accent));
    // White, as every built-in theme's, until it would be lost on the
    // fill. (White on the built-in blue is 2.4:1.)
    let knob = pick(
        "switch_knob",
        if contrast(WHITE, fill) >= 2.0 {
            WHITE
        } else {
            INK
        },
    );

    let word = |c: Rgba| reach(lab(c), away, surface, 4.5);
    let warn_red = pick("error_text", word(RED));
    let warn_yellow = pick("warning_text", word(YELLOW));
    let ok_green = pick("success_text", word(GREEN));
    let warn_fill = if light { warn_red } else { RED };
    let on_warn = ink_on(warn_fill);

    let scrollbar_thumb = pick("scrollbar_thumb", grey_at(surface, k.thumb, !light));
    let scrollbar_thumb_hover = pick(
        "scrollbar_thumb_hover",
        grey_at(surface, k.thumb_hover, !light),
    );
    let scrollbar_track = pick("scrollbar_track", step(surface, k.track));
    let scrollbar_track_rest = pick("scrollbar_track_rest", step(surface, k.track_rest));
    let hover_veil = pick(
        "thumbnail_hover",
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

/// The ratio a color holds against what it sits on, whatever the file
/// set: words and warnings 4.5:1, muted words and the scroll bar's
/// thumb 3:1. A color under its floor is moved in lightness until it
/// holds; each one moved is named, with what it was.
pub(crate) fn hold_floors(p: &mut Palette) -> Vec<String> {
    let (surface, accent) = (p.surface, p.accent);
    let away = if p.light { 0.0 } else { 1.0 };
    let mut moved = Vec::new();
    let mut hold = |name: &str, c: &mut Rgba, on: Rgba, floor: f64, to: f64| {
        let was = *c;
        let opaque = with_alpha(was, 255);
        if contrast(opaque, on) >= floor {
            *c = opaque;
            return;
        }
        *c = reach(lab(opaque), to, on, floor);
        moved.push(format!(
            "{name} {} is {:.1}:1, under {floor}:1; shown as {}",
            hex(was),
            contrast(opaque, on),
            hex(*c),
        ));
    };
    hold("text", &mut p.text, surface, 4.5, away);
    hold("text_secondary", &mut p.text_secondary, surface, 4.5, away);
    hold("accent_text", &mut p.accent_text, surface, 4.5, away);
    hold("error_text", &mut p.warn_red, surface, 4.5, away);
    hold("warning_text", &mut p.warn_yellow, surface, 4.5, away);
    hold("success_text", &mut p.ok_green, surface, 4.5, away);
    hold("text_muted", &mut p.text_muted, surface, 3.0, away);
    hold(
        "scrollbar_thumb",
        &mut p.scrollbar_thumb,
        surface,
        3.0,
        away,
    );
    // Ink on the accent goes whichever way has the room.
    let to = if lab(accent).l >= 0.5 { 0.0 } else { 1.0 };
    hold("text_on_accent", &mut p.on_accent, accent, 4.5, to);
    moved
}
