//! The top bar's Export menu (§948): its rows as it opens, and the
//! exports its rows start.
//!
//! Export... and Export with the last settings are the window's own
//! commands, run in `app.slint` as their keys run them. A quick export
//! or a preset is exported from here with a sheet of its own
//! (`deliver::With::Menu`), so the Export dialog's choices stay as
//! they are. One that names no subfolder asks for the folder first.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::panel::browser::chosen_frames;
use crate::panel::deliver::{self, With};
use crate::sheet::{self, Sheet};
use crate::worker::Worker;
use crate::{App, ExportMenuRow, STATE, Shared, State, WORKER, chooser, export_menu, settings, tr};

/// The quick exports by the ids their rows carry.
const SMALL: &str = "small";
const FULL: &str = "full";

/// A folder's last part, as the export queue's headings show one.
fn leaf(folder: &Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string())
}

/// The presets last exported with, from the settings file: none from
/// a snapshot or a batch run, which have no file.
fn recent(st: &State) -> Vec<String> {
    st.window
        .settings_file
        .as_deref()
        .map(|path| settings::Settings::load_from(path).export_recent_presets)
        .unwrap_or_default()
}

/// A preset's or a quick export's row.
fn row(id: &str, name: &str, sheet: &Sheet) -> ExportMenuRow {
    ExportMenuRow {
        id: id.into(),
        name: name.into(),
        detail: export_menu::line(sheet).into(),
        place: export_menu::beside(sheet).unwrap_or_default().into(),
    }
}

/// The second line of Export with the last settings, from the dialog
/// as it stands: the preset's name when one is in use and unedited,
/// else the format and size, and the place Ctrl+E writes to.
pub(crate) fn last_line(st: &State, app: &App) -> (String, String) {
    let sheet = deliver::read_sheet(app);
    let detail =
        deliver::preset_in_use(app).unwrap_or_else(|| export_menu::format_and_size(&sheet));
    let place = export_menu::beside(&sheet).unwrap_or_else(|| {
        st.current
            .and_then(|c| st.path_at(c))
            .map(|raw| leaf(&deliver::sheet_folder(st, raw)))
            .unwrap_or_default()
    });
    (detail, place)
}

/// The menu's rows, read as it opens: whether Ctrl+E exports yet and
/// what it would write, the two quick exports, and the presets.
pub(crate) fn show(st: &State, app: &App) {
    let mac = cfg!(target_os = "macos");
    let key = |chord: &str| crate::keys::platform(&crate::keys::bound_now(chord), mac);
    app.set_export_menu_dialog_key(key("Ctrl+Shift+E").into());
    app.set_export_menu_last_key(key("Ctrl+E").into());
    let before = deliver::exported_before(st);
    app.set_export_menu_last(before);
    let (detail, place) = if before {
        last_line(st, app)
    } else {
        Default::default()
    };
    app.set_export_menu_last_detail(detail.into());
    app.set_export_menu_last_place(place.into());
    app.set_export_menu_quick(ModelRc::new(VecModel::from(vec![
        // The Export menu: a JPEG with a long edge of 2048
        row(SMALL, &tr!("Small JPEG"), &export_menu::small()),
        // The Export menu: a JPEG at the picture's own size
        row(FULL, &tr!("Full-size JPEG"), &export_menu::full()),
    ])));
    let (first, more) = export_menu::listed(&st.work.export_presets, &recent(st));
    let rows = |list: Vec<&sheet::ExportPreset>| {
        let rows: Vec<ExportMenuRow> = list
            .iter()
            .map(|p| row(&p.name, &p.name, &p.sheet))
            .collect();
        ModelRc::new(VecModel::from(rows))
    };
    app.set_export_menu_presets(rows(first));
    app.set_export_menu_more(rows(more));
}

/// A row picked: a quick export by its id, or the preset `id` names.
/// With a subfolder on its sheet the selection is exported at once,
/// next to each original. Else the folder is asked for, opening where
/// the dialog's chooser would, and the selection exported into the
/// one picked, which is the folder exports go to from then on. A
/// cancel exports nothing.
fn picked(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, id: &str, preset: bool) {
    let (sheet, name, start, pressed, paths) = {
        let st = state.borrow();
        // One set at a time, and one folder asked about for it.
        if st.work.exporting.is_some() || st.work.export_choosing {
            return;
        }
        let (sheet, name) = if preset {
            let Some(p) = sheet::find(&st.work.export_presets, id) else {
                return;
            };
            (p.sheet.clone(), Some(p.name.clone()))
        } else {
            match id {
                SMALL => (export_menu::small(), None),
                FULL => (export_menu::full(), None),
                _ => return,
            }
        };
        // The set as it is at the pick, from the frame on screen then,
        // whatever is on screen once the folder is chosen.
        let Some(c) = st.current else {
            return;
        };
        let (Some(pressed), Some(raw)) = (st.key_of(c), st.path_at(c)) else {
            return;
        };
        let paths: Vec<crate::versions::Key> = chosen_frames(&st)
            .into_iter()
            .filter_map(|c| st.key_of(c))
            .collect();
        (sheet, name, deliver::sheet_folder(&st, raw), pressed, paths)
    };
    // What the sheet cannot be exported with is said before a folder
    // is asked for.
    if let Some(why) = deliver::sheet_problem(&sheet) {
        let with = With::Menu {
            sheet: Box::new(sheet),
            preset: name,
            folder: None,
        };
        deliver::refuse(state, app, &with, &why);
        return;
    }
    let beside = sheet.subfolder().ok().flatten().is_some();
    let go = move |state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, folder: Option<PathBuf>| {
        let with = With::Menu {
            sheet: Box::new(sheet),
            preset: name,
            folder,
        };
        crate::rows::request(
            state,
            app,
            worker,
            paths,
            crate::rows::Scope::Line,
            crate::rows::Request::Export,
            Box::new(move |state, app, _, at| {
                let frames: Vec<usize> = at.into_iter().flatten().collect();
                deliver::export_frames_with(state, app, &pressed, &frames, with);
            }),
        );
    };
    if beside {
        go(state, app, worker, None);
        return;
    }
    // An export still waiting on a look at its folder is overtaken, as
    // the dialog's Choose overtakes it.
    let overtaken = {
        let mut st = state.borrow_mut();
        st.work.export_checks += 1;
        st.work.export_choosing = true;
        st.work.export_looking.take()
    };
    deliver::say_on_the_way(
        &mut state.borrow_mut(),
        app,
        tr!("choosing the folder exports go to..."),
    );
    deliver::ask_folder(app, start, move |app, chosen| {
        let (Some(state), Some(worker)) = (
            STATE.with(|s| s.borrow().clone()),
            WORKER.with(|w| w.borrow().clone()),
        ) else {
            return;
        };
        state.borrow_mut().work.export_choosing = false;
        if let Some(waiting) = &overtaken {
            tracing::info!(
                "the export waiting on {} was not started",
                waiting.display()
            );
        }
        match chosen {
            Ok(Some(folder)) => {
                deliver::remember_export_last_folder(&mut state.borrow_mut(), app, &folder);
                go(&state, app, &worker, Some(folder));
            }
            Ok(None) => {
                let mut st = state.borrow_mut();
                crate::panel::plate::say_done(&mut st, app, tr!("export canceled"));
            }
            Err(e) => {
                tracing::warn!("folder chooser: {e:#}");
                app.set_status(chooser::chooser_failed(&e).into());
            }
        }
    });
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_export_menu_opening(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            // Asked for from inside a borrow: the rows stay as they were.
            if let Ok(st) = state.try_borrow() {
                show(&st, &app);
            }
        });
    }
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_export_menu_picked(move |id, preset| {
            if let Some(app) = app_weak.upgrade() {
                picked(&state, &app, &worker, &id, preset);
            }
        });
    }
}

#[cfg(test)]
mod tests;
