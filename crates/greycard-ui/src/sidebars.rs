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
        // The module strip: the grid
        name: || tr!("Library"),
        key: "G",
        icon: icon!("grid-2x2.svg"),
    },
    Entry {
        id: "cull",
        // The module strip: one photo large, to rate, flag and compare
        name: || tr!("Cull"),
        key: "N",
        icon: icon!("scissors.svg"),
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
        key: "Ctrl+4",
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
        // The tool strip
        name: || tr!("Crop"),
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
];

/// Library's tools: the right sidebar of INFO and METADATA; Cull's
/// too, whose sidebar holds VIEW between them.
pub(crate) const LIBRARY_TOOLS: &[Entry] = &[Entry {
    id: "info",
    // The tool strip: Library's INFO and METADATA
    name: || tr!("Info"),
    key: "I",
    icon: icon!("info.svg"),
}];

/// The Export queue module's tool (§852): its right panel, PHOTO and
/// SET. A panel's icon, not Info's, so it is not taken for Library's
/// metadata.
pub(crate) const EXPORT_TOOLS: &[Entry] = &[Entry {
    id: "set",
    // The tool strip: the Export queue module's right panel
    name: || tr!("Set details"),
    key: "",
    icon: icon!("panel-right.svg"),
}];

/// Map's tools (§853): Location, the photo's card over LOCATION, and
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

/// Which of Develop's tools hold a change from the frame's default, in
/// [`DEVELOP_TOOLS`]' order: Crop its geometry, Masks an adjustment,
/// Retouch a patch, and Edit anything else ([`greycard_library::is_default_edit`]
/// on the edit with those three put back).
pub(crate) fn tool_dots(
    edit: &greycard_edit::Edit,
    path: &std::path::Path,
    iso: Option<Option<u32>>,
) -> Vec<bool> {
    let rest = || {
        let mut rest = edit.clone();
        rest.geometry = Default::default();
        rest.adjustments.clear();
        rest.retouch.patches.clear();
        !greycard_library::is_default_edit(&rest, path, iso)
    };
    DEVELOP_TOOLS
        .iter()
        .map(|t| match t.id {
            "crop" => edit.geometry != Default::default(),
            "masks" => !edit.adjustments.is_empty(),
            "remove" => !edit.retouch.patches.is_empty(),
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
            tool_dots(edit, path, iso)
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
        let moved = std::collections::BTreeMap::from([("crop".to_string(), "K".to_string())]);
        crate::keys::load(&app, &moved);
        assert_eq!(crop(&app), "K");
        crate::keys::load(&app, &Default::default());
        assert_eq!(crop(&app), "C");
    }

    /// The strips on (§769): a tool's icon opens its panel, the lit
    /// one's shuts the right sidebar and another opens it again; Q is
    /// Remove's; a module's icon switches the workspace.
    #[test]
    fn the_strips_open_their_panels_and_the_lit_one_shuts() {
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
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
        icon("crop").invoke_accessible_default_action();
        assert!(app.get_right_hidden());
        crate::testing::press(&app, "m");
        assert!(!app.get_right_hidden(), "M expands the right sidebar");
        assert_eq!(app.get_panel_tab(), "Masks");
        // Info tool is at the bottom of Develop's right toolbar and shows INFO + METADATA.
        icon("info").invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_panel_tab(), "Info");
        assert_eq!(app.get_tool_lit(), "info");
        assert_eq!(crate::testing::count_id(&app, "App::develop-info"), 1);
        assert_eq!(crate::testing::count_id(&app, "App::develop-meta"), 1);
        assert_eq!(crate::testing::count_id(&app, "App::head"), 0);
        // Bottom placement: info icon sits well below Retouch.
        let remove_y = icon("remove").absolute_position().y;
        let info_y = icon("info").absolute_position().y;
        assert!(
            info_y > remove_y + 100.0,
            "info at bottom of right strip: {info_y} vs {remove_y}"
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
        icon("library").invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_workspace(), "library");
        assert_eq!(crate::testing::count_id(&app, "App::library-head"), 0);
    }

    /// The photo's card heads Library's and the Map's right sidebars
    /// (§853): in INFO's place in Library and the Map's Info tool, over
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
        app.set_library_right_away(false);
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

    /// LOCATION's buttons wrap (§853): one line in a wide panel; at the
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
        app.set_library_right_away(false);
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

    /// The module strip's foot (§756): the queue's and help's icons sit
    /// over Settings, and each popover's card fits the window beside
    /// the strip, wide or short. (The test backend measures a popup's
    /// contents from the popup's own corner, so where it lands is the
    /// screenshots' to show.)
    #[test]
    fn the_foot_s_icons_sit_over_settings_and_their_cards_fit() {
        use slint::ComponentHandle;
        let app = crate::testing::window(3);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        for (w, h) in [(1500.0, 950.0), (900.0, 560.0)] {
            app.window().set_size(slint::LogicalSize::new(w, h));
            crate::testing::settle(&app);
            let settings = crate::testing::keyed(&app, "StripIcon::root", "settings")
                .expect("the settings icon")
                .absolute_position();
            let (queue, _) = crate::testing::by_id(&app, "StripFoot::queue-button");
            let (help, _) = crate::testing::by_id(&app, "StripFoot::help");
            assert!(
                queue.x < app.get_edge_l() && help.x < app.get_edge_l(),
                "in the strip"
            );
            assert!(
                queue.y < help.y && help.y < settings.y,
                "queue, help, then Settings"
            );
            let room = w - app.get_edge_l();
            crate::testing::click_id(&app, "StripFoot::help");
            crate::testing::settle(&app);
            let (last, last_size) = crate::testing::by_id(&app, "StripFoot::camera-line");
            assert!(last.y + last_size.height < h, "help's card fits {h}");
            assert!(last_size.width < room, "and beside the strip");
            crate::testing::click(&app, w / 2.0, h / 2.0);
            crate::testing::settle(&app);
            assert_eq!(
                crate::testing::count_id(&app, "StripFoot::camera-line"),
                0,
                "shut"
            );
        }
    }

    /// The modules down the strip (§756): Library, Cull, Develop and
    /// Map, Ctrl+1–4 in that order; Cull's own key is N, and its icon
    /// opens it on the frame and is lit there.
    #[test]
    fn the_modules_are_library_cull_develop_and_map() {
        let ids: Vec<_> = MODULES.iter().map(|m| m.id).collect();
        assert_eq!(ids, ["library", "cull", "develop", "map"]);
        let app = crate::testing::window(3);
        let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        crate::testing::settle(&app);
        let cull = crate::testing::keyed(&app, "StripIcon::root", "cull").expect("the cull icon");
        assert_eq!(cull.accessible_description().as_deref(), Some("N"));
        assert_eq!(
            cull.accessible_label().unwrap().as_str(),
            crate::tr!("Cull")
        );
        cull.invoke_accessible_default_action();
        crate::testing::settle(&app);
        assert_eq!(app.get_workspace(), "cull");
        assert!(state.borrow().culling.cull.is_some(), "culling");
        let cull = crate::testing::keyed(&app, "StripIcon::root", "cull").expect("the cull icon");
        assert_eq!(cull.accessible_checked(), Some(true));
        let map = crate::testing::keyed(&app, "StripIcon::root", "map").expect("the map icon");
        let ctrl4 = crate::keys::platform("Ctrl+4", cfg!(target_os = "macos"));
        assert_eq!(
            map.accessible_description().as_deref(),
            Some(ctrl4.as_str())
        );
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
        let dots = |e: &Edit| tool_dots(e, raw, None);
        let ids: Vec<_> = DEVELOP_TOOLS.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["edit", "crop", "masks", "remove"]);
        let base = Edit::default();
        assert_eq!(dots(&base), [false; 4]);
        let mut e = base.clone();
        e.light.exposure = 0.5;
        assert_eq!(dots(&e), [true, false, false, false]);
        let mut e = base.clone();
        e.geometry.angle = 2.0;
        assert_eq!(dots(&e), [false, true, false, false]);
        let mut e = base.clone();
        e.adjustments.push(Adjustment::default());
        assert_eq!(dots(&e), [false, false, true, false]);
        let mut e = base.clone();
        e.retouch.patches.push(Patch::default());
        assert_eq!(dots(&e), [false, false, false, true]);
    }
}
