//! Tab over the loupe: the two side panes and the strip put away and
//! brought back. Tab puts away what is showing and brings back all it
//! put away, so a pane the user put away by hand stays away.
//!
//! The memory lives on `App` (`tab-kept`). A pane shown or put away
//! by hand (F6, F7, F8, its button) leaves it, so a later Tab never
//! undoes the hand; a pane shown by hand and still showing at the next
//! Tab joins it again. In Library's grid Tab puts away the grid's own
//! strip with the sidebars; in the lightbox grid Tab is the left
//! pane's alone and counts as a hand. The lightbox keeps the
//! memory with the panes it puts back. It is never saved: a session
//! opened with all three away has none, and Tab brings all three back.

use crate::{App, Panes, TabPanes};

#[cfg(test)]
const NONE: Panes = Panes {
    left: false,
    right: false,
    strip: false,
    top: false,
    modules: false,
    tools: false,
};
const ALL: Panes = Panes {
    left: true,
    right: true,
    strip: true,
    top: false,
    modules: false,
    tools: false,
};

/// Tab from `hidden`, with `kept` what earlier Tabs put away. Any
/// showing: all away, the showing added to the kept. All away: the
/// kept back, or all three when none is kept; nothing kept after.
pub(crate) fn tab(hidden: Panes, kept: Panes) -> TabPanes {
    if !(hidden.left && hidden.right && hidden.strip) {
        return TabPanes {
            hidden: Panes {
                left: true,
                right: true,
                strip: true,
                ..hidden
            },
            kept: Panes {
                left: kept.left || !hidden.left,
                right: kept.right || !hidden.right,
                strip: kept.strip || !hidden.strip,
                ..kept
            },
        };
    }
    let back = if !kept.left && !kept.right && !kept.strip {
        ALL
    } else {
        kept.clone()
    };
    TabPanes {
        hidden: Panes {
            left: !back.left,
            right: !back.right,
            strip: !back.strip,
            ..hidden
        },
        kept: Panes {
            left: false,
            right: false,
            strip: false,
            ..kept
        },
    }
}

/// Workspaces that persist sidebar fold state independently
/// (`App.workspace`): Library, over its grid, Loupe and Compare alike,
/// and Develop. A file's "cull", from when the Loupe had its own, is
/// let be.
const VIEWS: [&str; 2] = ["library", "develop"];

/// Saved `[left, right]` fold state for `view`, falling back to legacy
/// `hide_left`/`hide_right` when migrating an older settings file (with
/// Library's Info sidebar starting closed so the grid keeps its width).
fn kept(settings: &crate::settings::Settings, view: &str) -> [bool; 2] {
    if let Some(pair) = settings.sidebars.get(view) {
        return *pair;
    }
    let right = view == "library" || settings.hide_right;
    [settings.hide_left, right]
}

/// Whether Library's right panel has been opened or closed yet, by its
/// first-time default or by hand. A file from before the key says so
/// by a saved Library fold.
pub(crate) fn library_right_set(settings: &crate::settings::Settings) -> bool {
    settings
        .library_right_set
        .unwrap_or_else(|| settings.sidebars.contains_key("library"))
}

/// Apply saved per-view sidebar folds and bar visibility to the window.
/// When `all_away` (`--hide-panels`) is set, hide the active view's
/// sidebars for this run only (leaving the top bar and strips alone).
pub(crate) fn show_folds(app: &App, settings: &crate::settings::Settings, all_away: bool) {
    for view in VIEWS {
        let bars = settings.bars.get(view).cloned().unwrap_or_default();
        set_slot(app, view, kept(settings, view), &bars);
    }
    app.set_library_right_set(library_right_set(settings));
    let shown = app.get_workspace();
    let [left, right] = kept(settings, &shown);
    let bars = settings
        .bars
        .get(shown.as_str())
        .cloned()
        .unwrap_or_default();
    app.set_folds_for(shown);
    app.set_left_hidden(all_away || left);
    app.set_right_hidden(all_away || right);
    app.set_top_hidden(bars.top);
    app.set_modules_hidden(bars.modules);
    app.set_tools_hidden(bars.tools);
    if !all_away {
        app.invoke_library_right_default();
    }
}

/// Each workspace's hidden bars (`top`, `modules`, `tools`) for the
/// settings, the one on screen's as shown. A workspace with none
/// hidden is left out.
pub(crate) fn bars(app: &App) -> std::collections::BTreeMap<String, crate::settings::Bars> {
    let shown = app.get_folds_for();
    VIEWS
        .iter()
        .filter_map(|view| {
            let bars = if *view == shown.as_str() {
                crate::settings::Bars {
                    top: app.get_top_hidden(),
                    modules: app.get_modules_hidden(),
                    tools: app.get_tools_hidden(),
                }
            } else {
                slot_bars(app, view)
            };
            (!bars.is_empty()).then(|| (view.to_string(), bars))
        })
        .collect()
}

/// Read all views' `[left, right]` fold state for saving, using the
/// pre-lightbox values for the active view if the lightbox is open.
pub(crate) fn folds(app: &App) -> std::collections::BTreeMap<String, [bool; 2]> {
    let shown = app.get_folds_for();
    VIEWS
        .iter()
        .map(|view| {
            let pair = if *view == shown.as_str() {
                if app.get_lightbox() {
                    [app.get_lightbox_left_was(), app.get_lightbox_right_was()]
                } else {
                    [app.get_left_hidden(), app.get_right_hidden()]
                }
            } else {
                slot(app, view)
            };
            (view.to_string(), pair)
        })
        .collect()
}

/// The strip put away or not, over Library's grid and over one
/// picture (the Loupe, Compare, and Develop), each kept apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Strips {
    pub grid: bool,
    pub view: bool,
}

/// Set both strips from the settings, the one on screen by whether the
/// grid is open; `all_away` (`--hide-panels`) puts the one on screen
/// away for this run only.
pub(crate) fn show_strips(app: &App, settings: &crate::settings::Settings, all_away: bool) {
    let on_grid = app.get_grid_open();
    app.set_grid_strip_away(settings.hide_grid_strip);
    app.set_view_strip_away(settings.hide_strip);
    app.set_strip_for_grid(on_grid);
    let shown = if on_grid {
        settings.hide_grid_strip
    } else {
        settings.hide_strip
    };
    app.set_strip_hidden(all_away || shown);
}

/// Both strips for saving, the one on screen as it was before the
/// lightbox if the lightbox is open.
pub(crate) fn strips(app: &App) -> Strips {
    let shown = if app.get_lightbox() {
        app.get_lightbox_strip_was()
    } else {
        app.get_strip_hidden()
    };
    if app.get_strip_for_grid() {
        Strips {
            grid: shown,
            view: app.get_view_strip_away(),
        }
    } else {
        Strips {
            grid: app.get_grid_strip_away(),
            view: shown,
        }
    }
}

fn layout(app: &App, view: &str) -> crate::WorkspaceLayout {
    match view {
        "library" => app.get_library_layout(),
        _ => app.get_develop_layout(),
    }
}

fn set_layout(app: &App, view: &str, layout: crate::WorkspaceLayout) {
    match view {
        "library" => app.set_library_layout(layout),
        _ => app.set_develop_layout(layout),
    }
}

fn slot(app: &App, view: &str) -> [bool; 2] {
    let layout = layout(app, view);
    [layout.hidden.left, layout.hidden.right]
}

fn slot_bars(app: &App, view: &str) -> crate::settings::Bars {
    let layout = layout(app, view);
    crate::settings::Bars {
        top: layout.hidden.top,
        modules: layout.hidden.modules,
        tools: layout.hidden.tools,
    }
}

fn set_slot(app: &App, view: &str, [left, right]: [bool; 2], bars: &crate::settings::Bars) {
    let mut layout = layout(app, view);
    layout.hidden.left = left;
    layout.hidden.right = right;
    layout.hidden.top = bars.top;
    layout.hidden.modules = bars.modules;
    layout.hidden.tools = bars.tools;
    set_layout(app, view, layout);
}

/// Library's saved right panel, put away or not, for the tests that
/// start with it a given way.
#[cfg(test)]
pub(crate) fn set_library_right_away(app: &App, away: bool) {
    let mut layout = app.get_library_layout();
    layout.hidden.right = away;
    app.set_library_layout(layout);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(left: bool, right: bool, strip: bool) -> Panes {
        Panes {
            left,
            right,
            strip,
            top: false,
            modules: false,
            tools: false,
        }
    }

    #[test]
    fn tab_brings_back_what_it_put_away() {
        // Every mix of three: Tab twice is where it started, all
        // three away excepted, which Tab twice leaves all showing.
        for bits in 0..8u8 {
            let start = p(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let one = tab(start.clone(), NONE);
            if start == ALL {
                assert_eq!(one.hidden, NONE, "all away, nothing kept: all back");
                assert_eq!(one.kept, NONE);
                continue;
            }
            assert_eq!(one.hidden, ALL, "{start:?}: all away");
            let two = tab(one.hidden, one.kept);
            assert_eq!(two.hidden, start, "{start:?}: back as it was");
            assert_eq!(two.kept, NONE);
        }
    }

    #[test]
    fn a_hide_adds_to_the_kept_and_a_show_is_never_none() {
        for h in 0..8u8 {
            for k in 0..8u8 {
                let hidden = p(h & 1 != 0, h & 2 != 0, h & 4 != 0);
                let kept = p(k & 1 != 0, k & 2 != 0, k & 4 != 0);
                let step = tab(hidden.clone(), kept.clone());
                if hidden == ALL {
                    assert_ne!(step.hidden, ALL, "{kept:?}: never a dead key");
                    assert_eq!(step.kept, NONE);
                } else {
                    assert_eq!(step.hidden, ALL);
                    let want = p(
                        kept.left || !hidden.left,
                        kept.right || !hidden.right,
                        kept.strip || !hidden.strip,
                    );
                    assert_eq!(step.kept, want, "{hidden:?} {kept:?}");
                }
            }
        }
        // Two put away by Tab, the third showing by hand: all three.
        let step = tab(p(true, false, true), p(true, false, true));
        assert_eq!(step.kept, ALL);
    }

    #[test]
    fn a_kept_set_is_what_comes_back() {
        let back = tab(ALL, p(false, false, true));
        assert_eq!(back.hidden, p(true, true, false));
        assert_eq!(back.kept, NONE);
    }

    #[test]
    fn workspace_round_trip_keeps_folds_and_tab_memory() {
        let app = crate::testing::window(2);
        // Develop: the left panel put away by hand, then Tab puts the
        // right one away too and keeps it.
        app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&app);
        app.set_left_hidden(true);
        app.set_right_hidden(false);
        crate::testing::press(&app, slint::platform::Key::Tab);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden() && app.get_right_hidden());

        // Library: its own panels, the right one closed by hand.
        app.invoke_workspace_asked("library".into());
        crate::testing::settle(&app);
        app.set_left_hidden(false);
        app.set_right_hidden(true);
        crate::testing::settle(&app);

        // Back to Develop: Tab brings back only the right panel, the
        // one Develop had showing.
        app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&app);
        assert!(app.get_left_hidden() && app.get_right_hidden());
        crate::testing::press(&app, slint::platform::Key::Tab);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden());
        assert!(!app.get_right_hidden());

        // Back to Library: its panels as they were left.
        app.invoke_workspace_asked("library".into());
        crate::testing::settle(&app);
        assert!(!app.get_left_hidden());
        assert!(app.get_right_hidden());
    }

    #[test]
    fn f5_and_f9_toggle_bars_handles_and_jobs_bar() {
        use i_slint_backend_testing::ElementHandle;
        let app = crate::testing::window(2);
        let shown = |id: &str| ElementHandle::find_by_element_id(&app, id).next().is_some();

        // F5 hides the top bar and shows its handle.
        assert!(!app.get_top_hidden());
        assert!(!shown("App::top-handle"));
        crate::testing::press(&app, slint::platform::Key::F5);
        crate::testing::settle(&app);
        assert!(app.get_top_hidden());
        assert!(shown("App::top-handle"));
        assert!(!shown("App::jobs-bar"));

        // The jobs bar shows while work runs or has failed, and goes
        // once it is done.
        app.set_jobs_running(1);
        app.set_jobs_share(0.5);
        crate::testing::settle(&app);
        assert!(shown("App::jobs-bar"));
        app.set_jobs_running(0);
        app.set_jobs_failed(true);
        crate::testing::settle(&app);
        assert!(shown("App::jobs-bar"));
        app.set_jobs_failed(false);
        crate::testing::settle(&app);
        assert!(!shown("App::jobs-bar"));

        // F9 hides both strips when either shows, and shows both when
        // neither does.
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(app.get_modules_hidden() && app.get_tools_hidden());
        assert!(shown("App::left-handle"));
        assert!(shown("App::right-handle"));
        app.set_tools_hidden(false);
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(app.get_modules_hidden() && app.get_tools_hidden());
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(!app.get_modules_hidden() && !app.get_tools_hidden());
        assert!(!shown("App::right-handle"));

        // The settings keep each workspace's bars and leave out a
        // workspace with none hidden.
        app.set_top_hidden(true);
        let saved = bars(&app);
        assert!(
            saved
                .get("develop")
                .is_some_and(|b| b.top && !b.modules && !b.tools)
        );
        assert!(!saved.contains_key("library"));
        let settings = crate::settings::Settings {
            bars: saved,
            ..Default::default()
        };
        let again = crate::testing::window(2);
        show_folds(&again, &settings, false);
        assert!(again.get_top_hidden());
        assert!(!again.get_modules_hidden());
    }
}
