//! The strip bar's middle and right (§1037): the marks of the photos
//! selected, which a click sets on all of them, and the filter's pill,
//! which says in icons what the filter asks.
//!
//! The marks are set by the path the keys and the frame menu take
//! (`menu::menu_change`, `browser::meta_on_selection`), so undo, the
//! history and the sidecars' writes are theirs; which photos a mark
//! goes on is `browser::chosen_frames`, for the group as for the keys.

use std::rc::Rc;

use greycard_edit::meta::{Flag, Label};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::filter::Filter;
use crate::panel::browser::{chosen_frames, meta_on_selection, row_of};
use crate::panel::menu::{menu_change, shared};
use crate::worker::Worker;
use crate::{App, FilterMark, FilterState, Shared, State, StripMarks};

/// How many of the filter's groups the pill shows before it is cut
/// short.
const SHOWN_GROUPS: usize = 3;

fn mark(kind: &str, value: i32) -> FilterMark {
    FilterMark {
        kind: kind.into(),
        value,
    }
}

/// What `filter` asks, as the pill's icons, a group at a time (flags,
/// rating, labels, text, metadata) with a dot between groups and
/// "more" past the third; and how many groups it asks of, which a
/// narrow bar shows instead.
///
/// The flags and the labels are the ones a frame may have and still
/// show: the ticked ones, or every one, less those held out. So the
/// filter that holds the rejects out reads as Pick and Unflagged,
/// which is what it lets through.
pub(crate) fn summary(filter: &Filter) -> (Vec<FilterMark>, i32) {
    let mut groups: Vec<Vec<FilterMark>> = Vec::new();
    let flags: Vec<Flag> = [Flag::Pick, Flag::None, Flag::Reject]
        .into_iter()
        .filter(|f| filter.flags.is_empty() || filter.flags.contains(f))
        .filter(|f| !filter.not_flags.contains(f))
        .collect();
    if !flags.is_empty() && flags.len() < Flag::ALL.len() {
        groups.push(
            flags
                .iter()
                .map(|f| match f {
                    Flag::Pick => mark("pick", 0),
                    Flag::None => mark("unflagged", 0),
                    Flag::Reject => mark("reject", 0),
                })
                .collect(),
        );
    }
    let stars = filter.stars.count();
    if stars > 0 || filter.stars.is_exact() {
        // Five or more is five.
        let exact = filter.stars.is_exact() || stars == greycard_edit::meta::STARS;
        groups.push(vec![mark(
            if exact { "stars-exact" } else { "stars" },
            i32::from(stars),
        )]);
    }
    let labels: Vec<Label> = Label::ALL
        .into_iter()
        .filter(|l| filter.labels.is_empty() || filter.labels.contains(l))
        .filter(|l| !filter.not_labels.contains(l))
        .collect();
    if !labels.is_empty() && labels.len() < Label::ALL.len() {
        groups.push(
            labels
                .iter()
                .map(|l| match l {
                    Label::None => mark("no-label", 0),
                    l => mark("label", l.code()),
                })
                .collect(),
        );
    }
    if !filter.text.trim().is_empty() {
        groups.push(vec![mark("text", 0)]);
    }
    if filter
        .facets
        .iter()
        .chain(filter.not_facets.iter())
        .any(|f| !f.is_empty())
    {
        groups.push(vec![mark("facets", 0)]);
    }
    let criteria = groups.len() as i32;
    let mut marks = Vec::new();
    for (i, group) in groups.iter().take(SHOWN_GROUPS).enumerate() {
        if i > 0 {
            marks.push(mark("dot", 0));
        }
        marks.extend(group.iter().cloned());
    }
    if groups.len() > SHOWN_GROUPS {
        marks.push(mark("more", 0));
    }
    (marks, criteria)
}

/// The pill's summary onto the window, from the filter in force.
pub(crate) fn show_summary(st: &State, app: &App) {
    let (marks, criteria) = summary(&st.views.filter);
    let store = app.global::<FilterState>();
    let now = store.get_summary();
    if now.iter().ne(marks.iter().cloned()) {
        store.set_summary(ModelRc::new(VecModel::from(marks)));
    }
    store.set_criteria(criteria);
}

/// The marks the photos selected share, onto the centre group: each
/// read from the photo's row, which the listing filled and every change
/// to its marks keeps, so a photo whose sidecar is not yet read counts
/// too. -1 where they differ, or none is selected.
pub(crate) fn show_marks(st: &State, app: &App) {
    let model = app.get_thumbs();
    let rows: Vec<crate::Thumb> = chosen_frames(st)
        .into_iter()
        .filter_map(|f| row_of(st, f))
        .filter_map(|r| model.row_data(r))
        .collect();
    let marks = app.global::<StripMarks>();
    marks.set_count(rows.len() as i32);
    marks.set_rating(shared(rows.iter().map(|t| t.rating)));
    marks.set_flag(shared(rows.iter().map(|t| t.flag)));
    marks.set_label(shared(rows.iter().map(|t| t.label)));
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    // A mark from the centre group: on the selection, as the key for
    // it would set it.
    let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
    app.global::<StripMarks>().on_set(move |kind, value| {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        if let Some(change) = menu_change(&kind, value) {
            meta_on_selection(&state, &app, &worker, change);
        }
    });
}

#[cfg(test)]
mod tests;
