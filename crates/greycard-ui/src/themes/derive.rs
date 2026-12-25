//! A whole palette from two colors: the panel's surface and the
//! accent. Every other color is a step from one of the two, or a
//! lightness found for a contrast ratio, so a color the file sets
//! carries to the ones that step from it.

use std::collections::BTreeMap;

use super::Palette;
use super::color::{
    BLACK, INK, Rgba, WHITE, contrast, grey, grey_at, hex, ink_on, luminance, move_until, oklab,
    reach, step, with_alpha,
};

/// What a theme file gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seeds {
    pub(crate) background: Rgba,
    pub(crate) accent: Rgba,
    /// Whether the file calls the theme a light one. It is taken at
    /// its word wherever the background has room for words of either
    /// kind. See [`words_toward`].
    pub(crate) light: bool,
}

/// The surfaces' steps from the panel's, in lightness, and the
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

/// The mean of Charcoal's and Grey's, which are within 0.025 of each
/// other on every step.
const DARK: Ladder = Ladder {
    canvas: -0.066,
    base: -0.032,
    section_body: 0.021,
    raised: 0.036,
    hover: 0.070,
    pressed: 0.104,
    head: 0.059,
    head_hover: 0.093,
    head_control: 0.135,
    head_control_pressed: 0.172,
    section_divider: -0.060,
    border: 0.078,
    border_strong: 0.135,
    border_on_tint: 0.267,
    sheet: 0.021,
    track: 0.055,
    track_rest: 0.055,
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
    section_body: 0.029,
    raised: 0.050,
    hover: -0.043,
    pressed: -0.087,
    head: 0.085,
    head_hover: 0.117,
    head_control: 0.0,
    head_control_pressed: -0.050,
    section_divider: -0.116,
    border: -0.094,
    border_strong: -0.176,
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
const TEXT_DARKEST: f64 = 0.099;

/// The accent's hover and pressed, in lightness: the built-in blue's.
const ACCENT_HOVER: f64 = 0.065;
const ACCENT_PRESSED: f64 = -0.069;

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

/// `words`, moved in lightness toward `toward` until it holds `floor`
/// against each of `surfaces` from that side of it. A surface that
/// even the far end cannot hold `floor` against is passed over: no
/// color of words reads on it, and [`hold_floors`] moves the surface.
///
/// Words that hold the floor from the other side are moved too. Every
/// color of words is then on one side of the surfaces, so a surface
/// can be moved away from all of them at once.
fn readable_on(words: Rgba, surfaces: &[Rgba], floor: f64, toward: f64) -> Rgba {
    let end = if toward == 1.0 { WHITE } else { BLACK };
    let surfaces: Vec<Rgba> = surfaces
        .iter()
        .copied()
        .filter(|surface| contrast(end, *surface) >= floor)
        .collect();
    move_until(oklab(words), toward, |c| {
        surfaces.iter().all(|surface| {
            let past = if toward == 1.0 {
                luminance(c) > luminance(*surface)
            } else {
                luminance(c) < luminance(*surface)
            };
            past && contrast(c, *surface) >= floor
        })
    })
}

/// Whether the panel has room for a surface `by` from it in lightness:
/// the step stays in range, and words still read on what it gives.
fn room(panel: Rgba, by: f64, toward: f64) -> bool {
    let end = if toward == 1.0 { WHITE } else { BLACK };
    (0.0..=1.0).contains(&(oklab(panel).l + by)) && contrast(end, step(panel, by)) >= WORDS
}

/// `rest` a step of `by` on, for its color under the pointer or
/// pressed. `rest_by` is where the ladder puts `rest` from the panel.
/// A step that carries on away from the panel does so whichever side
/// of the panel `rest` is on, and one with no room in range goes the
/// other way.
fn state(rest: Rgba, panel: Rgba, rest_by: f64, by: f64) -> Rgba {
    let l = oklab(rest).l;
    let other_side = (l - oklab(panel).l) * rest_by < 0.0;
    let by = if by * rest_by > 0.0 && other_side {
        -by
    } else {
        by
    };
    let fits = |by: f64| (0.0..=1.0).contains(&(l + by));
    step(rest, if fits(by) || !fits(-by) { by } else { -by })
}

/// The palette of `seeds`, with the colors `set` names (by their
/// names in a theme file) taken as given and the ones that step from
/// them following.
pub(crate) fn derive(seeds: &Seeds, set: &BTreeMap<String, Rgba>) -> Palette {
    let pick = |name: &str, derived: Rgba| set.get(name).copied().unwrap_or(derived);
    let surface = with_alpha(seeds.background, 255);
    let accent = with_alpha(seeds.accent, 255);
    let toward = words_toward(seeds.light, surface);
    let lighter = toward == 1.0;
    // The theme is light where its words are dark, whatever the file
    // calls it: the steps, the map and the window's own widgets go by
    // what is drawn.
    let light = !lighter;
    let k = if light { &LIGHT } else { &DARK };
    // A section's header and body and a control step one way from the
    // panel. Where the header, the farthest, has no room that way,
    // the three go the other way together.
    let side = if room(surface, k.head, toward) || !room(surface, -k.head, toward) {
        1.0
    } else {
        -1.0
    };

    let canvas = pick("window_background", step(surface, k.canvas));
    let base = pick("surface_sunken", step(surface, k.base));
    // A control is told from the sunken surface it is chosen on, as
    // one of a row of choices is. Turned to the sunken side, it keeps
    // its distance by going past that surface.
    let raised_by = if side > 0.0 {
        k.raised
    } else {
        2.0 * k.base - k.raised
    };
    let raised = pick("control_background", step(surface, raised_by));
    let section_body = pick("section_background", step(surface, side * k.section_body));
    let head = pick("section_header", step(surface, side * k.head));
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

    // The main words stop short of pure white or black, where that
    // still reads.
    let softened = |c: Rgba, resting: &[Rgba]| {
        let l = oklab(c).l;
        let soft = grey(if lighter {
            l.min(TEXT_LIGHTEST)
        } else {
            l.max(TEXT_DARKEST)
        });
        if readable_on(soft, resting, WORDS, toward) == soft {
            soft
        } else {
            c
        }
    };
    // Words rest on the panel and on these three, which are lighter
    // than it on a dark theme: a ratio found against the panel alone
    // is lower on them.
    let resting = [surface, head, section_body, raised];
    let grey_words = |ratio: f64, floor: f64| {
        readable_on(grey_at(surface, ratio, lighter), &resting, floor, toward)
    };
    let text = pick("text", softened(grey_words(k.text, WORDS), &resting));
    let text_secondary = pick("text_secondary", grey_words(k.text_secondary, WORDS));
    let text_muted = pick("text_muted", grey_words(k.text_muted, SEEN));
    let text_strong = pick("text_active", if lighter { WHITE } else { BLACK });

    let accent_muted = with_alpha(accent, 0x40);
    let accent_text = pick("accent_text", readable_on(accent, &resting, WORDS, toward));
    let accent_dark = reach(oklab(accent), 0.0, WHITE, 8.0);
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

    let word = |c: Rgba| readable_on(c, &resting, WORDS, toward);
    let warn_red = pick("error_text", word(RED));
    let warn_yellow = pick("warning_text", word(YELLOW));
    let ok_green = pick("success_text", word(GREEN));
    let warn_fill = if light { warn_red } else { RED };
    let on_warn = ink_on(warn_fill);

    let scrollbar_thumb = pick("scrollbar_thumb", grey_at(surface, k.thumb, lighter));
    let scrollbar_track = pick("scrollbar_track", step(surface, k.track));
    let scrollbar_track_rest = step(surface, k.track_rest);
    let hover_veil = if light {
        [0, 0, 0, 0x10]
    } else {
        [255, 255, 255, 0x0d]
    };

    let mut palette = Palette {
        light,
        surface,
        accent,
        warn_fill,
        on_warn,
        canvas,
        base,
        raised,
        hover: raised,
        hover_veil,
        pressed: raised,
        head,
        head_hover: head,
        head_control: head,
        head_control_pressed: head,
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
        accent_hover: accent,
        accent_pressed: accent,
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
        scrollbar_thumb_hover: scrollbar_thumb,
        scrollbar_track,
        scrollbar_track_rest,
        on_accent,
        knob,
    };
    follow_at_rest(&mut palette);
    palette
}

/// Sets the colors of a thing under the pointer or pressed, each a
/// step from the color the thing has at rest. No file names them, so
/// they follow a color the file set and one [`hold_floors`] moved.
fn follow_at_rest(p: &mut Palette) {
    let k = if p.light { &LIGHT } else { &DARK };
    let panel = p.surface;
    p.hover = state(p.raised, panel, k.raised, k.hover - k.raised);
    p.pressed = state(p.raised, panel, k.raised, k.pressed - k.raised);
    p.head_hover = state(p.head, panel, k.head, k.head_hover - k.head);
    p.head_control = state(p.head, panel, k.head, k.head_control - k.head);
    p.head_control_pressed = state(
        p.head_control,
        panel,
        k.head_control,
        k.head_control_pressed - k.head_control,
    );
    // The accent is no step from the panel: only the range turns it.
    p.accent_hover = state(p.accent, panel, 0.0, ACCENT_HOVER);
    p.accent_pressed = state(p.accent, panel, 0.0, ACCENT_PRESSED);
    // As far past the thumb as it is where the thumb is not set.
    let lighter = words_toward(p.light, p.surface) == 1.0;
    let at = |ratio: f64| oklab(grey_at(p.surface, ratio, lighter)).l;
    p.scrollbar_thumb_hover = step(p.scrollbar_thumb, at(k.thumb_hover) - at(k.thumb));
}

/// Holds words to their least contrast, whatever the file set:
/// [`WORDS`] for words and warnings, [`SEEN`] for muted words and the
/// scroll bar's thumb. Returns one line for each color moved, with
/// what it was.
///
/// Words are held against every surface they rest on: the panel, a
/// section's header and body, and a control. The thumb is held
/// against the panel. Hover and pressed are not counted, since they
/// last a moment. They follow the color at rest to where it is moved.
///
/// Words move first. A header, a body or a control the words still do
/// not read on is one the file set on the words' side of the panel,
/// and it is moved away from them. Otherwise a file could hide a
/// section's words by giving its header their color.
///
/// The ink on the accent is not held: no file sets it, and it is
/// already the better of the two inks.
pub(crate) fn hold_floors(p: &mut Palette) -> Vec<String> {
    let panel = p.surface;
    let toward = words_toward(p.light, panel);
    let resting = [panel, p.head, p.section_body, p.raised];
    let lowest = |c: Rgba, surfaces: &[Rgba]| {
        surfaces
            .iter()
            .map(|surface| contrast(c, *surface))
            .fold(f64::INFINITY, f64::min)
    };
    let mut moved = Vec::new();
    let mut note = |name: &str, was: Rgba, ratio: f64, floor: f64, now: Rgba| {
        moved.push(format!(
            "{name} {} is {ratio:.1}:1, under {floor}:1; shown as {}",
            hex(was),
            hex(now),
        ));
    };

    let mut hold = |name: &str, c: &mut Rgba, surfaces: &[Rgba], floor: f64| {
        let was = *c;
        *c = readable_on(with_alpha(was, 255), surfaces, floor, toward);
        if with_alpha(was, 255) != *c {
            note(name, was, lowest(with_alpha(was, 255), surfaces), floor, *c);
        }
    };
    hold("text", &mut p.text, &resting, WORDS);
    hold("text_secondary", &mut p.text_secondary, &resting, WORDS);
    hold("text_active", &mut p.text_strong, &resting, WORDS);
    hold("text_muted", &mut p.text_muted, &resting, SEEN);
    hold("accent_text", &mut p.accent_text, &resting, WORDS);
    hold("error_text", &mut p.warn_red, &resting, WORDS);
    hold("warning_text", &mut p.warn_yellow, &resting, WORDS);
    hold("success_text", &mut p.ok_green, &resting, WORDS);
    hold("scrollbar_thumb", &mut p.scrollbar_thumb, &[panel], SEEN);

    let words = [
        (p.text, WORDS),
        (p.text_secondary, WORDS),
        (p.text_strong, WORDS),
        (p.text_muted, SEEN),
        (p.accent_text, WORDS),
        (p.warn_red, WORDS),
        (p.warn_yellow, WORDS),
        (p.ok_green, WORDS),
    ];
    let reads = |surface: Rgba| {
        words
            .iter()
            .all(|(c, floor)| contrast(*c, surface) >= *floor)
    };
    for (name, surface) in [
        ("section_header", &mut p.head),
        ("section_background", &mut p.section_body),
        ("control_background", &mut p.raised),
    ] {
        let was = with_alpha(*surface, 255);
        let unread = words
            .iter()
            .map(|(c, floor)| (contrast(*c, was), *floor))
            .find(|(ratio, floor)| ratio < floor);
        let Some((ratio, floor)) = unread else {
            continue;
        };
        *surface = move_until(oklab(was), 1.0 - toward, reads);
        note(name, was, ratio, floor, *surface);
    }
    follow_at_rest(p);
    moved
}
