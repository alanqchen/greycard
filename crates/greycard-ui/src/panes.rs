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

const NONE: Panes = Panes {
    left: false,
    right: false,
    strip: false,
};
const ALL: Panes = Panes {
    left: true,
    right: true,
    strip: true,
};

/// Tab from `hidden`, with `kept` what earlier Tabs put away. Any
/// showing: all away, the showing added to the kept. All away: the
/// kept back, or all three when none is kept; nothing kept after.
pub(crate) fn tab(hidden: Panes, kept: Panes) -> TabPanes {
    if !(hidden.left && hidden.right && hidden.strip) {
        return TabPanes {
            hidden: ALL,
            kept: Panes {
                left: kept.left || !hidden.left,
                right: kept.right || !hidden.right,
                strip: kept.strip || !hidden.strip,
            },
        };
    }
    let back = if kept == NONE { ALL } else { kept };
    TabPanes {
        hidden: Panes {
            left: !back.left,
            right: !back.right,
            strip: !back.strip,
        },
        kept: NONE,
    }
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

/// Apply saved per-view sidebar folds to the window. When `all_away`
/// (`--hide-panels`) is set, hide the active view's sidebars for this
/// run only.
pub(crate) fn show_folds(app: &App, settings: &crate::settings::Settings, all_away: bool) {
    for view in VIEWS {
        set_slot(app, view, kept(settings, view));
    }
    app.set_library_right_set(library_right_set(settings));
    let shown = app.get_workspace();
    let [left, right] = kept(settings, &shown);
    app.set_folds_for(shown);
    app.set_left_hidden(all_away || left);
    app.set_right_hidden(all_away || right);
    if !all_away {
        app.invoke_library_right_default();
    }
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

fn slot(app: &App, w: &str) -> [bool; 2] {
    let layout = match w {
        "library" => app.get_library_layout(),
        "export" => app.get_export_layout(),
        _ => app.get_develop_layout(),
    };
    [layout.hidden.left, layout.hidden.right]
}

fn set_slot(app: &App, w: &str, [left, right]: [bool; 2]) {
    let mut layout = match w {
        "library" => app.get_library_layout(),
        "export" => app.get_export_layout(),
        _ => app.get_develop_layout(),
    };
    layout.hidden.left = left;
    layout.hidden.right = right;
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

    fn p(left: bool, right: bool, strip: bool) -> Panes {
        Panes { left, right, strip }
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
}
