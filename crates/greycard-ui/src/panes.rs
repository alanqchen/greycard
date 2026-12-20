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
//!
//! The left pane and the right panel are each workspace's own (§756):
//! `App.swap-folds` hands them over as the workspace changes, and the
//! settings keep all three workspaces' (`show_folds`, `folds`).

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
const TAB_SCOPE: Panes = Panes {
    left: true,
    right: true,
    strip: true,
    top: false,
    modules: false,
    tools: false,
};

/// Scoped Tab / Shift+Tab transition: operates only on parts where
/// `scope` is true, leaving parts outside `scope` unchanged in both
/// `hidden` and `kept`.
pub(crate) fn tab_in_scope(hidden: Panes, kept: Panes, scope: Panes) -> TabPanes {
    let any_showing = (scope.left && !hidden.left)
        || (scope.right && !hidden.right)
        || (scope.strip && !hidden.strip)
        || (scope.top && !hidden.top)
        || (scope.modules && !hidden.modules)
        || (scope.tools && !hidden.tools);
    if any_showing {
        return TabPanes {
            hidden: Panes {
                left: if scope.left { true } else { hidden.left },
                right: if scope.right { true } else { hidden.right },
                strip: if scope.strip { true } else { hidden.strip },
                top: if scope.top { true } else { hidden.top },
                modules: if scope.modules { true } else { hidden.modules },
                tools: if scope.tools { true } else { hidden.tools },
            },
            kept: Panes {
                left: if scope.left {
                    kept.left || !hidden.left
                } else {
                    kept.left
                },
                right: if scope.right {
                    kept.right || !hidden.right
                } else {
                    kept.right
                },
                strip: if scope.strip {
                    kept.strip || !hidden.strip
                } else {
                    kept.strip
                },
                top: if scope.top {
                    kept.top || !hidden.top
                } else {
                    kept.top
                },
                modules: if scope.modules {
                    kept.modules || !hidden.modules
                } else {
                    kept.modules
                },
                tools: if scope.tools {
                    kept.tools || !hidden.tools
                } else {
                    kept.tools
                },
            },
        };
    }
    let any_kept = (scope.left && kept.left)
        || (scope.right && kept.right)
        || (scope.strip && kept.strip)
        || (scope.top && kept.top)
        || (scope.modules && kept.modules)
        || (scope.tools && kept.tools);
    TabPanes {
        hidden: Panes {
            left: if scope.left {
                any_kept && !kept.left
            } else {
                hidden.left
            },
            right: if scope.right {
                any_kept && !kept.right
            } else {
                hidden.right
            },
            strip: if scope.strip {
                any_kept && !kept.strip
            } else {
                hidden.strip
            },
            top: if scope.top {
                any_kept && !kept.top
            } else {
                hidden.top
            },
            modules: if scope.modules {
                any_kept && !kept.modules
            } else {
                hidden.modules
            },
            tools: if scope.tools {
                any_kept && !kept.tools
            } else {
                hidden.tools
            },
        },
        kept: Panes {
            left: if scope.left { false } else { kept.left },
            right: if scope.right { false } else { kept.right },
            strip: if scope.strip { false } else { kept.strip },
            top: if scope.top { false } else { kept.top },
            modules: if scope.modules { false } else { kept.modules },
            tools: if scope.tools { false } else { kept.tools },
        },
    }
}

/// Tab from `hidden`, with `kept` what earlier Tabs put away. Any
/// showing: all away, the showing added to the kept. All away: the
/// kept back, or all three when none is kept; nothing kept after.
pub(crate) fn tab(hidden: Panes, kept: Panes) -> TabPanes {
    tab_in_scope(hidden, kept, TAB_SCOPE)
}

/// The workspaces whose sidebars are kept apart (§756), by
/// `App.workspace`'s names: Library, over its grid, Loupe and Compare
/// alike, Develop, and Export. Map's are Library's. A file's "cull",
/// from when the Loupe had its own, is let be.
const VIEWS: [&str; 3] = ["library", "develop", "export"];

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
        let b = settings.bars.get(view).cloned().unwrap_or_default();
        set_slot(app, view, kept(settings, view), &b);
    }
    app.set_library_right_set(library_right_set(settings));
    let shown = app.get_workspace();
    let [left, right] = kept(settings, &shown);
    let b = settings
        .bars
        .get(shown.as_str())
        .cloned()
        .unwrap_or_default();
    app.set_folds_for(shown);
    app.set_left_hidden(all_away || left);
    app.set_right_hidden(all_away || right);
    app.set_top_hidden(b.top);
    app.set_modules_hidden(b.modules);
    app.set_tools_hidden(b.tools);
    let mut pk = app.get_picture_kept();
    pk.left = b.kept.left;
    pk.right = b.kept.right;
    pk.top = b.kept.top;
    pk.modules = b.kept.modules;
    pk.tools = b.kept.tools;
    app.set_picture_kept(pk);
    if !all_away {
        app.invoke_library_right_default();
    }
}

/// Each workspace's hidden bars (`top`, `modules`, `tools`) and
/// Shift+Tab memory (`kept`) for the settings.
pub(crate) fn bars(app: &App) -> std::collections::BTreeMap<String, crate::settings::Bars> {
    let shown = app.get_folds_for();
    VIEWS
        .iter()
        .filter_map(|w| {
            let b = if *w == shown.as_str() {
                let pk = app.get_picture_kept();
                crate::settings::Bars {
                    top: app.get_top_hidden(),
                    modules: app.get_modules_hidden(),
                    tools: app.get_tools_hidden(),
                    kept: crate::settings::Kept {
                        left: pk.left,
                        right: pk.right,
                        top: pk.top,
                        modules: pk.modules,
                        tools: pk.tools,
                    },
                }
            } else {
                slot_bars(app, w)
            };
            (!b.is_empty()).then(|| (w.to_string(), b))
        })
        .collect()
}

/// Each workspace's sidebars as they stand, for the settings: the one
/// on screen's as shown, or under the lightbox as they were before it.
pub(crate) fn folds(app: &App) -> std::collections::BTreeMap<String, [bool; 2]> {
    let shown = app.get_folds_for();
    VIEWS
        .iter()
        .map(|w| {
            let pair = if *w == shown.as_str() {
                if app.get_lightbox() {
                    [app.get_lightbox_left_was(), app.get_lightbox_right_was()]
                } else {
                    [app.get_left_hidden(), app.get_right_hidden()]
                }
            } else {
                slot(app, w)
            };
            (w.to_string(), pair)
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
    app.set_grid_strip_picture_kept(settings.picture_kept_grid_strip);
    app.set_view_strip_picture_kept(settings.picture_kept_strip);
    let mut pk = app.get_picture_kept();
    pk.strip = if on_grid {
        settings.picture_kept_grid_strip
    } else {
        settings.picture_kept_strip
    };
    app.set_picture_kept(pk);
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

/// Both filmstrip bits of Shift+Tab's memory for saving.
pub(crate) fn picture_kept_strips(app: &App) -> Strips {
    let shown = app.get_picture_kept().strip;
    if app.get_strip_for_grid() {
        Strips {
            grid: shown,
            view: app.get_view_strip_picture_kept(),
        }
    } else {
        Strips {
            grid: app.get_grid_strip_picture_kept(),
            view: shown,
        }
    }
}

fn slot(app: &App, w: &str) -> [bool; 2] {
    let layout = match w {
        "library" => app.get_library_layout(),
        "export" => app.get_export_layout(),
        _ => app.get_develop_layout(),
    };
    [layout.hidden.left, layout.hidden.right]
}

fn slot_bars(app: &App, w: &str) -> crate::settings::Bars {
    let layout = match w {
        "library" => app.get_library_layout(),
        "export" => app.get_export_layout(),
        _ => app.get_develop_layout(),
    };
    crate::settings::Bars {
        top: layout.hidden.top,
        modules: layout.hidden.modules,
        tools: layout.hidden.tools,
        kept: crate::settings::Kept {
            left: layout.picture_kept.left,
            right: layout.picture_kept.right,
            top: layout.picture_kept.top,
            modules: layout.picture_kept.modules,
            tools: layout.picture_kept.tools,
        },
    }
}

fn set_slot(app: &App, w: &str, [left, right]: [bool; 2], b: &crate::settings::Bars) {
    let mut layout = match w {
        "library" => app.get_library_layout(),
        "export" => app.get_export_layout(),
        _ => app.get_develop_layout(),
    };
    layout.hidden.left = left;
    layout.hidden.right = right;
    layout.hidden.top = b.top;
    layout.hidden.modules = b.modules;
    layout.hidden.tools = b.tools;
    layout.picture_kept.left = b.kept.left;
    layout.picture_kept.right = b.kept.right;
    layout.picture_kept.top = b.kept.top;
    layout.picture_kept.modules = b.kept.modules;
    layout.picture_kept.tools = b.kept.tools;
    match w {
        "library" => app.set_library_layout(layout),
        "export" => app.set_export_layout(layout),
        _ => app.set_develop_layout(layout),
    }
}

/// Set Library's saved right-panel fold directly (for harness tests).
#[cfg(test)]
pub(crate) fn set_library_right_away(app: &App, away: bool) {
    let mut layout = app.get_library_layout();
    layout.hidden.right = away;
    app.set_library_layout(layout);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Panes = TAB_SCOPE;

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
        // Start in Develop: hide left panel, then Tab to hide the rest.
        app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&app);
        app.set_left_hidden(true);
        app.set_right_hidden(false);
        crate::testing::press(&app, slint::platform::Key::Tab);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden() && app.get_right_hidden());

        // Switch to Library: distinct fold state (left open, right closed).
        app.invoke_workspace_asked("library".into());
        crate::testing::settle(&app);
        assert!(!app.get_left_hidden());
        assert!(app.get_right_hidden());

        // Switch to Export: hide right panel.
        app.invoke_workspace_asked("export".into());
        crate::testing::settle(&app);
        app.set_right_hidden(true);
        assert!(!app.get_left_hidden());
        assert!(app.get_right_hidden());

        // Back to Develop: Tab brings back only right (the one Develop had open).
        app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&app);
        assert!(app.get_left_hidden() && app.get_right_hidden());
        crate::testing::press(&app, slint::platform::Key::Tab);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden());
        assert!(!app.get_right_hidden());

        // Back to Export: its right fold is still kept.
        app.invoke_workspace_asked("export".into());
        crate::testing::settle(&app);
        assert!(!app.get_left_hidden());
        assert!(app.get_right_hidden());
    }

    #[test]
    fn f5_and_f9_toggle_bars_handles_and_jobs_bar() {
        use i_slint_backend_testing::ElementHandle;
        let app = crate::testing::window(2);
        let shown = |id: &str| ElementHandle::find_by_element_id(&app, id).next().is_some();

        // F5 hides top bar and shows top handle.
        assert!(!app.get_top_hidden());
        assert!(!shown("App::top-handle"));
        crate::testing::press(&app, slint::platform::Key::F5);
        crate::testing::settle(&app);
        assert!(app.get_top_hidden());
        assert!(shown("App::top-handle"));
        assert!(!shown("App::jobs-bar"));

        // Jobs bar appears while running or failed, and disappears when done.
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

        // F9 hides both strips when either is showing, shows both when neither is.
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(app.get_modules_hidden() && app.get_tools_hidden());
        assert!(shown("App::left-handle"));
        assert!(shown("App::right-handle"));

        // Partial strip state: one strip showing -> F9 hides both.
        app.set_tools_hidden(false);
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(app.get_modules_hidden() && app.get_tools_hidden());

        // Neither strip showing -> F9 shows both.
        crate::testing::press(&app, slint::platform::Key::F9);
        crate::testing::settle(&app);
        assert!(!app.get_modules_hidden() && !app.get_tools_hidden());
        assert!(!shown("App::right-handle"));

        // Settings round-trip preserves bars per workspace and omits empty entries.
        app.set_top_hidden(true);
        let saved = bars(&app);
        assert!(
            saved
                .get("develop")
                .is_some_and(|b| b.top && !b.modules && !b.tools)
        );
        assert!(!saved.contains_key("library"));
        let mut settings = crate::settings::Settings::default();
        settings.bars = saved;
        let app2 = crate::testing::window(2);
        show_folds(&app2, &settings, false);
        assert!(app2.get_top_hidden());
        assert!(!app2.get_modules_hidden());
    }

    #[test]
    fn tab_in_scope_exhaustive_and_preserves_out_of_scope_bits() {
        let all_six = Panes {
            left: true,
            right: true,
            strip: true,
            top: true,
            modules: true,
            tools: true,
        };
        let lightbox_scope = Panes {
            left: false,
            right: false,
            strip: false,
            top: true,
            modules: true,
            tools: true,
        };
        let from_bits = |b: u8| Panes {
            left: b & 1 != 0,
            right: b & 2 != 0,
            strip: b & 4 != 0,
            top: b & 8 != 0,
            modules: b & 16 != 0,
            tools: b & 32 != 0,
        };
        for scope in [TAB_SCOPE, all_six.clone(), lightbox_scope.clone()] {
            for b in 0..64u8 {
                let start = from_bits(b);
                let out_kept = Panes {
                    left: !scope.left,
                    right: !scope.right,
                    strip: !scope.strip,
                    top: !scope.top,
                    modules: !scope.modules,
                    tools: !scope.tools,
                };
                let one = tab_in_scope(start.clone(), out_kept.clone(), scope.clone());
                // Out-of-scope bits never change in hidden or kept.
                if !scope.left {
                    assert_eq!(one.hidden.left, start.left);
                    assert_eq!(one.kept.left, out_kept.left);
                }
                if !scope.top {
                    assert_eq!(one.hidden.top, start.top);
                    assert_eq!(one.kept.top, out_kept.top);
                }
                let all_in_scope_hidden = (!scope.left || start.left)
                    && (!scope.right || start.right)
                    && (!scope.strip || start.strip)
                    && (!scope.top || start.top)
                    && (!scope.modules || start.modules)
                    && (!scope.tools || start.tools);
                if all_in_scope_hidden {
                    // Never a dead key: all in-scope parts come back.
                    assert!(!scope.top || !one.hidden.top);
                    assert!(!scope.left || !one.hidden.left);
                } else {
                    // Round-trip restores exact starting state.
                    let two = tab_in_scope(one.hidden, one.kept, scope.clone());
                    assert_eq!(two.hidden, start);
                    assert_eq!(two.kept, out_kept);
                }
            }
        }
    }

    #[test]
    fn shift_tab_toggles_picture_only_and_persists_memory() {
        let app = crate::testing::window(2);
        app.invoke_workspace_asked("develop".into());
        crate::testing::settle(&app);
        // Right-panel-only setup: hide left, strip, top, modules, tools.
        app.set_left_hidden(true);
        app.set_strip_hidden(true);
        app.set_top_hidden(true);
        app.set_modules_hidden(true);
        app.set_tools_hidden(true);
        assert!(!app.invoke_picture_only_active());

        // Shift+Tab hides the right panel too and remembers only right.
        crate::testing::press_shift(&app, slint::platform::Key::Tab);
        crate::testing::settle(&app);
        assert!(app.invoke_picture_only_active());
        assert!(app.get_right_hidden());

        // Persist across restart and press Shift+Tab in a fresh window.
        let mut settings = crate::settings::Settings::default();
        settings.sidebars = folds(&app);
        settings.bars = bars(&app);
        let st = strips(&app);
        settings.hide_strip = st.view;
        settings.hide_grid_strip = st.grid;
        let pk_st = picture_kept_strips(&app);
        settings.picture_kept_strip = pk_st.view;
        settings.picture_kept_grid_strip = pk_st.grid;

        let app2 = crate::testing::window(2);
        show_folds(&app2, &settings, false);
        show_strips(&app2, &settings, false);
        crate::testing::settle(&app2);
        assert!(app2.invoke_picture_only_active());
        crate::testing::press_shift(&app2, slint::platform::Key::Tab);
        crate::testing::settle(&app2);
        // Only the right panel comes back!
        assert!(!app2.get_right_hidden());
        assert!(app2.get_left_hidden());
        assert!(app2.get_top_hidden());
        assert!(app2.get_modules_hidden());
        assert!(app2.get_tools_hidden());
    }
}
