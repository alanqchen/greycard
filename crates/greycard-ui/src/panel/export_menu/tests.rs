use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;
use slint::platform::Key;

use crate::i18n::text;
use crate::panel::deliver::{ASKED, CHOSEN, read_sheet, show_presets_picker, show_sheet};
use crate::sheet::{ExportPreset, MARK_TEXT, Sheet};
use crate::testing::{all_by_id, count_id, keyed, menu_entries, press, settle};
use crate::{App, Shared, export, export_menu, settings};

/// The menu up, from its button.
fn open(app: &App) {
    crate::testing::click_id(app, "TopBar::export-button");
    settle(app);
}

fn button(app: &App) -> ElementHandle {
    all_by_id(app, "TopBar::export-button").remove(0)
}

/// The rows of the menus up by their keys, top first: "dialog",
/// "last", a quick export's id, a preset's name, and "more".
fn rows(app: &App) -> Vec<String> {
    menu_entries(app)
        .iter()
        .map(|r| crate::testing::key_of(r).unwrap_or_default())
        .collect()
}

/// The menu's title and its headings, top first.
fn heads(app: &App) -> Vec<String> {
    let mut found: Vec<ElementHandle> =
        ElementHandle::find_by_element_type_name(app, "PopHead").collect();
    found.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
    found
        .iter()
        .map(|h| h.accessible_label().unwrap_or_default().to_string())
        .collect()
}

/// The row of the menus up keyed `key`, as [`rows`] names them.
fn row(app: &App, key: &str) -> ElementHandle {
    menu_entries(app)
        .into_iter()
        .find(|r| crate::testing::key_of(r).as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no row {key:?}"))
}

/// The words of the row keyed `key`.
fn words(app: &App, key: &str) -> String {
    row(app, key)
        .accessible_label()
        .unwrap_or_default()
        .to_string()
}

/// The second line of the row keyed `key`.
fn line(app: &App, key: &str) -> String {
    row(app, key)
        .accessible_description()
        .unwrap_or_default()
        .to_string()
}

/// The row keyed `key`, picked as a click picks it.
fn pick(app: &App, key: &str) {
    row(app, key).invoke_accessible_default_action();
    settle(app);
}

fn preset(name: &str, sheet: Sheet) -> ExportPreset {
    ExportPreset {
        name: name.into(),
        sheet,
    }
}

/// Five presets, as the design's example has them.
fn five() -> Vec<ExportPreset> {
    vec![
        preset(
            "Web 2048",
            Sheet {
                size: "2048".into(),
                mark: MARK_TEXT.into(),
                mark_text: "me".into(),
                ..Sheet::default()
            },
        ),
        preset(
            "Client proofs",
            Sheet {
                quality: 85.0,
                size: "1024".into(),
                subfolder: "proofs".into(),
                ..Sheet::default()
            },
        ),
        preset(
            "Print",
            Sheet {
                format: "TIFF 16-bit".into(),
                border: true,
                ..Sheet::default()
            },
        ),
        preset(
            "Archive",
            Sheet {
                format: "TIFF 16-bit".into(),
                space: "Adobe RGB".into(),
                ..Sheet::default()
            },
        ),
        preset(
            "Instagram",
            Sheet {
                quality: 90.0,
                size: "Custom".into(),
                custom: "1080".into(),
                ..Sheet::default()
            },
        ),
    ]
}

/// A small picture the editor opens, of our own writing.
fn picture(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::RgbImage::from_fn(48, 32, |x, y| {
        image::Rgb([(x * 5) as u8, (y * 7) as u8, ((x + y) * 3) as u8])
    })
    .save(path)
    .unwrap();
}

/// A window on one picture in `dir`, a settings file beside it and a
/// folder to export to: the state, the settings file and the folder.
fn with_a_picture(app: &App, dir: &Path) -> (Rc<Shared>, PathBuf, PathBuf) {
    let source = dir.join("shoot").join("frame.png");
    picture(&source);
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let file = dir.join("greycard").join("settings.json");
    settings::Settings::default().save_to(&file);
    let (state, _worker) = crate::testing::state_for(app, vec![source]);
    {
        let mut st = state.borrow_mut();
        st.current = Some(0);
        st.window.settings_file = Some(file.clone());
    }
    app.set_selected(0);
    ASKED.with(|a| a.borrow_mut().take());
    CHOSEN.with(|c| c.borrow_mut().take());
    (state, file, out)
}

fn wait_for(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{} written",
            file.display()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The set let go of, as its end would.
fn set_over(app: &App, state: &Rc<Shared>) {
    state.borrow_mut().work.exporting = None;
    app.set_export_running(false);
    slint::platform::update_timers_and_animations();
}

/// The button sits right of the export queue's, says Export with no
/// key, and is dimmed exactly when Ctrl+Shift+E would open nothing:
/// nothing selected, the dialog open, a develop running, an export or
/// a queue's run under way. Culling does not dim it. Dimmed, a click
/// opens no menu. It is lit while its menu is up.
#[test]
fn the_button_is_dimmed_when_no_export_can_start() {
    let app = crate::testing::window(3);
    let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
    settle(&app);
    let (at, size) = crate::testing::by_id(&app, "TopBar::export-button");
    let (queue, queue_size) = crate::testing::by_id(&app, "TopBar::queue-button");
    assert!(
        queue.x + queue_size.width <= at.x,
        "right of the export queue"
    );
    assert_eq!(size, queue_size, "a strip's icon");
    assert_eq!(crate::testing::words_of(&button(&app)), text("Export"));
    assert_eq!(
        button(&app).accessible_description().as_deref(),
        Some(""),
        "no key on its card"
    );

    app.set_selected(-1);
    assert_eq!(button(&app).accessible_enabled(), Some(false), "no frame");
    open(&app);
    assert!(rows(&app).is_empty(), "a dimmed button opens nothing");

    app.set_selected(0);
    assert_eq!(button(&app).accessible_enabled(), Some(true));
    app.set_export_open(true);
    assert_eq!(button(&app).accessible_enabled(), Some(false), "the dialog");
    app.set_export_open(false);
    app.set_busy(true);
    assert_eq!(button(&app).accessible_enabled(), Some(false), "developing");
    app.set_busy(false);
    app.set_export_running(true);
    assert_eq!(button(&app).accessible_enabled(), Some(false), "exporting");
    app.set_export_running(false);
    app.set_export_queue_busy(true);
    assert_eq!(button(&app).accessible_enabled(), Some(false), "the queue");
    app.set_export_queue_busy(false);
    assert_eq!(button(&app).accessible_enabled(), Some(true));
    // Culling exports too (§935).
    app.set_culling(true);
    settle(&app);
    assert!(app.get_cull_mode());
    assert_eq!(button(&app).accessible_enabled(), Some(true), "culling");
    app.set_culling(false);
    settle(&app);

    assert_eq!(button(&app).accessible_checked(), Some(false));
    open(&app);
    assert!(!rows(&app).is_empty());
    assert_eq!(
        button(&app).accessible_checked(),
        Some(true),
        "lit while up"
    );
    // An export under way since: the menu goes.
    app.set_export_running(true);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut with the button dimmed");
}

/// Which rows the menu has in each state. Before the first export
/// from the dialog there is no Export with the last settings. With no
/// presets there is no Presets heading. Up to three presets are all
/// listed. With more, three are listed and More presets holds the
/// rest. The title carries the count of a selection.
#[test]
fn the_menu_lists_its_rows_for_each_state() {
    let app = crate::testing::window(3);
    let dir = crate::testing::scratch_dir("export-menu-rows");
    let file = dir.join("greycard").join("settings.json");
    settings::Settings::default().save_to(&file);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
    {
        let mut st = state.borrow_mut();
        st.current = Some(0);
        st.window.settings_file = Some(file.clone());
        st.work.export_last_folder = Some(dir.join("web"));
    }
    app.set_selected(0);
    settle(&app);

    // Before the first export, and no presets.
    open(&app);
    assert_eq!(rows(&app), ["dialog", "small", "full"]);
    assert_eq!(
        heads(&app),
        [text("Export").to_uppercase(), text("QUICK EXPORT")]
    );
    assert_eq!(words(&app, "dialog"), text("Export..."));
    assert_eq!(words(&app, "small"), text("Small JPEG"));
    assert_eq!(words(&app, "full"), text("Full-size JPEG"));
    assert_eq!(line(&app, "dialog"), text("Choose format, size and more"));
    assert_eq!(line(&app, "small"), "JPEG, quality 92 · 2048 px");
    assert_eq!(line(&app, "full"), "JPEG, quality 92 · Full size");
    let mac = cfg!(target_os = "macos");
    assert_eq!(
        app.get_export_menu_dialog_key(),
        crate::keys::platform("Ctrl+Shift+E", mac)
    );
    assert_eq!(
        app.get_export_menu_last_key(),
        crate::keys::platform("Ctrl+E", mac)
    );
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "shut by Esc");

    // An export has gone out from the dialog: Ctrl+E's row, saying
    // what the dialog holds and the folder's last part.
    settings::Settings::change_at(&file, |s| s.exported = true);
    app.set_set_count(3);
    open(&app);
    assert_eq!(rows(&app), ["dialog", "last", "small", "full"]);
    assert_eq!(
        heads(&app),
        [
            crate::tr!("Export {n} photo" | "Export {n} photos" % 3).to_uppercase(),
            text("QUICK EXPORT")
        ]
    );
    assert_eq!(heads(&app)[0], "EXPORT 3 PHOTOS");
    assert_eq!(words(&app, "last"), text("Export with the last settings"));
    assert_eq!(line(&app, "last"), "JPEG, quality 92 · Full size · web");
    press(&app, Key::Escape);
    settle(&app);
    app.set_set_count(1);

    // Two presets: both listed, by name, and no More presets.
    let all = five();
    state.borrow_mut().work.export_presets = vec![all[0].clone(), all[2].clone()];
    open(&app);
    assert_eq!(
        rows(&app),
        ["dialog", "last", "small", "full", "Print", "Web 2048"]
    );
    assert_eq!(
        heads(&app),
        [
            text("Export").to_uppercase(),
            text("QUICK EXPORT"),
            text("PRESETS")
        ]
    );
    assert_eq!(
        line(&app, "Web 2048"),
        "JPEG, quality 92 · 2048 px · Watermark"
    );
    assert_eq!(line(&app, "Print"), "TIFF 16-bit · Full size · Border");
    press(&app, Key::Escape);
    settle(&app);

    // Five: the two used last first, one more by name, and the rest
    // under More presets.
    state.borrow_mut().work.export_presets = all.clone();
    settings::Settings::change_at(&file, |s| {
        s.export_recent_presets = vec!["Web 2048".into(), "Client proofs".into()];
    });
    open(&app);
    assert_eq!(
        rows(&app)[4..],
        ["Web 2048", "Client proofs", "Archive", "more"]
    );
    assert_eq!(words(&app, "more"), text("More presets"));
    assert_eq!(
        line(&app, "Client proofs"),
        "JPEG, quality 85 · 1024 px · proofs, next to each original"
    );
    assert_eq!(line(&app, "Archive"), "TIFF 16-bit · Full size · Adobe RGB");
    assert_eq!(count_id(&app, "TopBar::export-more-preset"), 0, "shut");
    crate::testing::open_submenu(&app, &text("More presets"));
    let more: Vec<String> = all_by_id(&app, "TopBar::export-more-preset")
        .iter()
        .map(|r| r.accessible_label().unwrap_or_default().to_string())
        .collect();
    assert_eq!(more, ["Instagram", "Print"]);
    assert_eq!(
        keyed(&app, "TopBar::export-more-preset", "Instagram")
            .and_then(|r| r.accessible_description())
            .as_deref(),
        Some("JPEG, quality 90 · 1080 px")
    );
    press(&app, Key::Escape);
    settle(&app);
    assert!(rows(&app).is_empty(), "Esc shuts both");

    // The dialog on a preset as saved: Ctrl+E's row names it. Edited,
    // or with none, it says the format and size. With a subfolder it
    // says that in the folder's place.
    show_sheet(&app, &all[0].sheet);
    show_presets_picker(&app, &all, Some("Web 2048"));
    open(&app);
    assert_eq!(line(&app, "last"), "Web 2048 · web");
    press(&app, Key::Escape);
    settle(&app);
    app.set_export_quality(70.0);
    show_presets_picker(&app, &all, Some("Web 2048"));
    app.set_export_subfolder("small".into());
    open(&app);
    assert_eq!(
        line(&app, "last"),
        "JPEG, quality 70 · 2048 px · small, next to each original"
    );
    press(&app, Key::Escape);
    settle(&app);

    // A key moved in Settings is the row's.
    let mut saved = std::collections::BTreeMap::new();
    saved.insert("export-again".to_string(), "Ctrl+J".to_string());
    crate::keys::load(&app, &saved);
    open(&app);
    assert_eq!(
        app.get_export_menu_last_key(),
        crate::keys::platform("Ctrl+J", mac)
    );
    press(&app, Key::Escape);
    settle(&app);
    crate::keys::load(&app, &Default::default());
    crate::testing::remove_scratch(state, &dir);
}

/// Export... opens the dialog, and Export with the last settings sends
/// the selection as the dialog stands into its folder, with no chooser,
/// as Ctrl+E does.
#[test]
fn the_two_commands_do_what_their_keys_do() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-commands");
    let (state, file, out) = with_a_picture(&app, &dir);
    state.borrow_mut().work.export_last_folder = Some(out.clone());
    settle(&app);

    open(&app);
    pick(&app, "dialog");
    assert!(app.get_export_open(), "the dialog");
    assert!(rows(&app).is_empty(), "the menu shut");
    assert!(state.borrow().work.exporting.is_none());
    app.set_export_open(false);
    settle(&app);

    settings::Settings::change_at(&file, |s| s.exported = true);
    app.set_export_format("PNG".into());
    open(&app);
    pick(&app, "last");
    assert!(!app.get_export_open(), "no dialog");
    assert!(ASKED.with(|a| a.borrow().is_none()), "no chooser");
    let set = state.borrow().work.exporting.clone().expect("the set");
    assert_eq!(set.folder.as_deref(), Some(out.as_path()));
    assert_eq!(set.settings.format, export::Format::Png, "the dialog's");
    wait_for(&out.join("frame.png"));
    set_over(&app, &state);
    crate::testing::remove_scratch(state, &dir);
}

/// A quick export asks for the folder, opening where the dialog's
/// chooser would, and exports the selection there with its own
/// settings. The dialog's fields and its preset stay as they were,
/// and the dialog is not marked as exported from. The folder picked
/// is the one exports go to from then on.
#[test]
fn a_quick_export_asks_for_the_folder_and_leaves_the_dialog_alone() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-quick");
    let (state, file, out) = with_a_picture(&app, &dir);
    // The dialog as the user left it: a preset, edited since.
    let presets = five();
    state.borrow_mut().work.export_presets = presets.clone();
    show_sheet(&app, &presets[3].sheet);
    show_presets_picker(&app, &presets, Some("Archive"));
    app.set_export_quality(55.0);
    app.set_export_name("{name}-x".into());
    let before = read_sheet(&app);
    settle(&app);

    CHOSEN.with(|c| *c.borrow_mut() = Some(Some(out.clone())));
    open(&app);
    pick(&app, "small");
    assert!(rows(&app).is_empty(), "the menu shut");
    assert_eq!(
        ASKED.with(|a| a.borrow_mut().take()),
        Some(dir.join("shoot")),
        "the chooser, on the photo's own folder before any export"
    );
    let set = state
        .borrow()
        .work
        .exporting
        .clone()
        .unwrap_or_else(|| panic!("no set: {}", app.get_status()));
    assert_eq!(set.total, 1);
    assert_eq!(set.folder.as_deref(), Some(out.as_path()));
    assert_eq!(set.sub, None);
    assert_eq!(set.settings.format, export::Format::Jpeg);
    assert_eq!(set.settings.quality, 92);
    assert_eq!(set.settings.long_edge, Some(2048));
    assert_eq!(set.preset, None);
    assert_eq!(set.on_exists, export::OnExists::default());
    wait_for(&out.join("frame.jpg"));
    set_over(&app, &state);

    assert_eq!(read_sheet(&app), before, "the dialog's fields");
    assert_eq!(app.get_export_preset(), "Archive");
    assert!(!app.get_export_open());
    assert_eq!(
        state.borrow().work.export_last_folder.as_deref(),
        Some(out.as_path())
    );
    let kept = settings::Settings::load_from(&file);
    assert_eq!(kept.export_last_folder, out.to_string_lossy());
    assert!(!kept.exported, "Ctrl+E still opens the dialog");
    assert!(kept.export_recent_presets.is_empty());

    // Full-size JPEG: the next chooser opens on the folder picked. A
    // file of that name is there, which the overwrite sheet asks
    // about as it does for any direct export: unique names.
    CHOSEN.with(|c| *c.borrow_mut() = Some(Some(out.clone())));
    open(&app);
    pick(&app, "full");
    assert_eq!(ASKED.with(|a| a.borrow_mut().take()), Some(out.clone()));
    assert!(state.borrow().work.exporting.is_none());
    assert!(app.global::<crate::OverwriteState>().get_open());
    app.global::<crate::OverwriteState>().invoke_answered(1);
    let set = state.borrow().work.exporting.clone().expect("the set");
    assert_eq!(set.settings.long_edge, None, "the picture's own size");
    assert_eq!(set.settings, export_menu::full().settings());
    wait_for(&out.join("frame-1.jpg"));
    set_over(&app, &state);
    assert_eq!(read_sheet(&app), before);
    crate::testing::remove_scratch(state, &dir);
}

/// The chooser canceled: nothing is exported, nothing asked again,
/// and the folder exports go to is the one it was.
#[test]
fn a_chooser_canceled_exports_nothing() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-cancel");
    let (state, file, out) = with_a_picture(&app, &dir);
    state.borrow_mut().work.export_presets = five();
    state.borrow_mut().work.export_last_folder = Some(out.clone());
    settle(&app);
    for row in ["small", "full", "Archive"] {
        // No answer set: the chooser is canceled.
        open(&app);
        pick(&app, row);
        assert_eq!(
            ASKED.with(|a| a.borrow_mut().take()),
            Some(out.clone()),
            "{row}"
        );
        let st = state.borrow();
        assert!(st.work.exporting.is_none(), "{row}");
        assert!(!st.work.export_choosing, "{row}");
        assert_eq!(st.work.export_last_folder.as_deref(), Some(out.as_path()));
        assert_eq!(app.get_status(), "export canceled", "{row}");
        assert!(!app.get_export_open(), "{row}");
    }
    assert_eq!(
        std::fs::read_dir(&out).unwrap().count(),
        0,
        "nothing written"
    );
    let kept = settings::Settings::load_from(&file);
    assert!(kept.export_recent_presets.is_empty(), "no preset exported");
    crate::testing::remove_scratch(state, &dir);
}

/// A preset is exported with its own sheet under its name. One with a
/// subfolder goes next to each original at once, with no chooser. One
/// without asks for the folder. Each goes to the front of the presets
/// last exported with, as an export from the dialog under a preset
/// does, and a preset deleted since is no longer listed.
#[test]
fn a_preset_exports_and_goes_first_among_the_recent() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-presets");
    let (state, file, out) = with_a_picture(&app, &dir);
    let presets = five();
    state.borrow_mut().work.export_presets = presets.clone();
    let before = read_sheet(&app);
    let chosen = app.get_export_preset();
    let recent = || settings::Settings::load_from(&file).export_recent_presets;
    settle(&app);

    open(&app);
    assert_eq!(
        rows(&app)[3..],
        ["Archive", "Client proofs", "Instagram", "more"],
        "by name, none used yet"
    );
    pick(&app, "Client proofs");
    assert!(ASKED.with(|a| a.borrow().is_none()), "no chooser");
    {
        let st = state.borrow();
        assert!(!st.work.export_choosing);
        let set = st.work.exporting.as_ref().expect("a set, at once");
        assert_eq!(set.folder, None);
        assert_eq!(set.sub.as_deref(), Some(Path::new("proofs")));
        assert_eq!(set.preset.as_deref(), Some("Client proofs"));
        assert_eq!(set.settings.quality, 85);
        assert_eq!(set.settings.long_edge, Some(1024));
    }
    wait_for(&dir.join("shoot").join("proofs").join("frame.jpg"));
    set_over(&app, &state);
    assert_eq!(recent(), ["Client proofs"]);
    assert_eq!(read_sheet(&app), before, "the dialog's fields");
    assert_eq!(app.get_export_preset(), chosen, "and its preset");

    // One with no subfolder: the chooser, then the set under its name.
    CHOSEN.with(|c| *c.borrow_mut() = Some(Some(out.clone())));
    open(&app);
    assert_eq!(
        rows(&app)[3..],
        ["Client proofs", "Archive", "Instagram", "more"],
        "the one used, then by name"
    );
    crate::testing::open_submenu(&app, &text("More presets"));
    keyed(&app, "TopBar::export-more-preset", "Web 2048")
        .expect("under More presets")
        .invoke_accessible_default_action();
    settle(&app);
    assert!(rows(&app).is_empty(), "both menus shut");
    assert_eq!(
        ASKED.with(|a| a.borrow_mut().take()),
        Some(dir.join("shoot"))
    );
    let set = state.borrow().work.exporting.clone().expect("the set");
    assert_eq!(set.folder.as_deref(), Some(out.as_path()));
    assert_eq!(set.preset.as_deref(), Some("Web 2048"));
    assert!(set.settings.watermark.is_some(), "the preset's mark");
    wait_for(&out.join("frame.jpg"));
    set_over(&app, &state);
    assert_eq!(recent(), ["Web 2048", "Client proofs"]);
    assert_eq!(read_sheet(&app), before);

    // From the dialog, under a preset as saved: first of the recent
    // too. Edited, the sheet is no preset and the list stays.
    // The name is there by now, so the overwrite sheet asks first:
    // unique names.
    show_sheet(&app, &presets[4].sheet);
    show_presets_picker(&app, &presets, Some("Instagram"));
    app.invoke_export();
    assert!(app.global::<crate::OverwriteState>().get_open());
    app.global::<crate::OverwriteState>().invoke_answered(1);
    assert!(state.borrow().work.exporting.is_some());
    wait_for(&out.join("frame-1.jpg"));
    set_over(&app, &state);
    assert_eq!(recent(), ["Instagram", "Web 2048", "Client proofs"]);
    settings::Settings::change_at(&file, |s| {
        s.export_recent_presets = vec!["Web 2048".into(), "Client proofs".into()];
    });
    app.set_export_quality(40.0);
    show_presets_picker(&app, &presets, Some("Instagram"));
    app.invoke_export();
    app.global::<crate::OverwriteState>().invoke_answered(1);
    wait_for(&out.join("frame-2.jpg"));
    set_over(&app, &state);
    assert_eq!(recent(), ["Web 2048", "Client proofs"], "no preset's");

    // A preset deleted: gone from the menu, its place filled by name.
    state
        .borrow_mut()
        .work
        .export_presets
        .retain(|p| p.name != "Web 2048");
    // The dialog has exported by now, so its row is in the menu too.
    open(&app);
    assert_eq!(
        rows(&app)[4..],
        ["Client proofs", "Archive", "Instagram", "more"]
    );
    press(&app, Key::Escape);
    settle(&app);
    crate::testing::remove_scratch(state, &dir);
}

/// A menu export that cannot run writes nothing and opens the Export
/// dialog on its settings with the reason: a watermark with nothing to
/// draw, said before any folder is asked for, and a folder that is not
/// there, said once it is picked.
#[test]
fn a_menu_export_that_cannot_run_opens_the_dialog_on_its_settings() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-refused");
    let (state, _file, _out) = with_a_picture(&app, &dir);
    let unmarked = Sheet {
        size: "1024".into(),
        mark: MARK_TEXT.into(),
        mark_text: "  ".into(),
        ..Sheet::default()
    };
    let presets = vec![preset("Signed", unmarked.clone())];
    state.borrow_mut().work.export_presets = presets;
    settle(&app);

    open(&app);
    pick(&app, "Signed");
    assert!(ASKED.with(|a| a.borrow().is_none()), "no folder asked for");
    assert!(state.borrow().work.exporting.is_none());
    assert!(!state.borrow().work.export_choosing);
    assert!(app.get_export_open(), "the dialog");
    assert!(
        app.get_status().starts_with("not exported: "),
        "{}",
        app.get_status()
    );
    assert_eq!(read_sheet(&app), unmarked, "on the preset's settings");
    assert_eq!(app.get_export_preset(), "Signed");
    assert!(!app.get_export_preset_edited());
    app.set_export_open(false);
    settle(&app);

    // A folder gone by the time it is looked at.
    let gone = dir.join("unplugged");
    CHOSEN.with(|c| *c.borrow_mut() = Some(Some(gone.clone())));
    open(&app);
    pick(&app, "small");
    assert!(ASKED.with(|a| a.borrow_mut().take()).is_some());
    assert!(state.borrow().work.exporting.is_none());
    assert!(!state.borrow().work.export_choosing);
    assert_eq!(
        app.get_status(),
        format!("not exported: {} is not there", gone.display())
    );
    assert!(app.get_export_open(), "the dialog");
    assert_eq!(read_sheet(&app), export_menu::small());
    assert_eq!(app.get_export_preset(), crate::panel::deliver::NO_PRESET);
    assert!(!gone.exists(), "never made");
    crate::testing::remove_scratch(state, &dir);
}

/// The menu's keys are the menus' own: Down passes the title and a
/// heading to the next row, Return picks, Up from the top goes to the
/// last row, Right opens More presets and Left shuts it.
#[test]
fn the_keys_move_over_the_headings_and_open_more_presets() {
    let app = crate::testing::window(1);
    let dir = crate::testing::scratch_dir("export-menu-keys");
    let (state, _file, out) = with_a_picture(&app, &dir);
    state.borrow_mut().work.export_presets = five();
    state.borrow_mut().work.export_last_folder = Some(out.clone());
    settle(&app);

    // Down past the title: Export...
    open(&app);
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::Return);
    settle(&app);
    assert!(app.get_export_open(), "Export..., the first row");
    app.set_export_open(false);
    settle(&app);

    // Down again, past the separator and QUICK EXPORT: Small JPEG,
    // whose chooser is asked (and canceled).
    open(&app);
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::DownArrow);
    settle(&app);
    press(&app, Key::Return);
    settle(&app);
    assert!(!app.get_export_open());
    assert_eq!(ASKED.with(|a| a.borrow_mut().take()), Some(out.clone()));
    assert_eq!(app.get_status(), "export canceled");

    // Up from the top: More presets, the last row. Right opens it,
    // Left shuts it and Esc shuts the menu.
    open(&app);
    press(&app, Key::UpArrow);
    settle(&app);
    press(&app, Key::RightArrow);
    settle(&app);
    assert_eq!(count_id(&app, "TopBar::export-more-preset"), 2, "open");
    press(&app, Key::LeftArrow);
    settle(&app);
    assert_eq!(count_id(&app, "TopBar::export-more-preset"), 0, "shut");
    assert!(!rows(&app).is_empty(), "the menu still up");
    // Up from More presets, past no heading: the third preset.
    press(&app, Key::UpArrow);
    settle(&app);
    CHOSEN.with(|c| *c.borrow_mut() = Some(Some(out.clone())));
    press(&app, Key::Return);
    settle(&app);
    let set = state.borrow().work.exporting.clone().expect("the set");
    assert_eq!(set.preset.as_deref(), Some("Instagram"));
    wait_for(&out.join("frame.jpg"));
    set_over(&app, &state);
    crate::testing::remove_scratch(state, &dir);
}

/// The menu opens under the bar at the window's right, as the bar's
/// popovers do. In a window too short for it the menu is no taller
/// than the window, and the keys bring its last row into view.
#[test]
fn the_menu_sits_under_the_bar_and_scrolls_in_a_short_window() {
    let app = crate::testing::window(1);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
    state.borrow_mut().current = Some(0);
    state.borrow_mut().work.export_presets = five();
    app.set_selected(0);
    let card = |app: &App| {
        let rows = menu_entries(app);
        let first = rows.first().expect("rows");
        (first.absolute_position(), first.size())
    };
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    settle(&app);
    open(&app);
    let (at, size) = card(&app);
    assert!(at.y >= app.get_top_h(), "under the bar");
    assert!(
        at.x + size.width <= 1500.0 - 8.0,
        "inside the window's right"
    );
    assert!(at.x + size.width >= 1500.0 - 20.0, "at its right end");
    assert!(size.width <= 340.0);
    let last = menu_entries(&app).pop().unwrap();
    assert!(last.absolute_position().y + last.size().height <= 950.0);
    press(&app, Key::Escape);
    settle(&app);

    // A row past the window's foot is cut off whole, and is not found
    // until the keys scroll to it.
    app.window().set_size(slint::LogicalSize::new(900.0, 260.0));
    settle(&app);
    open(&app);
    let found = rows(&app);
    assert_eq!(found[0], "dialog");
    assert!(
        !found.contains(&"more".to_string()),
        "out of sight: {found:?}"
    );
    press(&app, Key::UpArrow);
    settle(&app);
    let last = row(&app, "more");
    let foot = last.absolute_position().y + last.size().height;
    assert!(foot <= 260.0, "scrolled into view, its foot at {foot}");
    assert!(
        !rows(&app).contains(&"dialog".to_string()),
        "the first row scrolled away"
    );
    press(&app, Key::Escape);
    settle(&app);
}
