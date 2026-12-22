use super::*;
use crate::testing::{folder, state_for, window};

/// A scratch store in place of the user's, and gone after.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "greycard-meta-presets-{tag}-{}",
            std::process::id()
        ));
        greycard_core::testing::remove_dir_retry(&dir);
        STORE.with(|s| *s.borrow_mut() = Some(Store::at(dir.clone())));
        Self(dir)
    }

    fn store(&self) -> Store {
        Store::at(self.0.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        STORE.with(|s| *s.borrow_mut() = None);
        greycard_core::testing::remove_dir_retry(&self.0);
    }
}

/// The sheet's fields and a preset are one another's, the unticked
/// out and the lists comma-separated.
#[test]
fn the_sheets_fields_are_a_preset() {
    let p = Preset {
        creator: Some(vec!["A".into(), "B".into()]),
        status: Some(CopyrightStatus::PublicDomain),
        city: Some("Lisbon".into()),
        keywords: Some(vec!["dusk".into(), "harbor".into()]),
        keywords_replace: true,
        ..Preset::default()
    };
    let (ticks, texts) = fields_of(&p);
    assert_eq!(ticks.len(), FIELDS);
    assert_eq!(texts.len(), FIELDS);
    assert_eq!(texts[0], "A, B");
    assert_eq!(texts[2], "PublicDomain");
    assert_eq!(texts[12], "dusk, harbor");
    assert_eq!(preset_of(&ticks, &texts, true), p);
    // Typed but not ticked: not the preset's.
    let mut texts = texts;
    texts[1] = "© C".into();
    assert_eq!(preset_of(&ticks, &texts, true).copyright, None);
}

/// The editor saves a preset under a name, the menus then offer it,
/// and applying it lays its fields on the selection, one undo taking
/// them back.
#[test]
fn a_preset_is_saved_offered_and_laid_on_the_selection() {
    let scratch = Scratch::new("apply");
    let app = window(2);
    let (state, worker) = state_for(&app, folder(2));
    show_names(&app);
    app.invoke_select(0);
    // In Library's loupe, where a preset is laid and its undo is in reach.
    crate::panel::cull::enter_cull(&mut state.borrow_mut(), &app, 1);
    assert_eq!(
        app.global::<crate::MetaPresetState>()
            .get_names()
            .row_count(),
        0
    );
    app.global::<crate::MetaPresetState>().invoke_asked();
    assert!(app.global::<crate::MetaPresetState>().get_open());
    let mut ticks = vec![false; FIELDS];
    let mut texts = vec![String::new(); FIELDS];
    ticks[1] = true;
    texts[1] = "© 2026 A".into();
    ticks[7] = true;
    texts[7] = "Lisbon".into();
    app.global::<crate::MetaPresetState>()
        .set_ticks(ModelRc::new(VecModel::from(ticks)));
    let texts: Vec<slint::SharedString> = texts.into_iter().map(Into::into).collect();
    app.global::<crate::MetaPresetState>()
        .set_texts(ModelRc::new(VecModel::from(texts)));
    app.global::<crate::MetaPresetState>()
        .invoke_saved("Studio".into());
    assert_eq!(scratch.store().list().len(), 1);
    let names: Vec<String> = app
        .global::<crate::MetaPresetState>()
        .get_names()
        .iter()
        .map(|n| n.to_string())
        .collect();
    assert_eq!(names, ["Studio"]);
    assert_eq!(
        app.global::<crate::MetaPresetState>().get_chosen(),
        "Studio"
    );

    assert!(apply(&state, &app, &worker, "Studio"));
    let meta = |st: &crate::State| st.sidecars[0].meta.clone();
    let laid = meta(&state.borrow());
    assert_eq!(laid.credit.copyright, "© 2026 A");
    assert_eq!(laid.city, "Lisbon");
    assert!(app.get_status().contains("Studio"), "{}", app.get_status());
    // The METADATA section's rows say them (§768).
    crate::panel::words::show_frame_words(&state.borrow(), &app);
    let row = |key: &str| {
        app.get_meta_fields()
            .iter()
            .find(|f| f.key == key)
            .map(|f| f.value.to_string())
            .unwrap_or_default()
    };
    assert_eq!(row("copyright"), "© 2026 A");
    assert_eq!(row("city"), "Lisbon");
    // A row typed into: that field alone, on the photo. Its keys say
    // what is typed, then the field is done with.
    app.invoke_meta_field_typed("country".into(), " Portugal ".into());
    app.invoke_meta_field_edited("country".into(), " Portugal ".into());
    assert_eq!(meta(&state.borrow()).country, "Portugal");
    assert_eq!(meta(&state.borrow()).city, "Lisbon", "the rest kept");
    app.invoke_undo();
    app.invoke_undo();
    let back = meta(&state.borrow());
    assert!(
        back.credit.is_empty() && back.city.is_empty() && back.country.is_empty(),
        "{back:?}"
    );

    // Deleted: the menus no longer offer it.
    app.global::<crate::MetaPresetState>()
        .invoke_deleted("Studio".into());
    assert_eq!(
        app.global::<crate::MetaPresetState>()
            .get_names()
            .row_count(),
        0
    );
    assert!(!apply(&state, &app, &worker, "Studio"));
}

/// Escape closes the metadata presets sheet from the window's keys, as
/// it does every other sheet, and goes no further: a tool in hand
/// behind it stays in hand.
#[test]
fn escape_closes_the_sheet_and_only_the_sheet() {
    let _scratch = Scratch::new("escape");
    let app = window(1);
    let (_state, _worker) = state_for(&app, folder(1));
    app.invoke_select(0);
    app.global::<crate::MetaPresetState>().invoke_asked();
    assert!(app.global::<crate::MetaPresetState>().get_open());
    app.set_placing("Brush".into());
    crate::testing::settle(&app);
    crate::testing::press(&app, slint::platform::Key::Escape);
    assert!(!app.global::<crate::MetaPresetState>().get_open());
    assert_eq!(app.get_placing(), "Brush", "the tool behind it kept");
}

/// With more than one photo chosen a preset asks first: Cancel lays
/// nothing; Active lays it on the active photo alone; All selected on
/// every one. "Don't show again" keeps the answer as the setting, after
/// which the preset goes there with no question; one photo never asks.
#[test]
fn a_preset_over_several_photos_asks_active_or_all() {
    let scratch = Scratch::new("ask");
    let app = window(3);
    let (state, worker) = state_for(&app, folder(3));
    scratch
        .store()
        .save(
            "Studio",
            &Preset {
                copyright: Some("© 2026 A".into()),
                ..Preset::default()
            },
        )
        .unwrap();
    show_names(&app);
    app.invoke_select(0);
    let ask = || app.global::<crate::MetaApplyState>();
    let rights = |state: &Rc<Shared>| -> Vec<String> {
        let st = state.borrow();
        (0..3)
            .map(|i| st.sidecars[i].meta.credit.copyright.clone())
            .collect()
    };
    let clear = |state: &Rc<Shared>| {
        let mut st = state.borrow_mut();
        for sidecar in st.sidecars.iter_mut().take(3) {
            sidecar.meta.credit.copyright.clear();
        }
    };
    // One photo: no question.
    assert!(apply(&state, &app, &worker, "Studio"));
    assert!(!ask().get_open());
    assert_eq!(rights(&state), ["© 2026 A", "", ""]);
    clear(&state);
    // Three chosen, the first the active one.
    state.borrow_mut().views.picked = vec![0, 1, 2];
    assert!(!apply(&state, &app, &worker, "Studio"), "asked first");
    assert!(ask().get_open());
    assert_eq!(
        (ask().get_preset().as_str(), ask().get_count()),
        ("Studio", 3)
    );
    assert_eq!(rights(&state), ["", "", ""], "nothing laid yet");
    ask().invoke_answered(0, false);
    assert!(!ask().get_open());
    assert_eq!(rights(&state), ["", "", ""], "canceled");
    // Active.
    apply(&state, &app, &worker, "Studio");
    ask().invoke_answered(1, false);
    assert_eq!(rights(&state), ["© 2026 A", "", ""]);
    assert_eq!(ask().get_onto(), "ask", "not kept");
    clear(&state);
    // All selected, and kept: no question after.
    apply(&state, &app, &worker, "Studio");
    ask().invoke_answered(2, true);
    assert_eq!(rights(&state), ["© 2026 A"; 3]);
    assert_eq!(ask().get_onto(), "all");
    clear(&state);
    assert!(apply(&state, &app, &worker, "Studio"));
    assert!(!ask().get_open());
    assert_eq!(rights(&state), ["© 2026 A"; 3]);
    clear(&state);
    // The setting put to the active photo, as Settings does.
    ask().set_onto("active".into());
    assert!(apply(&state, &app, &worker, "Studio"));
    assert_eq!(rights(&state), ["© 2026 A", "", ""]);
    assert_eq!(onto_name("anything"), "ask");
}

/// A place field shows the looked-up name, dimmed, where nothing is
/// typed (§946). Typed over or cleared, the row offers Reset, which
/// brings the looked-up name back.
#[test]
fn a_place_row_shows_the_name_looked_up_and_gives_itself_back() {
    use greycard_edit::meta::{Found, Position, Text};
    let app = window(1);
    let (state, _worker) = state_for(&app, folder(1));
    app.invoke_select(0);
    assert!(state.borrow_mut().sidecars[0].meta.set_found(Found {
        of: Position::Camera,
        names: greycard_edit::meta::PlaceNames {
            city: "Lisbon".into(),
            country: "Portugal".into(),
            ..Default::default()
        },
        ..Found::default()
    }));
    let row = |key: &str| {
        crate::panel::words::show_frame_words(&state.borrow(), &app);
        let f = app.get_meta_fields().iter().find(|f| f.key == key).unwrap();
        (f.value.to_string(), f.automatic, f.resettable)
    };
    let meta = || state.borrow().sidecars[0].meta.clone();
    assert_eq!(row("city"), ("Lisbon".into(), true, false));
    assert_eq!(row("state"), (String::new(), false, false), "none found");

    // The looked-up name typed in by hand is the user's.
    app.invoke_meta_field_typed("city".into(), "Lisbon".into());
    app.invoke_meta_field_edited("city".into(), "Lisbon".into());
    assert_eq!(meta().city, "Lisbon");
    assert_eq!(row("city"), ("Lisbon".into(), false, true));

    app.invoke_meta_field_typed("city".into(), "Lisboa".into());
    app.invoke_meta_field_edited("city".into(), "Lisboa".into());
    assert_eq!(meta().city, "Lisboa");
    assert_eq!(row("city"), ("Lisboa".into(), false, true));
    app.invoke_meta_field_reset("city".into());
    assert_eq!(row("city"), ("Lisbon".into(), true, false));

    // Cleared: stays empty until reset.
    app.invoke_meta_field_typed("country".into(), "".into());
    app.invoke_meta_field_edited("country".into(), "".into());
    assert!(meta().place_blank.country);
    assert_eq!(row("country"), (String::new(), false, true));
    app.invoke_meta_field_reset("country".into());
    assert_eq!(row("country"), ("Portugal".into(), true, false));
    assert_eq!(meta().shown(Text::Country), "Portugal");
    // Each reset is its own undo step.
    app.invoke_undo();
    assert!(meta().place_blank.country);
}
