//! The registry of modules and tools the window's two strips draw from
//! (§769): the modules down the left edge, each module's tools down the
//! right. An entry is an id, the words of its name, its key and its
//! icon's SVG; the window lights one by its id and hands a click back
//! by it. A later module or tool is an entry here, not a tab written
//! into the window.

use slint::{ModelRc, VecModel};

use crate::{App, SidebarEntry, tr};

/// One module or tool: the id the window knows it by, its name's
/// words, its action's default key (as the keys table spells it, ""
/// for none; the tip says the key it is bound to now) and its icon.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) id: &'static str,
    pub(crate) name: fn() -> String,
    pub(crate) key: &'static str,
    pub(crate) icon: &'static [u8],
}

macro_rules! icon {
    ($file:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../greycard-slint/ui/icons/",
            $file
        ))
    };
}

/// The modules, top first.
pub(crate) const MODULES: &[Entry] = &[
    Entry {
        id: "library",
        // The module strip: the grid and the loupe
        name: || tr!("Library"),
        key: "G",
        icon: icon!("grid-2x2.svg"),
    },
    Entry {
        id: "develop",
        // The module strip: the edit
        name: || tr!("Develop"),
        key: "D",
        icon: icon!("color-rings.svg"),
    },
    Entry {
        id: "map",
        // The module strip: the photos' places on a map
        name: || tr!("Map"),
        key: "Ctrl+3",
        icon: icon!("map.svg"),
    },
];

/// The module strip's foot.
pub(crate) const MODULE_FOOT: &[Entry] = &[Entry {
    id: "settings",
    // The module strip: the Settings sheet
    name: || tr!("Settings"),
    key: "Ctrl+,",
    icon: icon!("settings.svg"),
}];

/// Develop's tools: the right sidebar's panels, Develop's tabs as they
/// were.
pub(crate) const DEVELOP_TOOLS: &[Entry] = &[
    Entry {
        id: "edit",
        // The tool strip: the Develop panel's sections
        name: || tr!("Edit"),
        key: "E",
        icon: icon!("sliders-horizontal.svg"),
    },
    Entry {
        id: "crop",
        // The tool strip: crop, straighten, rotate and perspective
        name: || tr!("Crop and Transform"),
        key: "C",
        icon: icon!("crop.svg"),
    },
    Entry {
        id: "masks",
        // The tool strip
        name: || tr!("Masks"),
        key: "M",
        icon: icon!("circle-dashed.svg"),
    },
    Entry {
        id: "remove",
        // The tool strip: the healing, clone and fill tools
        name: || tr!("Retouch"),
        key: "H",
        icon: icon!("eraser.svg"),
    },
    Entry {
        id: "effects",
        // The tool strip: vignette, grain, bloom, halation, diffusion and lens blur
        name: || tr!("Effects"),
        key: "Shift+E",
        icon: icon!("sparkles.svg"),
    },
    // Drawn on every frame: the tab's Negative section needs neither a
    // raw nor the film's data (`film-shown` gates the FILM section).
    Entry {
        id: "film",
        // Tool strip: the film simulation, a negative printed on a paper
        name: || tr!("Film"),
        key: "Shift+F",
        icon: icon!("film.svg"),
    },
];

/// Library's tools: the right sidebar of INFO and METADATA.
pub(crate) const LIBRARY_TOOLS: &[Entry] = &[Entry {
    id: "info",
    // The tool strip: Library's INFO and METADATA
    name: || tr!("Info"),
    key: "I",
    icon: icon!("info.svg"),
}];

/// The Export queue module's tool (§1111): its right panel, PHOTO and
/// SET. A panel's icon, not Info's, so it is not taken for Library's
/// metadata.
pub(crate) const EXPORT_TOOLS: &[Entry] = &[Entry {
    id: "set",
    // The tool strip: the Export queue module's right panel
    name: || tr!("Set details"),
    key: "",
    icon: icon!("panel-right.svg"),
}];

/// Map's tools (§1112): Location, the photo's card over LOCATION, and
/// Info, Library's sidebar.
pub(crate) const MAP_TOOLS: &[Entry] = &[
    Entry {
        id: "location",
        // The tool strip: Map's position and place of the chosen photos
        name: || tr!("Location"),
        key: "Ctrl+L",
        icon: icon!("map-pin.svg"),
    },
    LIBRARY_TOOLS[0],
];

/// Develop's tool strip foot: INFO and METADATA at the bottom of the
/// right toolbar, mirroring Settings at the bottom of the left.
pub(crate) const DEVELOP_TOOL_FOOT: &[Entry] = LIBRARY_TOOLS;

fn model(entries: &[Entry]) -> ModelRc<SidebarEntry> {
    let mac = cfg!(target_os = "macos");
    let rows: Vec<SidebarEntry> = entries
        .iter()
        .map(|e| SidebarEntry {
            id: e.id.into(),
            name: (e.name)().into(),
            // As bound now: a key moved in Settings is the tip's.
            key: match crate::keys::bound_now(e.key) {
                k if e.key.is_empty() || k.is_empty() => Default::default(),
                k => crate::keys::platform(&k, mac).into(),
            },
            icon: slint::Image::load_from_svg_data(e.icon).unwrap_or_default(),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// Return which Develop tools have non-default edits, in [`DEVELOP_TOOLS`] order:
/// Crop checks geometry, Masks checks adjustments, Retouch checks patches,
/// Effects checks its sections' fields (every raw and picture default has
/// them at theirs), Film whether the film is on or the Negative section
/// moved from its default, and Edit checks the remaining fields via
/// [`greycard_library::is_untouched`]. All against `start`, the one the
/// frame's line noted (a default preset's, `Sidecar::noted_start`), so a
/// frame nobody edited has no dot; with none, the defaults.
pub(crate) fn tool_dots(
    edit: &greycard_edit::Edit,
    start: Option<&greycard_edit::Edit>,
    path: &std::path::Path,
    iso: Option<Option<u32>>,
) -> Vec<bool> {
    let plain = start.cloned().unwrap_or_default();
    let effects = edit.vignette != plain.vignette
        || edit.grain != plain.grain
        || edit.effects != plain.effects
        || edit.lens_blur != plain.lens_blur;
    let film = edit.film.enabled != plain.film.enabled
        || (edit.film.enabled && edit.film != plain.film)
        || edit.negative != plain.negative;
    let rest = || {
        let mut rest = edit.clone();
        rest.geometry = Default::default();
        rest.adjustments.clear();
        rest.retouch.patches.clear();
        rest.vignette = plain.vignette;
        rest.grain = plain.grain;
        rest.effects = plain.effects;
        rest.lens_blur = plain.lens_blur;
        rest.film = plain.film.clone();
        rest.negative = plain.negative.clone();
        !greycard_library::is_untouched(&rest, start, path, iso)
    };
    DEVELOP_TOOLS
        .iter()
        .map(|t| match t.id {
            "crop" => edit.geometry != Default::default(),
            "masks" => !edit.adjustments.is_empty(),
            "remove" => !edit.retouch.patches.is_empty(),
            "effects" => effects,
            "film" => film,
            _ => rest(),
        })
        .collect()
}

/// [`tool_dots`] on the tool strip, for the frame on screen's `edit`.
pub(crate) fn show_tool_dots(st: &crate::State, app: &App, edit: &greycard_edit::Edit) {
    let dots = match st.current.and_then(|c| Some((c, st.path_at(c)?))) {
        Some((c, path)) => {
            let iso = st
                .file_at(c)
                .and_then(|f| st.from_row.get(f))
                .and_then(|r| r.iso);
            let start = st
                .sidecar_at(c)
                .and_then(|s| s.noted_start(st.version_of(c)));
            tool_dots(edit, start, path, iso)
        }
        None => Vec::new(),
    };
    use slint::Model;
    if app.get_develop_tool_dots().iter().ne(dots.iter().copied()) {
        app.set_develop_tool_dots(ModelRc::new(VecModel::from(dots)));
    }
}

/// The strips' entries on the window, in the window's language.
pub(crate) fn show(app: &App) {
    app.set_module_entries(model(MODULES));
    app.set_module_foot(model(MODULE_FOOT));
    app.set_develop_tools(model(DEVELOP_TOOLS));
    app.set_develop_tool_foot(model(DEVELOP_TOOL_FOOT));
    app.set_library_tools(model(LIBRARY_TOOLS));
    app.set_map_tools(model(MAP_TOOLS));
    app.set_export_tools(model(EXPORT_TOOLS));
    app.set_view_keys(view_keys());
}

/// The keys of Library's view switch as bound now, in its order: the
/// grid, the Loupe, Compare (crop's key, which is Compare's in
/// Library), and the lightbox.
fn view_keys() -> ModelRc<slint::SharedString> {
    let mac = cfg!(target_os = "macos");
    // Each by its action's default chord, which `bound_now` names it by.
    let keys: Vec<slint::SharedString> = ["G", "E", "C", "L"]
        .iter()
        .map(|default| match crate::keys::bound_now(default) {
            k if k.is_empty() => Default::default(),
            k => crate::keys::platform(&k, mac).into(),
        })
        .collect();
    ModelRc::new(VecModel::from(keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool's tip says its key as bound now: Crop moved to K says K,
    /// and back on its default says C again.
    #[test]
    fn a_tools_tip_follows_its_key() {
        use slint::Model;
        let app = crate::testing::window(1);
        let crop = |app: &App| {
            app.get_develop_tools()
                .iter()
                .find(|e| e.id == "crop")
                .map(|e| e.key.to_string())
                .unwrap_or_default()
        };
        assert_eq!(crop(&app), "C");
        let masks = app
            .get_develop_tools()
            .iter()
            .find(|e| e.id == "masks")
            .map(|e| e.key.to_string());
        assert_eq!(masks.as_deref(), Some("M"), "M opens the Masks panel");
        let moved = std::collections::BTreeMap::from([("crop".to_string(), "K".to_string())]);
        crate::keys::load(&app, &moved);
        assert_eq!(crop(&app), "K");
        crate::keys::load(&app, &Default::default());
        assert_eq!(crop(&app), "C");
    }

    /// The view switch's tips name the keys as bound now: C for
    /// Compare, and the key it is moved to.
    #[test]
    fn the_view_switchs_tips_follow_their_keys() {
        use slint::Model;
        let app = crate::testing::window(1);
        let keys = |app: &App| -> Vec<String> {
            app.get_view_keys().iter().map(|k| k.to_string()).collect()
        };
        assert_eq!(keys(&app), ["G", "E", "C", "L"]);
        let moved = std::collections::BTreeMap::from([("crop".to_string(), "K".to_string())]);
        crate::keys::load(&app, &moved);
        assert_eq!(keys(&app), ["G", "E", "K", "L"]);
        crate::keys::load(&app, &Default::default());
        assert_eq!(keys(&app)[2], "C");
    }

    /// The strips on (§769): a tool's icon opens its panel, the lit
    /// one's shuts the right sidebar and another opens it again; Q is
    /// Remove's; a module's icon switches the workspace.
    #[test]
    fn the_strips_open_their_panels_and_the_lit_one_shuts() {
        let app = crate::testing::window(3);
        let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        crate::testing::settle(&app);
        let icon = |id: &str| {
            crate::testing::keyed(&app, "StripIcon::root", id)
                .unwrap_or_else(|| panic!("the {id} icon"))
        };
        assert_eq!(app.get_tool_lit(), "edit");
        icon("crop").invoke_accessible_default_action();
        assert_eq!(app.get_panel_tab(), "Crop");
        assert_eq!(app.get_tool_lit(), "crop");
        icon("crop").invoke_accessible_default_action();
        assert!(app.get_right_hidden(), "the lit one shuts it");
        assert_eq!(app.get_tool_lit(), "");
        icon("masks").invoke_accessible_default_action();
        assert!(!app.get_right_hidden());
        assert_eq!(app.get_panel_tab(), "Masks");
        crate::testing::press(&app, "q");
        assert_eq!(app.get_panel_tab(), "Retouch");
        crate::testing::press(&app, "q");
        assert!(app.get_right_hidden(), "Q again shuts it");
        // Tool hotkeys (R, M, W) expand a collapsed right sidebar.
        crate::testing::press(&app, "r");
        assert!(!app.get_right_hidden(), "R expands the right sidebar");
        assert_eq!(app.get_panel_tab(), "Crop");
        // M opens the Masks panel and makes no mask, and M again shuts
        // the sidebar, as the strip's Masks button does.
        crate::testing::press(&app, "m");
        assert!(!app.get_right_hidden());
        assert_eq!(app.get_panel_tab(), "Masks");
        assert_eq!(app.get_tool_lit(), "masks");
        assert!(state.borrow().develop.edit.adjustments.is_empty());
        assert_eq!(app.get_placing(), "");
        crate::testing::press(&app, "m");
        assert!(app.get_right_hidden(), "M again hides the panel");
        crate::testing::press(&app, "m");
        assert!(!app.get_right_hidden(), "M expands the right sidebar");
        assert_eq!(app.get_panel_tab(), "Masks");
        // Info sits at the foot of Develop's right strip: the frame's
        // card in the panel head's place, and METADATA under it. The
        // card opens on a click.
        icon("info").invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_panel_tab(), "Info");
        assert_eq!(app.get_tool_lit(), "info");
        assert_eq!(crate::testing::count_id(&app, "App::develop-card"), 1);
        assert_eq!(crate::testing::count_id(&app, "App::develop-meta"), 1);
        assert_eq!(crate::testing::count_id(&app, "App::head"), 0);
        // Bottom placement: info icon sits well below Effects.
        let effects_y = icon("effects").absolute_position().y;
        let info_y = icon("info").absolute_position().y;
        assert!(
            info_y > effects_y + 100.0,
            "info at bottom of right strip: {info_y} vs {effects_y}"
        );
        icon("edit").invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_panel_tab(), "Develop");
        assert_eq!(crate::testing::count_id(&app, "App::head"), 1);
        // No title head on the right sidebar, and Retouch is named Retouch.
        assert_eq!(crate::testing::count_id(&app, "App::right-head"), 0);
        assert_eq!(
            icon("remove").accessible_label().unwrap().as_str(),
            crate::tr!("Retouch")
        );
        // Library's loupe view (culling) also reserves the Navigator window.
        app.set_culling(true);
        crate::testing::settle(&app);
        assert_eq!(crate::testing::count_id(&app, "NavigatorSection::held"), 1);
        app.set_culling(false);
        // Shift+E is Effects, after Retouch on the strip; its icon too.
        crate::testing::press_shift(&app, "E");
        assert_eq!(app.get_panel_tab(), "Effects");
        assert_eq!(app.get_tool_lit(), "effects");
        crate::testing::press_shift(&app, "E");
        assert!(app.get_right_hidden(), "Shift+E again hides the panel");
        icon("effects").invoke_accessible_default_action();
        assert!(!app.get_right_hidden());
        assert_eq!(app.get_panel_tab(), "Effects");
        assert!(
            icon("effects").absolute_position().y > icon("remove").absolute_position().y,
            "Effects under Retouch"
        );
        icon("library").invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_workspace(), "library");
        assert_eq!(crate::testing::count_id(&app, "App::library-head"), 0);
    }

    /// Library's right panel is one state for the grid, the Loupe and
    /// Compare, with a first-time default for each: the grid leaves it
    /// closed, the Loupe opens it, and from then on it is as it was
    /// left, a hand's close too, and read back after a restart.
    #[test]
    fn librarys_right_panel_opens_first_in_the_loupe_and_is_one_state() {
        use crate::settings::Settings;
        let opened = |count: usize| {
            let app = crate::testing::window(count);
            let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(count));
            app.invoke_select(0);
            crate::testing::settle(&app);
            (app, state, worker)
        };
        let (app, _state, _worker) = opened(3);
        assert!(!app.get_library_right_set());
        // The grid first: closed, and nothing set by it.
        crate::testing::press_ctrl(&app, "1");
        crate::testing::settle(&app);
        assert!(app.get_grid_open());
        assert!(app.get_right_hidden(), "closed beside the grid at first");
        assert!(!app.get_library_right_set());
        // The Loupe: open, and set.
        crate::testing::press(&app, "e");
        crate::testing::settle(&app);
        assert!(app.get_cull_mode() && !app.get_grid_open());
        assert!(!app.get_right_hidden(), "open in the Loupe at first");
        assert!(app.get_library_right_set());
        // Back to the grid: as the Loupe left it.
        crate::testing::press(&app, "g");
        crate::testing::settle(&app);
        assert!(app.get_library_right(), "still open beside the grid");
        // Closed by hand in the grid: closed in the Loupe and Compare.
        crate::testing::press(&app, "i");
        crate::testing::settle(&app);
        assert!(!app.get_library_right());
        crate::testing::press(&app, "e");
        crate::testing::settle(&app);
        assert!(app.get_right_hidden(), "the close carries to the Loupe");
        crate::testing::press(&app, "c");
        crate::testing::settle(&app);
        assert!(app.get_right_hidden(), "and to Compare");

        // A restart reads it back: closed, and no first-time default.
        let settings = Settings {
            sidebars: crate::panes::folds(&app),
            library_right_set: Some(app.get_library_right_set()),
            ..Settings::default()
        };
        let (again, _state, _worker) = opened(3);
        crate::panes::show_folds(&again, &settings, false);
        assert!(again.get_library_right_set());
        crate::testing::press_ctrl(&again, "1");
        crate::testing::settle(&again);
        crate::testing::press(&again, "e");
        crate::testing::settle(&again);
        assert!(again.get_cull_mode());
        assert!(again.get_right_hidden(), "closed after the restart");

        // Never set: saved as such, the Loupe still opens it the first
        // time after a restart.
        let unset = Settings {
            sidebars: [("library".to_string(), [false, true])].into(),
            library_right_set: Some(false),
            ..Settings::default()
        };
        let (fresh, _state, _worker) = opened(3);
        crate::panes::show_folds(&fresh, &unset, false);
        assert!(!fresh.get_library_right_set());
        crate::testing::press_ctrl(&fresh, "1");
        crate::testing::settle(&fresh);
        crate::testing::press(&fresh, "e");
        crate::testing::settle(&fresh);
        assert!(!fresh.get_right_hidden(), "open the first time");
        // A file from before the key, with a Library fold: set.
        let older = Settings {
            sidebars: [("library".to_string(), [false, true])].into(),
            ..Settings::default()
        };
        assert!(crate::panes::library_right_set(&older));
        assert!(!crate::panes::library_right_set(&Settings::default()));
    }

    /// The photo's card heads Library's and the Map's right sidebars
    /// (§1112): in INFO's place in Library and the Map's Info tool, over
    /// LOCATION alone in the Location tool. The Info tool's place is a
    /// line, and a click on it lights the Location tool.
    #[test]
    fn the_card_heads_library_and_the_map_and_location_stands_alone() {
        use slint::ComponentHandle;
        let app = crate::testing::window(2);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(2));
        app.invoke_select(0);
        crate::panes::set_library_right_away(&app, false);
        app.set_grid_open(true);
        crate::testing::settle(&app);
        let count = |id: &str| crate::testing::count_id(&app, id);
        assert_eq!(app.get_workspace(), "library");
        assert_eq!(count("App::library-card"), 1);
        assert_eq!(count("App::library-info"), 0, "the card is INFO now");
        assert_eq!(count("App::library-meta"), 1);
        assert_eq!(
            count("MetaSection::elsewhere"),
            0,
            "Library's place in full"
        );

        app.invoke_workspace_asked("map".into());
        crate::testing::settle(&app);
        assert_eq!(app.get_workspace(), "map");
        app.set_map_tool("location".into());
        crate::testing::settle(&app);
        assert_eq!(count("App::library-card"), 1);
        assert_eq!(count("App::map-location"), 1);
        assert_eq!(count("App::library-meta"), 0, "where, and only where");

        app.set_map_tool("info".into());
        crate::testing::settle(&app);
        assert_eq!(count("App::library-card"), 1);
        assert_eq!(count("App::map-location"), 0);
        assert_eq!(count("App::library-meta"), 1);
        crate::testing::click_id(&app, "MetaSection::elsewhere");
        assert_eq!(app.get_map_tool(), "location");
        assert_eq!(count("App::map-location"), 1);
    }

    /// Library's Loupe heads its panel with the photo's card too (§1112),
    /// over METADATA, and INFO is gone from it.
    #[test]
    fn the_loupe_s_panel_is_headed_by_the_card() {
        use slint::ComponentHandle;
        let app = crate::testing::window(2);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        // Library's right sidebar out, the Loupe's panel with it.
        crate::panes::set_library_right_away(&app, false);
        let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(2));
        app.invoke_select(0);
        crate::panel::cull::enter_cull(&mut state.borrow_mut(), &app, 1);
        crate::testing::settle(&app);
        assert_eq!(app.get_panel_tab(), "Cull");
        let count = |id: &str| crate::testing::count_id(&app, id);
        assert_eq!(count("App::loupe-card"), 1);
        assert_eq!(count("MetaSection::keyword-field"), 1);
        use slint::Model;
        let order: Vec<_> = app.get_cull_order().iter().collect();
        assert_eq!(order, ["view", "metadata"], "no INFO section left to order");
        assert_eq!(
            count("ViewSection::picture-choice"),
            1,
            "the picture, in the Loupe"
        );
        assert_eq!(
            count("ViewSection::count-choice"),
            0,
            "no count in the Loupe"
        );
    }

    /// LOCATION's buttons wrap (§1112): one line in a wide panel; at the
    /// narrowest a button moves to a second line, and none is cut, each
    /// as wide as it was.
    #[test]
    fn locations_buttons_wrap_whole_at_the_narrowest_panel() {
        use slint::ComponentHandle;
        let app = crate::testing::window(1);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
        app.invoke_select(0);
        crate::panes::set_library_right_away(&app, false);
        app.set_grid_open(true);
        app.invoke_workspace_asked("map".into());
        app.set_map_tool("location".into());
        let buttons = |width: f32| {
            app.set_right_size(width);
            crate::testing::settle(&app);
            ["copy-button", "remove-button", "camera-button"]
                .map(|b| crate::testing::by_id(&app, &format!("LocationSection::{b}")))
        };
        let wide = buttons(460.0);
        assert!(
            wide.iter().all(|(at, _)| at.y == wide[0].0.y),
            "one line: {wide:?}"
        );
        let narrow = buttons(280.0);
        assert!(narrow[2].0.y > narrow[0].0.y, "Camera's below: {narrow:?}");
        for ((_, w), (_, n)) in wide.iter().zip(&narrow) {
            assert_eq!(w.width, n.width, "a button kept whole");
        }
    }

    /// The collapse (§769): the left panel shuts from its head and the
    /// filmstrip from its bar; shut, each leaves a handle that brings
    /// it back, and open there is none.
    #[test]
    fn the_left_panel_and_the_strip_shut_from_their_heads() {
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        crate::testing::settle(&app);
        let count = |id: &str| crate::testing::count_id(&app, id);
        assert_eq!(count("App::left-handle"), 0, "open, no handle");
        assert_eq!(app.get_edge_b(), 0.0, "nor at the foot");
        crate::testing::click_id(&app, "App::left-collapse");
        assert!(app.get_left_hidden());
        assert_eq!(count("App::left-handle"), 1);
        crate::testing::click_id(&app, "App::left-handle");
        assert!(!app.get_left_hidden());
        crate::testing::click_id(&app, "StripBar::strip-collapse");
        assert!(app.get_strip_hidden());
        assert!(app.get_edge_b() > 0.0, "its handle along the foot");
        crate::testing::click_id(&app, "App::left-collapse");
        assert!(app.get_left_hidden());
        let (_, left_size) = crate::testing::by_id(&app, "App::left-handle");
        let (_, bottom_size) = crate::testing::by_id(&app, "App::bottom-strip");
        assert_eq!(
            bottom_size.height, left_size.width,
            "bottom handle height matches left handle width"
        );
        crate::testing::click_id(&app, "App::left-handle");
        assert!(!app.get_left_hidden());
        crate::testing::click_id(&app, "App::bottom-strip");
        assert!(!app.get_strip_hidden());
    }

    /// At the window's least size Develop's right strip still holds
    /// its five tools and Info at its foot, apart, all in the window
    /// (670 by 531 when this was written).
    #[test]
    fn the_develop_strip_fits_at_the_least_window() {
        use slint::ComponentHandle;
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        crate::testing::settle(&app);
        let (w, h) = (app.get_least_width(), app.get_least_height());
        app.window().set_size(slint::LogicalSize::new(w, h));
        crate::testing::settle(&app);
        let icon = |id: &str| {
            let e = crate::testing::keyed(&app, "StripIcon::root", id)
                .unwrap_or_else(|| panic!("the {id} icon"));
            (e.absolute_position().y, e.size().height)
        };
        let (effects, size) = icon("effects");
        let (info, _) = icon("info");
        assert!(info >= effects + size, "Info under Effects at {h}");
        assert!(info + size <= h, "Info in the window at {h}");
    }

    /// The Effects tab for the owner's eye, drawn by Slint's software
    /// renderer: its sections at their defaults, Bloom and Halation in
    /// use with Diffusion switched off and the tool's dot lit, every
    /// section folded, and the Edit tab after the move. Run with
    /// `GREYCARD_EFFECTS_CAPTURES=DIR` and `--ignored`.
    #[test]
    #[ignore]
    fn capture_the_effects_tab() {
        use slint::ComponentHandle;
        let Some(dir) = std::env::var_os("GREYCARD_EFFECTS_CAPTURES") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::testing::drawing_backend();
        let app = crate::testing::window(3);
        crate::panel::order::install(&app);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        let shot = |app: &App, name: &str, h: f32| {
            app.window().set_size(slint::LogicalSize::new(1600.0, h));
            app.set_panel_scroll(0.0);
            for _ in 0..8 {
                i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
                crate::testing::settle(app);
            }
            let s = app.window().take_snapshot().expect("a drawing backend");
            image::RgbaImage::from_raw(s.width(), s.height(), s.as_bytes().to_vec())
                .unwrap()
                .save(dir.join(format!("{name}.png")))
                .unwrap();
        };
        let folds = |folded: bool| {
            for (_, _, set) in crate::panel::edit::FOLDS {
                set(&app, folded);
            }
        };
        folds(false);
        app.set_panel_tab("Effects".into());
        shot(&app, "1-effects-defaults", 1000.0);
        shot(&app, "1-effects-defaults-whole", 2300.0);
        app.set_bloom_amount(0.4);
        app.set_bloom_threshold(-1.0);
        app.set_halation_amount(0.3);
        app.set_halation_hue(30.0);
        app.set_diffusion_amount(0.2);
        app.set_diffusion_enabled(false);
        app.set_collapsed_vignette(true);
        app.set_collapsed_grain(true);
        app.set_collapsed_lens_blur(true);
        app.set_develop_tool_dots(ModelRc::new(VecModel::from(vec![
            false, false, false, false, true,
        ])));
        shot(&app, "2-effects-bloom-halation-diffusion-off", 1000.0);
        folds(true);
        shot(&app, "3-effects-folded", 1000.0);
        folds(false);
        app.set_panel_tab("Develop".into());
        shot(&app, "4-edit-tab-whole", 4000.0);
        folds(true);
        // Slint's software renderer panics on CURVES folded or scrolled
        // part out of view over an open frame; it is left open here.
        app.set_collapsed_curves(false);
        shot(&app, "4-edit-tab-folded", 1000.0);
    }

    /// Library's left panel with the strips (§770): Open folder is an
    /// icon in its head, not a button over the sections, and an empty
    /// ROOTS and COLLECTIONS each offer their first step as a link.
    #[test]
    fn librarys_panel_opens_from_its_head_and_empty_lists_offer_a_step() {
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_workspace_asked("library".into());
        // No roots, as the roots' pane says when there are none.
        app.set_library_note(crate::tr!("No folders in the library yet").into());
        crate::testing::settle(&app);
        let count = |id: &str| crate::testing::count_id(&app, id);
        assert_eq!(count("App::left-open"), 1, "the head's icon");
        assert_eq!(
            crate::testing::label_of(&app, "App::left-open"),
            crate::tr!("Open folder...")
        );
        assert_eq!(count("RootsSection::add-link"), 1);
        assert_eq!(count("CollectionsSection::new-link"), 1);
    }

    /// The top bar holds the jobs, the export queue, update and help in
    /// that order (§1116), the queue's button and help as big as the
    /// strips' icons, help over the right strip's column; Settings is
    /// alone at the module strip's foot. Help's menu opens and shuts, at
    /// a wide window and a short one.
    #[test]
    fn the_top_bar_holds_the_queue_and_help_and_settings_is_alone_at_the_foot() {
        use slint::ComponentHandle;
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        for (w, h) in [(1500.0, 950.0), (900.0, 560.0)] {
            app.window().set_size(slint::LogicalSize::new(w, h));
            crate::testing::settle(&app);
            let settings = crate::testing::keyed(&app, "StripIcon::root", "settings")
                .expect("the settings icon");
            let strip_icon = settings.size();
            let (queue, queue_size) = crate::testing::by_id(&app, "TopBar::queue-button");
            assert!(queue.y + queue_size.height <= app.get_top_h(), "in the bar");
            assert_eq!(queue_size, strip_icon, "as big as a strip's icon");
            assert_eq!(crate::testing::count_id(&app, "StripFoot::queue-button"), 0);
            // A strip's icon, its card saying the module's key (§1118).
            let queue_button = &crate::testing::all_by_id(&app, "TopBar::queue-button")[0];
            assert_eq!(
                queue_button.accessible_description().as_deref(),
                Some("Ctrl+Shift+X")
            );
            assert_eq!(
                queue_button.accessible_checked(),
                Some(false),
                "unlit outside Export"
            );
            let (help, help_size) = crate::testing::by_id(&app, "TopBar::help");
            assert!(help.y + help_size.height <= app.get_top_h(), "in the bar");
            assert_eq!(help_size, strip_icon);
            assert!(queue.x < help.x, "the queue, then help");
            // Help's centre over the right strip's.
            let strip_mid = w - app.get_edge_r() / 2.0;
            assert!((help.x + help_size.width / 2.0 - strip_mid).abs() <= 1.0);
            crate::testing::click_id(&app, "TopBar::help");
            crate::testing::settle(&app);
            assert_eq!(crate::testing::count_id(&app, "TopBar::camera-line"), 1);
            crate::testing::click(&app, w / 2.0, h / 2.0);
            crate::testing::settle(&app);
            assert_eq!(
                crate::testing::count_id(&app, "TopBar::camera-line"),
                0,
                "shut"
            );
        }
    }

    /// Every entry's icon reads as an SVG, and its id is its own.
    #[test]
    fn every_entry_has_an_icon_and_a_unique_id() {
        for set in [
            MODULES,
            MODULE_FOOT,
            DEVELOP_TOOLS,
            DEVELOP_TOOL_FOOT,
            LIBRARY_TOOLS,
        ] {
            for e in set {
                assert!(
                    slint::Image::load_from_svg_data(e.icon).is_ok(),
                    "{}'s icon",
                    e.id
                );
            }
            let mut ids: Vec<&str> = set.iter().map(|e| e.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), set.len());
        }
    }

    /// Each tool's dot follows its own part of the edit: none on a
    /// default, Edit's for an exposure, Crop's for an angle, Masks'
    /// for an adjustment, Retouch's for a patch, and none moves another.
    #[test]
    fn a_tools_dot_follows_its_part() {
        use greycard_edit::{Adjustment, Edit, retouch::Patch};
        let raw = std::path::Path::new("a.nef");
        let dots = |e: &Edit| tool_dots(e, None, raw, None);
        let ids: Vec<_> = DEVELOP_TOOLS.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["edit", "crop", "masks", "remove", "effects", "film"]);
        let base = Edit::default();
        assert_eq!(dots(&base), [false; 6]);
        let mut e = base.clone();
        e.light.exposure = 0.5;
        assert_eq!(dots(&e), [true, false, false, false, false, false]);
        let mut e = base.clone();
        e.geometry.angle = 2.0;
        assert_eq!(dots(&e), [false, true, false, false, false, false]);
        let mut e = base.clone();
        e.adjustments.push(Adjustment::default());
        assert_eq!(dots(&e), [false, false, true, false, false, false]);
        let mut e = base.clone();
        e.retouch.patches.push(Patch::default());
        assert_eq!(dots(&e), [false, false, false, true, false, false]);
        // The film lights the Film tab's dot alone while it is on; its
        // stocks named with it off light none.
        let mut e = base.clone();
        e.film.negative = "kodak_portra_400".into();
        e.film.paper = "kodak_portra_endura".into();
        assert_eq!(dots(&e), [false; 6]);
        e.film.enabled = true;
        assert_eq!(dots(&e), [false, false, false, false, false, true]);
        // The Negative section is the Film tab's: switched on, or a
        // setting moved, it lights the Film tab's dot and not Edit's.
        let negatives: [fn(&mut Edit); 2] =
            [|e| e.negative.enabled = true, |e| e.negative.exposure = 0.5];
        for set in negatives {
            let mut e = base.clone();
            set(&mut e);
            assert_eq!(dots(&e), [false, false, false, false, false, true], "{e:?}");
        }
        // The Effects tab's sections light its dot and not Edit's, each
        // of them, a switch as well as a slider.
        let effects: [fn(&mut Edit); 7] = [
            |e| e.vignette.amount = -1.0,
            |e| e.grain.amount = 0.3,
            |e| e.effects.bloom.amount = 0.2,
            |e| e.effects.halation.enabled = false,
            |e| e.effects.diffusion.radius = 0.03,
            |e| e.lens_blur.enabled = true,
            |e| e.grain.enabled = false,
        ];
        for set in effects {
            let mut e = base.clone();
            set(&mut e);
            assert_eq!(dots(&e), [false, false, false, false, true, false], "{e:?}");
        }
        // Against a default preset's start, what the preset set lights
        // nothing, and going back to the default does.
        let mut start = base.clone();
        start.grain.amount = 0.3;
        start.film.enabled = true;
        start.light.exposure = 0.5;
        let mut e = start.clone();
        assert_eq!(tool_dots(&e, Some(&start), raw, None), [false; 6]);
        e.grain.amount = 0.0;
        assert_eq!(
            tool_dots(&e, Some(&start), raw, None),
            [false, false, false, false, true, false]
        );
        assert_eq!(
            tool_dots(&base, Some(&start), raw, None),
            [true, false, false, false, true, true]
        );
        // A picture's default is the effects' default too.
        let jpeg = std::path::Path::new("a.jpg");
        assert_eq!(
            tool_dots(&Edit::for_picture(), None, jpeg, None),
            [false; 6]
        );
    }
}
