//! The metadata presets in the window (§758, §763): their names in the
//! Photo menu, the frame menu and the METADATA section, one laid on the
//! selection as a rating key is laid (`meta_on_selection`, one undo),
//! and the editor sheet over the store (`greycard_edit::meta_preset`).
//!
//! The sheet's fields are by place, ticked and typed, in [`FIELDS`]'s
//! order; a list (the creators, the keywords) is typed comma-separated.

use std::cell::RefCell;
use std::rc::Rc;

use greycard_edit::meta::{Change, CopyrightStatus, Preset};
use greycard_edit::meta_preset::Store;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::worker::Worker;
use crate::{App, Shared, tr};

/// The sheet's fields, by place.
pub(crate) const FIELDS: usize = 13;

thread_local! {
    /// The store a test puts in place of the user's.
    pub(crate) static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
}

/// The store: a test's, else the user's.
fn store() -> Option<Store> {
    STORE.with(|s| s.borrow().clone()).or_else(Store::user)
}

/// A comma-separated list, each item trimmed and the empty dropped.
fn list(text: &str) -> Vec<String> {
    text.split(',')
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The sheet's ticks and texts from a preset.
pub(crate) fn fields_of(p: &Preset) -> (Vec<bool>, Vec<String>) {
    let s = |o: &Option<String>| o.clone().unwrap_or_default();
    let l = |o: &Option<Vec<String>>| o.as_ref().map(|v| v.join(", ")).unwrap_or_default();
    let ticks = vec![
        p.creator.is_some(),
        p.copyright.is_some(),
        p.status.is_some(),
        p.rights_url.is_some(),
        p.email.is_some(),
        p.website.is_some(),
        p.sublocation.is_some(),
        p.city.is_some(),
        p.state.is_some(),
        p.country.is_some(),
        p.title.is_some(),
        p.caption.is_some(),
        p.keywords.is_some(),
    ];
    let texts = vec![
        l(&p.creator),
        s(&p.copyright),
        p.status.unwrap_or_default().name().to_string(),
        s(&p.rights_url),
        s(&p.email),
        s(&p.website),
        s(&p.sublocation),
        s(&p.city),
        s(&p.state),
        s(&p.country),
        s(&p.title),
        s(&p.caption),
        l(&p.keywords),
    ];
    debug_assert!(ticks.len() == FIELDS && texts.len() == FIELDS);
    (ticks, texts)
}

/// A preset from the sheet's ticks and texts: an unticked field is
/// not the preset's.
pub(crate) fn preset_of(ticks: &[bool], texts: &[String], replace: bool) -> Preset {
    let on = |i: usize| ticks.get(i).copied().unwrap_or(false);
    let text = |i: usize| texts.get(i).cloned().unwrap_or_default();
    let s = |i: usize| on(i).then(|| text(i));
    Preset {
        creator: on(0).then(|| list(&text(0))),
        copyright: s(1),
        status: on(2).then(|| CopyrightStatus::from_name(&text(2)).unwrap_or_default()),
        rights_url: s(3),
        email: s(4),
        website: s(5),
        sublocation: s(6),
        city: s(7),
        state: s(8),
        country: s(9),
        title: s(10),
        caption: s(11),
        keywords: on(12).then(|| list(&text(12))),
        keywords_replace: replace && on(12),
    }
    .settled()
}

/// The names the menus offer, read again from the store.
pub(crate) fn show_names(app: &App) {
    let names: Vec<slint::SharedString> = store()
        .map(|s| s.list())
        .unwrap_or_default()
        .into_iter()
        .map(|n| n.name.into())
        .collect();
    app.global::<crate::MetaPresetState>()
        .set_names(ModelRc::new(VecModel::from(names)));
}

/// The sheet's fields set to `preset`, chosen as `name`.
fn show_fields(app: &App, name: &str, preset: &Preset) {
    let (ticks, texts) = fields_of(preset);
    app.global::<crate::MetaPresetState>()
        .set_chosen(name.into());
    app.global::<crate::MetaPresetState>()
        .set_save_name(name.into());
    app.global::<crate::MetaPresetState>()
        .set_ticks(ModelRc::new(VecModel::from(ticks)));
    let texts: Vec<slint::SharedString> = texts.into_iter().map(Into::into).collect();
    app.global::<crate::MetaPresetState>()
        .set_texts(ModelRc::new(VecModel::from(texts)));
    app.global::<crate::MetaPresetState>()
        .set_replace(preset.keywords_replace);
}

/// The preset the sheet's fields make now.
fn read_fields(app: &App) -> Preset {
    let ticks: Vec<bool> = app
        .global::<crate::MetaPresetState>()
        .get_ticks()
        .iter()
        .collect();
    let texts: Vec<String> = app
        .global::<crate::MetaPresetState>()
        .get_texts()
        .iter()
        .map(|t| t.to_string())
        .collect();
    preset_of(
        &ticks,
        &texts,
        app.global::<crate::MetaPresetState>().get_replace(),
    )
}

/// Preset `name` laid on the selection; false when there is none of
/// that name, or nothing to lay it on.
pub(crate) fn apply(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, name: &str) -> bool {
    let Some(named) = store().and_then(|s| s.get(name)) else {
        app.set_status(tr!("no metadata preset called {name}", name = name).into());
        return false;
    };
    let n = crate::panel::browser::chosen_keys(&state.borrow()).len();
    let ran = crate::panel::browser::meta_on_selection(
        state,
        app,
        worker,
        Change::Preset(Box::new(named.fields)),
    );
    if ran {
        app.set_status(
            tr!(
                "{name} applied to {n} photo" | "{name} applied to {n} photos" % n,
                name = name
            )
            .into(),
        );
    }
    ran
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    show_names(app);
    let ctx = crate::ui_ctx::UiCtx::new(app, state, worker);
    app.global::<crate::MetaPresetState>().on_applied(ctx.on1_w(
        |app, state, worker, name: slint::SharedString| {
            apply(state, &app, worker, &name);
        },
    ));
    app.global::<crate::MetaPresetState>()
        .on_asked(ctx.on(|app, _| {
            show_names(&app);
            let first = store().and_then(|s| s.list().into_iter().next());
            match first {
                Some(n) => show_fields(&app, &n.name, &n.fields),
                None => show_fields(&app, "", &Preset::default()),
            }
            app.global::<crate::MetaPresetState>().set_open(true);
        }));
    app.global::<crate::MetaPresetState>().on_chose(ctx.on1(
        |app, _, name: slint::SharedString| {
            if let Some(n) = store().and_then(|s| s.get(&name)) {
                show_fields(&app, &n.name, &n.fields);
            }
        },
    ));
    app.global::<crate::MetaPresetState>().on_saved(ctx.on1(
        |app, _, name: slint::SharedString| {
            let name = name.trim().to_string();
            let Some(store) = store().filter(|_| !name.is_empty()) else {
                return;
            };
            let preset = read_fields(&app);
            match store.save(&name, &preset) {
                Ok(_) => {
                    show_names(&app);
                    show_fields(&app, &name, &preset);
                    app.set_status(tr!("metadata preset {name} saved", name = name).into());
                }
                Err(e) => {
                    tracing::warn!("metadata preset {name}: {e}");
                    app.set_status(
                        tr!("metadata preset {name} not saved: {e}", name = name, e = e).into(),
                    );
                }
            }
        },
    ));
    app.global::<crate::MetaPresetState>().on_deleted(ctx.on1(
        |app, _, name: slint::SharedString| {
            let Some(store) = store() else {
                return;
            };
            if let Err(e) = store.remove(&name) {
                tracing::warn!("metadata preset {name}: {e}");
            }
            show_names(&app);
            match store.list().into_iter().next() {
                Some(n) => show_fields(&app, &n.name, &n.fields),
                None => show_fields(&app, "", &Preset::default()),
            }
        },
    ));
}

#[cfg(test)]
mod tests;
