use super::color::{BLACK, INK, WHITE, contrast, hex, parse_hex};
use super::*;

fn rgb(text: &str) -> Rgba {
    parse_hex(text).unwrap().0
}

/// Seeds with the appearance a person would give the background:
/// light where black words read better on it than white ones.
fn seeds(background: &str, accent: &str) -> Seeds {
    let background = rgb(background);
    Seeds {
        background,
        accent: rgb(accent),
        light: contrast(background, BLACK) > contrast(background, WHITE),
    }
}

/// A dark, a black, a grey, a light, a white and two strongly colored.
const PAIRS: [(&str, &str); 7] = [
    ("#1e1e1e", "#6ea8ff"),
    ("#000000", "#6ea8ff"),
    ("#3b3b3b", "#fb7e14"),
    ("#d4d4d4", "#6ea8ff"),
    ("#ffffff", "#174a96"),
    ("#1b2330", "#7ad6a0"),
    ("#2b1d2e", "#3a1a6a"),
];

/// Every derived palette holds the floors with nothing moved: words
/// and warnings 4.5:1 on the panel, muted words and the thumb 3:1,
/// ink 4.5:1 on the accent.
#[test]
fn a_derived_palette_holds_its_floors() {
    for (background, accent) in PAIRS {
        let mut p = derived(&seeds(background, accent));
        let was = p.clone();
        let moved = derive::hold_floors(&mut p);
        assert!(moved.is_empty(), "{background} {accent}: {moved:?}");
        assert_eq!(p, was);
        for (name, c, floor) in [
            ("text", p.text, 4.5),
            ("text_secondary", p.text_secondary, 4.5),
            ("accent_text", p.accent_text, 4.5),
            ("error_text", p.warn_red, 4.5),
            ("warning_text", p.warn_yellow, 4.5),
            ("success_text", p.ok_green, 4.5),
            ("text_muted", p.text_muted, 3.0),
            ("scrollbar_thumb", p.scrollbar_thumb, 3.0),
        ] {
            let ratio = contrast(c, p.surface);
            assert!(ratio >= floor, "{background}: {name} {ratio:.2}");
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5, "{background} ink");
        assert!(contrast(p.on_warn, p.warn_fill) >= 4.5, "{background} warn");
    }
}

/// Charcoal's two colors give a palette near Charcoal's own table:
/// each surface within two steps of a byte of it. The built-in tables
/// are where the numbers start from, not a result to match.
#[test]
fn charcoals_seeds_land_near_charcoal() {
    let p = derived(&seeds("#1e1e1e", "#6ea8ff"));
    assert!(!p.light);
    for (name, got, table) in [
        ("canvas", p.canvas, "#0f0f0f"),
        ("base", p.base, "#171717"),
        ("raised", p.raised, "#262626"),
        ("hover", p.hover, "#2e2e2e"),
        ("pressed", p.pressed, "#353535"),
        ("head", p.head, "#2b2b2b"),
        ("head_hover", p.head_hover, "#333333"),
        ("head_control", p.head_control, "#3d3d3d"),
        ("section_body", p.section_body, "#232323"),
        ("border", p.border, "#303030"),
        ("border_strong", p.border_strong, "#3d3d3d"),
        ("text_secondary", p.text_secondary, "#a9a9a9"),
        ("text_muted", p.text_muted, "#737373"),
        ("scrollbar_thumb", p.scrollbar_thumb, "#a0a0a0"),
    ] {
        let near = i32::from(got[0]).abs_diff(i32::from(rgb(table)[0])) <= 3;
        assert!(near, "{name}: {} for {table}", hex(got));
    }
    // The blue's hover and pressed, which Charcoal has as #8dbbff and
    // #5b95ec: within a step of a byte in every channel, the hue kept.
    for (name, got, table) in [
        ("accent_hover", p.accent_hover, "#8dbbff"),
        ("accent_pressed", p.accent_pressed, "#5b95ec"),
    ] {
        let near = (0..3).all(|i| got[i].abs_diff(rgb(table)[i]) <= 2);
        assert!(near, "{name}: {} for {table}", hex(got));
    }
    assert_eq!(hex(p.accent_text), "#6ea8ff");
    assert_eq!(hex(p.fill), "#6ea8ff");
    assert_eq!(p.on_accent, INK);
    assert_eq!(p.knob, WHITE);
    assert_eq!(hex(p.selection), "#6ea8ff26");
}

/// A black panel: nothing below it has room, so the canvas and the
/// chrome are black too. Hover, pressed and the borders still show,
/// at about half of Charcoal's distance from the panel. The smallest
/// steps (a control at rest, a section's body) all but meet it, which
/// a theme can set if it wants them seen. The line under a section,
/// with no room for a groove, is a line.
#[test]
fn a_black_background_keeps_its_steps_apart() {
    let p = derived(&seeds("#000000", "#6ea8ff"));
    assert_eq!((p.canvas, p.base), (BLACK, BLACK));
    assert!(contrast(p.raised, p.surface) > 1.02, "{}", hex(p.raised));
    assert!(contrast(p.hover, p.surface) > 1.08, "{}", hex(p.hover));
    assert!(contrast(p.border, p.surface) > 1.09, "{}", hex(p.border));
    assert!(contrast(p.pressed, p.surface) > 1.15, "{}", hex(p.pressed));
    assert!(contrast(p.border_strong, p.surface) > 1.25);
    assert!(contrast(p.section_divider, p.head) >= 1.06);
    // The header set black, as Zone 0 has it: its buttons step from
    // black and the divider turns to a line. Its hover is one of the
    // small steps, so a theme that wants it seen sets it.
    let zone = parse(
        "version = 1\nname = \"Zone 0\"\nappearance = \"dark\"\nbackground = \"#000000\"\naccent = \"#6ea8ff\"\n\
         [colors]\nsection_header = \"#000000\"\ntext = \"#e0e0e0\"\n",
    )
    .unwrap();
    let p = zone.palette.clone();
    assert!(zone.notes.is_empty(), "{:?}", zone.notes);
    assert_eq!(p.head, BLACK);
    assert_eq!(hex(p.text), "#e0e0e0");
    assert!(
        contrast(p.head_hover, p.head) > 1.02,
        "{}",
        hex(p.head_hover)
    );
    assert!(contrast(p.head_control, p.head) > 1.08);
    assert!(contrast(p.section_divider, p.head) > 1.2);
}

/// A light theme's words are dark. On a background both kinds of
/// words read on, a theme is light or dark as its file says. A file
/// that does not say, or says something else, is no theme.
#[test]
fn the_appearance_is_the_files_word() {
    let p = derived(&seeds("#d4d4d4", "#6ea8ff"));
    assert!(p.light);
    assert!(contrast(p.text, WHITE) > contrast(p.text, BLACK));
    // The blue itself is lost on a light panel: its words darken.
    assert_ne!(hex(p.accent_text), "#6ea8ff");
    let file = |appearance: &str| {
        parse(&format!(
            "version = 1\nname = \"Grey\"\n{appearance}background = \"#757575\"\naccent = \"#6ea8ff\"\n"
        ))
    };
    assert!(file("appearance = \"light\"\n").unwrap().palette.light);
    assert!(!file("appearance = \"dark\"\n").unwrap().palette.light);
    assert_eq!(file("").unwrap_err(), Refusal::Missing("appearance"));
    assert_eq!(
        file("appearance = \"auto\"\n").unwrap_err(),
        Refusal::Invalid("appearance")
    );
}

/// A dark accent takes white ink, and a pale one a dark knob.
#[test]
fn the_inks_follow_the_accent() {
    let p = derived(&seeds("#1e1e1e", "#3a1a6a"));
    assert_eq!(p.on_accent, WHITE);
    assert_eq!(p.knob, WHITE);
    let p = derived(&seeds("#1e1e1e", "#f4f1d0"));
    assert_eq!(p.on_accent, INK);
    assert_eq!(p.knob, INK);
}

/// Every name a file can use changes the palette, so none is listed
/// and then never read. Only a listed name can keep an opacity.
#[test]
fn every_color_name_is_read() {
    let seeds = seeds("#1e1e1e", "#6ea8ff");
    let plain = derived(&seeds);
    for name in COLORS {
        let set = BTreeMap::from([(name.to_string(), rgb("#ff00ff"))]);
        assert_ne!(derive::derive(&seeds, &set), plain, "{name}");
    }
    for name in WITH_OPACITY {
        assert!(COLORS.contains(&name), "{name}");
    }
}

/// A file can call a black background light, or a white one dark.
/// The words then go the way that has room, so the theme still reads.
/// The log says the appearance was not kept, and nothing of colors
/// the file did not set.
#[test]
fn a_mismatched_appearance_still_reads() {
    for (appearance, background) in [("light", "#000000"), ("dark", "#ffffff")] {
        let read = parse(&format!(
            "version = 1\nname = \"Odd\"\nappearance = \"{appearance}\"\nbackground = \"{background}\"\naccent = \"#6ea8ff\"\n"
        ))
        .unwrap();
        let p = read.palette;
        for (name, c, floor) in [
            ("text", p.text, 4.5),
            ("text_secondary", p.text_secondary, 4.5),
            ("text_active", p.text_strong, 4.5),
            ("accent_text", p.accent_text, 4.5),
            ("error_text", p.warn_red, 4.5),
            ("text_muted", p.text_muted, 3.0),
            ("scrollbar_thumb", p.scrollbar_thumb, 3.0),
        ] {
            assert!(contrast(c, p.surface) >= floor, "{appearance} {name}");
        }
        assert_eq!(read.notes.len(), 1, "{:?}", read.notes);
        assert!(read.notes[0].starts_with("appearance is"));
    }
}

/// Words are held on every surface they rest on, not the panel alone.
/// Muted words found for the panel are lighter where a header would
/// take them under their floor, with nothing logged, since the file
/// set neither. A header a file sets the color of its words is moved
/// away from them and named.
#[test]
fn words_read_on_every_surface_they_rest_on() {
    for background in ["#000000", "#1e1e1e", "#3b3b3b", "#d4d4d4", "#1a2230"] {
        let read = parse(&format!(
            "version = 1\nname = \"T\"\nappearance = \"{}\"\nbackground = \"{background}\"\naccent = \"#6ea8ff\"\n",
            if background == "#d4d4d4" { "light" } else { "dark" }
        ))
        .unwrap();
        let p = &read.palette;
        for surface in [p.surface, p.head, p.section_body, p.raised] {
            assert!(contrast(p.text, surface) >= 4.5, "{background}");
            assert!(contrast(p.text_secondary, surface) >= 4.5, "{background}");
            assert!(contrast(p.text_muted, surface) >= 3.0, "{background}");
            // The accent's words and the warnings rest on them too: a
            // chip, a banner, a warning in a section.
            for words in [p.accent_text, p.warn_red, p.warn_yellow, p.ok_green] {
                assert!(
                    contrast(words, surface) >= 4.5,
                    "{background} {}",
                    hex(words)
                );
            }
        }
        assert!(read.notes.is_empty(), "{background} {:?}", read.notes);
    }
    let head = "version = 1\nname = \"T\"\nappearance = \"dark\"\nbackground = \"#1e1e1e\"\naccent = \"#6ea8ff\"\n[colors]\n";
    // The header the color of the words, and a control lighter still.
    let hidden = parse(&format!(
        "{head}section_header = \"#ececec\"\ncontrol_background = \"#ffffff\"\n"
    ))
    .unwrap();
    let p = &hidden.palette;
    for surface in [p.head, p.raised] {
        assert!(contrast(p.text, surface) >= 4.5, "{}", hex(surface));
        assert!(contrast(p.text_muted, surface) >= 3.0, "{}", hex(surface));
    }
    // The words stay where they read on the panel.
    assert!(contrast(p.text, p.surface) >= 12.0, "{}", hex(p.text));
    assert_eq!(hidden.notes.len(), 2, "{:?}", hidden.notes);
    assert!(hidden.notes[0].starts_with("section_header #ececec"));
    // A control the color of the accent's words: the grey words read
    // on it, so only the accent's are at stake, and it is moved.
    let chip = parse(&format!(
        "{head}accent_text = \"#6ea8ff\"\ncontrol_background = \"#5a8fe0\"\n"
    ))
    .unwrap();
    let p = &chip.palette;
    assert!(
        contrast(p.accent_text, p.raised) >= 4.5,
        "{}",
        hex(p.raised)
    );
    assert!(contrast(p.text, p.raised) >= 4.5);
    // A header lighter than the panel but short of the words: the
    // words the file did not set follow it, and nothing is moved.
    let lifted = parse(&format!("{head}section_header = \"#404040\"\n")).unwrap();
    let p = &lifted.palette;
    assert_eq!(hex(p.head), "#404040");
    assert!(contrast(p.text_muted, p.head) >= 3.0);
    assert!(lifted.notes.is_empty(), "{:?}", lifted.notes);
    // Muted words set where they read on the panel and not on the
    // header: the words move, as the file set them and not the header.
    let dim = parse(&format!("{head}text_muted = \"#707070\"\n")).unwrap();
    assert!(contrast(dim.palette.text_muted, dim.palette.head) >= 3.0);
    assert_eq!(dim.notes.len(), 1, "{:?}", dim.notes);
    assert!(dim.notes[0].starts_with("text_muted #707070"));
}

/// A color set under its floor is moved until it holds, and named.
#[test]
fn a_color_under_its_floor_is_moved_and_named() {
    let read = parse(
        "version = 1\nname = \"Dim\"\nappearance = \"dark\"\nbackground = \"#1e1e1e\"\naccent = \"#6ea8ff\"\n\
         [colors]\ntext = \"#333333\"\nerror_text = \"#1e1e1e\"\n",
    )
    .unwrap();
    let p = read.palette;
    assert!(contrast(p.text, p.surface) >= 4.5);
    assert!(contrast(p.warn_red, p.surface) >= 4.5);
    assert_eq!(read.notes.len(), 2, "{:?}", read.notes);
    assert!(
        read.notes[0].starts_with("text #333333"),
        "{:?}",
        read.notes
    );
}

/// A file that cannot be a theme says why. What it asks for and this
/// build does not know costs the rest nothing.
#[test]
fn a_file_is_read_leniently_past_its_required_keys() {
    let head =
        "name = \"T\"\nappearance = \"dark\"\nbackground = \"#101010\"\naccent = \"#6ea8ff\"\n";
    assert_eq!(parse(head).unwrap_err(), Refusal::Version(None));
    let newer = parse(&format!("version = 2\n{head}")).unwrap_err();
    assert_eq!(newer, Refusal::Version(Some(2)));
    assert!(newer.to_string().contains("newer"));
    assert_eq!(
        parse(&format!("version = \"1\"\n{head}")).unwrap_err(),
        Refusal::Invalid("version")
    );
    assert_eq!(
        parse("version = 1\nname = \"T\"\nappearance = \"dark\"\naccent = \"#6ea8ff\"\n"),
        Err(Refusal::Missing("background"))
    );
    for no_color in ["black", "#+f+f+f", "#12345", "#1234567"] {
        assert_eq!(
            parse(&format!(
                "version = 1\nname = \"T\"\nappearance = \"dark\"\nbackground = \"{no_color}\"\naccent = \"#6ea8ff\"\n"
            )),
            Err(Refusal::Invalid("background")),
            "{no_color}"
        );
    }
    // The parser's reason, on one line and without the file's own text.
    let Err(Refusal::Syntax(why)) = parse("version = [\nname = \"\u{202e}secret\"") else {
        panic!("not TOML");
    };
    assert!(!why.contains('\n') && !why.contains("secret"), "{why}");
    let read = parse(&format!(
        "version = 1\n{head}glow = true\n[colors]\nsidebar = \"#ff0000\"\n\
         border = \"#40404080\"\nselection_border = \"#ff000080\"\ncontrol_background = 3\n"
    ))
    .unwrap();
    assert_eq!(read.notes.len(), 4, "{:?}", read.notes);
    assert_eq!(hex(read.palette.border), "#404040");
    assert_eq!(hex(read.palette.selection_ring), "#ff000080");
    // A name is shown and logged: no control or direction characters.
    let read = parse(
        "version = 1\nname = \"A\\u202eB\\nC\"\nappearance = \"dark\"\nbackground = \"#101010\"\naccent = \"#6ea8ff\"\n",
    )
    .unwrap();
    assert_eq!(read.theme.name, "ABC");
}

/// An id is a file's name: a few ASCII characters, no built-in
/// theme's name in any case, and no name Windows keeps for a device.
#[test]
fn an_id_is_a_safe_file_name() {
    for id in ["zone-0", "Zone_0", "a", "console", "light-2"] {
        assert!(is_id(id), "{id}");
    }
    for id in [
        "", "charcoal", "LIGHT", "Lambda", "../x", "a b", "a.toml", "é", "con", "NUL", "Com1",
    ] {
        assert!(!is_id(id), "{id}");
    }
    assert!(!is_id(&"a".repeat(65)));
}

/// A slug is what of a name an id can hold, and is an id or empty.
#[test]
fn a_slug_is_an_id_or_nothing() {
    for (text, slug_of) in [
        ("Zone 0", "zone-0"),
        ("  Ember (1).final ", "ember-1-final"),
        ("snake_case", "snake_case"),
        ("../../etc/passwd", "etc-passwd"),
        ("主题", ""),
        ("---", ""),
        ("Light", "light"),
    ] {
        assert_eq!(slug(text), slug_of, "{text}");
    }
    let long = slug(&"ab ".repeat(40));
    assert!(long.len() <= 48 && !long.ends_with('-'), "{long}");
    assert!(is_id(&format!("{long}-257")));
}

/// A theme written as a file reads back as the same theme: its name
/// with quotes and a backslash in it, its author, and its colors,
/// with an opacity only where one is kept.
#[test]
fn a_theme_written_reads_back_the_same() {
    let theme = Theme {
        name: "Zone \"0\" \\ é".into(),
        author: Some("A. Person".into()),
        seeds: seeds("#000000", "#6ea8ff"),
        colors: BTreeMap::from([
            ("text".into(), rgb("#e0e0e0")),
            ("section_header".into(), rgb("#000000")),
            ("focus_ring".into(), [0xff, 0x00, 0x00, 0x80]),
        ]),
    };
    let text = theme.to_toml();
    let read = parse(&text).unwrap();
    assert_eq!(read.theme, theme);
    assert!(read.notes.is_empty(), "{:?}", read.notes);
    assert!(text.contains("focus_ring = \"#ff000080\""), "{text}");
    // Section header before text, as the names are listed.
    assert!(text.find("section_header").unwrap() < text.find("text =").unwrap());
    // Nothing set: no `[colors]` at all, and no author.
    let plain = Theme {
        author: None,
        colors: BTreeMap::new(),
        ..theme
    };
    let text = plain.to_toml();
    assert!(
        !text.contains("[colors]") && !text.contains("author"),
        "{text}"
    );
    assert_eq!(parse(&text).unwrap().theme, plain);
}

/// The editor's groups are the colors a file can set, each once and
/// in the file's order, and the palette has a color for each.
#[test]
fn the_groups_are_the_colors() {
    let grouped: Vec<&str> = GROUPS
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    assert_eq!(grouped, COLORS);
    let p = derived(&seeds("#202020", "#6ea8ff"));
    assert!(COLORS.iter().all(|name| p.color(name).is_some()));
    assert_eq!(p.color("background"), None);
}

/// A theme made to match a palette has that palette's colors, and
/// reads back from its file as itself. A color set is the palette's,
/// one put back follows the two colors again, and what is no color
/// or has an opacity it cannot keep is not set.
#[test]
fn a_theme_matches_a_palette_and_takes_a_color_at_a_time() {
    let dusk = seeds("#1a2230", "#e8a15c");
    let mut odd = BTreeMap::new();
    odd.insert("section_header".to_string(), [0, 0, 0, 255]);
    odd.insert("selection_background".to_string(), [1, 2, 3, 0x40]);
    let source = Theme {
        name: "Dusk".into(),
        author: None,
        seeds: dusk.clone(),
        colors: odd,
    };
    let (palette, _) = source.palette();
    let copy = Theme::matching("Dusk copy", &palette);
    assert_eq!(copy.colors.len(), COLORS.len());
    // An opacity only where a file can keep one.
    let sheer = Palette {
        border: [9, 9, 9, 0x80],
        ..palette.clone()
    };
    assert_eq!(
        Theme::matching("x", &sheer).colors["border"],
        [9, 9, 9, 255]
    );
    let (copied, moved) = copy.palette();
    assert!(moved.is_empty(), "{moved:?}");
    for name in COLORS {
        assert_eq!(copied.color(name), palette.color(name), "{name}");
    }
    assert_eq!(parse(&copy.to_toml()).unwrap().theme, copy);

    let mut theme = Theme {
        name: "Dusk".into(),
        author: None,
        seeds: dusk.clone(),
        colors: BTreeMap::new(),
    };
    assert!(theme.set_color("border", "#ff0000"));
    assert!(theme.set_color("focus_ring", "#ff000080"));
    assert_eq!(theme.palette().0.border, [255, 0, 0, 255]);
    assert_eq!(theme.palette().0.focus_ring, [255, 0, 0, 0x80]);
    assert!(!theme.set_color("border", "#ff000080"));
    assert!(!theme.set_color("border", "red"));
    assert!(!theme.set_color("background", "#ff0000"));
    assert_eq!(theme.colors.len(), 2);
    theme.follow(&["border", "focus_ring", "text"]);
    assert_eq!(theme.palette().0, derived(&dusk));
    assert_eq!(seed_color("#102030"), Some([0x10, 0x20, 0x30, 255]));
    assert_eq!(seed_color("#10203040"), None);
}

/// A color under the pointer or a press has no name in a file, and
/// steps from the color at rest: a control, a header, the accent and
/// the scroll bar's thumb each carry to theirs.
#[test]
fn a_color_at_rest_carries_to_its_hover_and_pressed() {
    let dusk = seeds("#1a2230", "#e8a15c");
    let plain = derived(&dusk);
    let mut theme = Theme {
        name: "Dusk".into(),
        author: None,
        seeds: dusk,
        colors: BTreeMap::new(),
    };
    assert!(!theme.set_color("control_hover", "#ff0000"));
    assert!(!theme.set_color("grid_hover", "#ff000080"));
    assert!(theme.set_color("control_background", "#204020"));
    assert!(theme.set_color("section_header", "#402020"));
    assert!(theme.set_color("scrollbar_thumb", "#8080c0"));
    let p = theme.palette().0;
    let lightness = |c: Rgba| color::oklab(c).l;
    for (name, rest, states, plain_states) in [
        (
            "control",
            p.raised,
            [p.hover, p.pressed],
            [plain.hover, plain.pressed],
        ),
        (
            "header",
            p.head,
            [p.head_hover, p.head_control],
            [plain.head_hover, plain.head_control],
        ),
        (
            "thumb",
            p.scrollbar_thumb,
            [p.scrollbar_thumb_hover; 2],
            [plain.scrollbar_thumb_hover; 2],
        ),
    ] {
        for (state, plain_state) in states.into_iter().zip(plain_states) {
            assert_ne!(state, plain_state, "{name}");
            assert!(lightness(state) > lightness(rest), "{name}");
            // The color at rest's own tint, not a grey.
            assert!(state[0] != state[1] || state[1] != state[2], "{name}");
        }
    }
    assert_ne!(p.accent_hover, p.accent);
    assert_ne!(p.accent_pressed, p.accent);

    // A color moved to hold its floor takes its hover and pressed
    // with it: a white control on a dark theme is moved under the
    // words, and is not white under the pointer.
    assert!(theme.set_color("control_background", "#ffffff"));
    assert!(theme.set_color("scrollbar_thumb", "#1a2230"));
    let (p, moved) = theme.palette();
    assert!(moved.iter().any(|m| m.starts_with("control_background")));
    assert!(moved.iter().any(|m| m.starts_with("scrollbar_thumb")));
    for state in [p.hover, p.pressed] {
        assert!(contrast(p.text, state) >= 4.5, "{}", hex(state));
    }
    assert!(contrast(p.scrollbar_thumb_hover, p.surface) >= 3.0);
}

/// A name is what is shown of it: marks that turn or break the text
/// are dropped, and one of nothing that is seen is no name.
#[test]
fn a_name_of_nothing_seen_is_no_name() {
    assert_eq!(sanitized(" Du\u{200b}sk\u{2028}\u{200f} "), "Dusk");
    assert_eq!(sanitized("\u{200b}\u{feff} \u{200d}"), "");
    // A joiner inside a name is kept.
    assert_eq!(sanitized("a\u{200d}b"), "a\u{200d}b");
    let blank = "version = 1\nname = \"\u{200b}\u{200b}\"\nappearance = \"dark\"\nbackground = \"#000000\"\naccent = \"#6ea8ff\"\n";
    assert_eq!(parse(blank), Err(Refusal::Invalid("name")));
}

/// What a file asks for and does not get is said in few lines, each
/// short and of one line whatever the file's keys are.
#[test]
fn a_files_notes_are_short_and_few() {
    let head = "version = 1\nname = \"T\"\nappearance = \"dark\"\nbackground = \"#10101080\"\naccent = \"#6ea8ff\"\nauthor = 3\n";
    let read = parse(head).unwrap();
    assert_eq!(read.palette.surface, [0x10, 0x10, 0x10, 255]);
    assert_eq!(read.notes.len(), 2, "{:?}", read.notes);

    let mut text = format!("{head}\"a\\nb\\u202e{}\" = 1\n[colors]\n", "x".repeat(500));
    for n in 0..100 {
        text += &format!("odd_{n} = \"#000000\"\n");
    }
    let read = parse(&text).unwrap();
    assert_eq!(read.notes.len(), MAX_NOTES + 1);
    assert!(read.notes.iter().all(|note| {
        note.chars().count() < 100 && !note.contains('\n') && !note.contains('\u{202e}')
    }));
}

/// The least contrast each color of words has to hold, by its field.
fn words_of(p: &Palette) -> [(&'static str, Rgba, f64); 8] {
    [
        ("text", p.text, 4.5),
        ("text_secondary", p.text_secondary, 4.5),
        ("text_active", p.text_strong, 4.5),
        ("text_muted", p.text_muted, 3.0),
        ("accent_text", p.accent_text, 4.5),
        ("error_text", p.warn_red, 4.5),
        ("warning_text", p.warn_yellow, 4.5),
        ("success_text", p.ok_green, 4.5),
    ]
}

fn assert_words_read(p: &Palette, what: &str) {
    for surface in [p.surface, p.head, p.section_body, p.raised] {
        for (name, words, floor) in words_of(p) {
            let ratio = contrast(words, surface);
            assert!(
                ratio >= floor,
                "{what}: {name} {} on {} is {ratio:.2}",
                hex(words),
                hex(surface)
            );
        }
    }
}

/// Every grey background, called dark and called light, gives a
/// palette with nothing moved: the words read on each surface they
/// rest on, a section's header and a control are told from the panel,
/// and a control under the pointer is told from the control.
#[test]
fn every_grey_background_reads_and_keeps_its_surfaces_apart() {
    for v in 0..=255u8 {
        for light in [false, true] {
            let seeds = Seeds {
                background: [v, v, v, 255],
                accent: rgb("#6ea8ff"),
                light,
            };
            let what = format!("#{v:02x}{v:02x}{v:02x} light={light}");
            let mut p = derived(&seeds);
            let was = p.clone();
            let moved = derive::hold_floors(&mut p);
            assert!(moved.is_empty(), "{what}: {moved:?}");
            assert_eq!(p, was, "{what}");
            assert_words_read(&p, &what);
            assert_ne!(p.head, p.surface, "{what}: header");
            assert_ne!(p.raised, p.surface, "{what}: control");
            assert_ne!(p.head, p.raised, "{what}: header and control");
            assert_ne!(p.hover, p.raised, "{what}: hover");
            // The chosen one of a row of choices is a control on the
            // sunken surface.
            let chosen = (color::oklab(p.raised).l - color::oklab(p.base).l).abs();
            assert!(chosen >= 0.03, "{what}: control on sunken {chosen:.3}");
            assert_ne!(p.border, p.surface, "{what}: border");
            // The theme is light where its words are the dark ones.
            assert_eq!(
                p.light,
                contrast(p.text, WHITE) > contrast(p.text, BLACK),
                "{what}"
            );
        }
    }
}

/// A theme called dark on white is shown as a light one, and its
/// palette says so for the map and the window's own widgets.
#[test]
fn an_appearance_with_no_room_is_shown_as_the_other() {
    for (background, light) in [("#ffffff", false), ("#000000", true)] {
        let theme = Theme {
            name: "T".into(),
            author: None,
            seeds: Seeds {
                background: rgb(background),
                accent: rgb("#6ea8ff"),
                light,
            },
            colors: BTreeMap::new(),
        };
        let (p, notes) = theme.palette();
        assert_eq!(p.light, !light, "{background}");
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("appearance is"), "{notes:?}");
        assert_ne!(p.head, p.surface);
        assert_ne!(p.border, p.surface);
        assert_ne!(p.border_strong, p.border);
    }
    // Where both kinds of words read, the file's word stands.
    for light in [false, true] {
        let seeds = Seeds {
            background: rgb("#757575"),
            accent: rgb("#6ea8ff"),
            light,
        };
        assert_eq!(derived(&seeds).light, light);
    }
}

/// Whatever a file sets, the words read on every surface they rest
/// on. A header as light as the words on a grey panel with black
/// muted words once ended black under them.
#[test]
fn no_file_can_set_words_that_do_not_read() {
    let mut theme = Theme {
        name: "T".into(),
        author: None,
        seeds: Seeds {
            background: rgb("#606060"),
            accent: rgb("#6ea8ff"),
            light: false,
        },
        colors: BTreeMap::new(),
    };
    theme.set_color("text_muted", "#000000");
    theme.set_color("section_header", "#ffffff");
    assert_words_read(&theme.palette().0, "black muted words");

    // A fixed run of files, each with some of the colors set at
    // random.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let greys = [
        0u8, 0x10, 0x5a, 0x60, 0x70, 0x75, 0x76, 0x77, 0x94, 0xd4, 0xff,
    ];
    for round in 0..4000 {
        let mut any = |sometimes_grey: bool| -> Rgba {
            let n = next();
            if sometimes_grey && n & 1 == 0 {
                let v = greys[(n >> 8) as usize % greys.len()];
                [v, v, v, 255]
            } else {
                [(n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8, 255]
            }
        };
        let seeds = Seeds {
            background: any(true),
            accent: any(false),
            light: round % 2 == 0,
        };
        let mut colors = BTreeMap::new();
        for name in COLORS {
            let c = any(true);
            if c[0] % 3 == 0 {
                colors.insert(name.to_string(), c);
            }
        }
        let theme = Theme {
            name: "T".into(),
            author: None,
            seeds,
            colors,
        };
        let (p, _) = theme.palette();
        assert_words_read(&p, &format!("round {round}: {}", theme.to_toml()));
        // Held once is held: a second pass moves nothing.
        let mut again = p.clone();
        assert!(derive::hold_floors(&mut again).is_empty(), "round {round}");
    }
}
