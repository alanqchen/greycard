//! The Library filter's Metadata columns and the strip's filter type
//! (§765): which facets the columns show, each column's values with
//! their counts, and what the strip's bar offers. Both set the one
//! filter the rest of the window has; nothing here keeps a filter of
//! its own.

use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::filter::{self, Facet};
use crate::{App, FacetChip, FacetRow, Shared, State, tr};

/// The columns a new window shows, left to right.
pub(crate) const FIRST: [Facet; 4] = [Facet::Date, Facet::Camera, Facet::Lens, Facet::Keyword];

/// The most columns the bar takes.
pub(crate) const MOST: usize = 6;

/// The columns kept in the settings, by facet field: a field this
/// build does not know is passed over, and none known is the first
/// four.
pub(crate) fn columns_from(fields: &[String]) -> Vec<Facet> {
    let mut columns: Vec<Facet> = fields
        .iter()
        .filter_map(|f| Facet::from_field(f))
        .take(MOST)
        .collect();
    if columns.is_empty() {
        columns = FIRST.to_vec();
    }
    columns
}

/// What the strip's bar filters by (§765).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum StripKind {
    #[default]
    Off,
    Flag,
    Stars,
    Label,
    Facet(Facet),
}

impl StripKind {
    /// As the settings keep it: "flag", "stars", "label", a facet's
    /// field, or empty for none.
    pub(crate) fn key(self) -> String {
        match self {
            StripKind::Off => String::new(),
            StripKind::Flag => "flag".into(),
            StripKind::Stars => "stars".into(),
            StripKind::Label => "label".into(),
            StripKind::Facet(f) => f.field().into(),
        }
    }

    pub(crate) fn from_key(key: &str) -> StripKind {
        match key {
            "flag" => StripKind::Flag,
            "stars" => StripKind::Stars,
            "label" => StripKind::Label,
            other => Facet::from_field(other).map_or(StripKind::Off, StripKind::Facet),
        }
    }

    /// The window's word for its kind ("facet" for any facet).
    fn window_kind(self) -> &'static str {
        match self {
            StripKind::Off => "",
            StripKind::Flag => "flag",
            StripKind::Stars => "stars",
            StripKind::Label => "label",
            StripKind::Facet(_) => "facet",
        }
    }

    /// Its name on the strip's type button.
    fn word(self) -> String {
        match self {
            // The strip's filter type: no filter on the strip
            StripKind::Off => tr!("Off"),
            // The strip's filter type
            StripKind::Flag => tr!("Flag"),
            // The strip's filter type
            StripKind::Stars => tr!("Rating"),
            // The strip's filter type
            StripKind::Label => tr!("Label"),
            StripKind::Facet(f) => crate::i18n::text(filter::facet_caption(f)),
        }
    }
}

/// A column's values: All first (its key empty, on while nothing in
/// the column is), then each value with its count, from the facet's
/// row of chips for a facet that has them, or the folder's values for
/// ISO and the focal length, a value on while the range holds it.
pub(crate) fn column(st: &State, facet: Facet, rows: &[FacetRow], total: usize) -> FacetRow {
    let code = filter::facet_slot(facet) as i32;
    let mut chips: Vec<FacetChip> = Vec::new();
    if filter::ranged(facet).is_some() {
        chips.extend(ranged_chips(st, facet));
    } else if let Some(row) = rows.iter().find(|r| r.code == code) {
        chips.extend(row.chips.iter());
    }
    let any = chips.iter().any(|c| c.on || c.out);
    chips.insert(
        0,
        FacetChip {
            // A Metadata column's first row: every value of the column
            text: tr!("All").into(),
            key: SharedString::new(),
            count: total as i32,
            on: !any,
            out: false,
        },
    );
    FacetRow {
        name: crate::i18n::text(filter::facet_caption(facet)).into(),
        code,
        chips: ModelRc::new(VecModel::from(chips)),
    }
}

/// A ranged facet's values as a column lists them, in order, each on
/// while the filter's range on the field holds it.
fn ranged_chips(st: &State, facet: Facet) -> Vec<FacetChip> {
    let Some(field) = filter::ranged(facet) else {
        return Vec::new();
    };
    let values = crate::library::folder_values(st);
    let Some((_, counts)) = values.iter().find(|(f, _)| *f == facet) else {
        return Vec::new();
    };
    let mut sorted: Vec<(f64, &greycard_library::FacetCount)> = counts
        .iter()
        .filter_map(|c| c.value.parse::<f64>().ok().map(|v| (v, c)))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let numbers: Vec<f64> = sorted.iter().map(|(v, _)| *v).collect();
    let (low, high, on) = filter::range_ends(&st.views.filter.text, field, &numbers);
    sorted
        .iter()
        .enumerate()
        .map(|(i, (_, c))| FacetChip {
            text: filter::facet_chip_text(facet, &c.label).into(),
            key: c.value.as_str().into(),
            count: c.count as i32,
            on: on && (low..=high).contains(&i),
            out: false,
        })
        .collect()
}

/// The text after a click on value `key` of a ranged facet's column:
/// that value alone, or with Shift the range stretched to take it in;
/// the value already alone, a plain click takes the range off.
pub(crate) fn ranged_click(st: &State, facet: Facet, key: &str, shift: bool) -> String {
    let text = &st.views.filter.text;
    let chips = ranged_chips(st, facet);
    let Some(at) = chips.iter().position(|c| c.key == key) else {
        return text.clone();
    };
    let on: Vec<usize> = (chips.iter().enumerate())
        .filter(|(_, c)| c.on)
        .map(|(i, _)| i)
        .collect();
    if shift && let (Some(&first), Some(&last)) = (on.first(), on.last()) {
        let (low, high) = (first.min(at), last.max(at));
        return filter::with_span(text, facet, &chips[low].key, &chips[high].key);
    }
    if on == [at] {
        return filter::without_range(text, facet);
    }
    filter::with_span(text, facet, key, key)
}

/// Whether the filter asks anything of the Attribute section's parts:
/// the stars, a flag, a label or the kind.
fn attribute_in_force(f: &filter::Filter) -> bool {
    f.stars.count() > 0
        || !f.flags.is_empty()
        || !f.not_flags.is_empty()
        || !f.labels.is_empty()
        || !f.not_labels.is_empty()
        || !f.chosen(Facet::Kind).is_empty()
        || !f.held_out(Facet::Kind).is_empty()
}

/// Whether it asks anything of a facet the Metadata columns hold: any
/// facet but the kind, or a range typed or set.
fn metadata_in_force(st: &State) -> bool {
    let f = &st.views.filter;
    let facets = Facet::ALL
        .iter()
        .filter(|x| **x != Facet::Kind)
        .any(|x| !f.chosen(*x).is_empty() || !f.held_out(*x).is_empty());
    facets
        || filter::RANGED
            .iter()
            .any(|(_, field)| filter::range_ends(&f.text, *field, &[]).2)
}

/// Everything here on the window: the columns' rows, the facets a
/// column's menu offers, the kind's chips for Attribute, which
/// sections ask something, and the strip's type and its values.
pub(crate) fn show(st: &State, app: &App, rows: &[FacetRow], total: usize) {
    let columns: Vec<FacetRow> = (st.views.filter_columns.iter())
        .map(|f| column(st, *f, rows, total))
        .collect();
    keep(
        app.get_filter_columns(),
        |m| app.set_filter_columns(m),
        columns,
    );
    if app.get_filter_facet_kinds().row_count() == 0 {
        let kinds: Vec<FacetRow> = Facet::ALL
            .iter()
            .map(|f| FacetRow {
                name: crate::i18n::text(filter::facet_caption(*f)).into(),
                code: filter::facet_slot(*f) as i32,
                chips: ModelRc::default(),
            })
            .collect();
        app.set_filter_facet_kinds(ModelRc::new(VecModel::from(kinds)));
    }
    let kind_code = filter::facet_slot(Facet::Kind) as i32;
    let kind = (rows.iter().find(|r| r.code == kind_code).cloned()).unwrap_or(FacetRow {
        name: crate::i18n::text(filter::facet_caption(Facet::Kind)).into(),
        code: kind_code,
        chips: ModelRc::default(),
    });
    app.set_filter_kind_row(kind);
    app.set_filter_text_in_force(!st.views.filter.text.trim().is_empty());
    app.set_filter_attribute_in_force(attribute_in_force(&st.views.filter));
    app.set_filter_metadata_in_force(metadata_in_force(st));
    let strip = st.views.strip_filter;
    app.set_strip_filter_kind(strip.window_kind().into());
    app.set_strip_filter_word(strip.word().into());
    let row = match strip {
        StripKind::Facet(f) => column(st, f, rows, total),
        _ => FacetRow::default(),
    };
    let chips: Vec<FacetChip> = row.chips.iter().collect();
    let chosen: Vec<&FacetChip> = chips.iter().filter(|c| c.on && !c.key.is_empty()).collect();
    app.set_strip_filter_values(
        match chosen.len() {
            // The strip's facet filter: nothing in it chosen
            0 => tr!("All"),
            1 => chosen[0].text.to_string(),
            // The strip's facet filter: how many of its values are on
            n => tr!("{n} chosen", n = n),
        }
        .into(),
    );
    app.set_strip_filter_code(row.code);
    keep(
        app.get_strip_filter_chips(),
        |m| app.set_strip_filter_chips(m),
        chips,
    );
}

/// `rows` into the window's list `now` in place where it is one this
/// put there, so a column scrolled down stays where it was as a pass
/// over the folder counts again.
fn keep<T: Clone + PartialEq + 'static>(
    now: ModelRc<T>,
    set: impl FnOnce(ModelRc<T>),
    rows: Vec<T>,
) {
    match now.as_any().downcast_ref::<VecModel<T>>() {
        Some(model) if model.row_count() == rows.len() => {
            for (i, row) in rows.into_iter().enumerate() {
                if model.row_data(i).as_ref() != Some(&row) {
                    model.set_row_data(i, row);
                }
            }
        }
        _ => set(ModelRc::new(VecModel::from(rows))),
    }
}

/// The columns kept as they now are.
fn keep_columns(st: &State) {
    let fields: Vec<String> = (st.views.filter_columns.iter())
        .map(|f| f.field().to_string())
        .collect();
    let fields = if st.views.filter_columns == FIRST {
        Vec::new()
    } else {
        fields
    };
    crate::panel::prefs::keep(st, |s| s.filter_columns = fields);
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    {
        let (state, weak) = (state.clone(), app.as_weak());
        app.on_filter_column_chosen(move |place, code| {
            let Some(app) = weak.upgrade() else { return };
            let Some(&facet) = Facet::ALL.get(code.max(0) as usize) else {
                return;
            };
            {
                let mut st = state.borrow_mut();
                let Some(slot) = st.views.filter_columns.get_mut(place.max(0) as usize) else {
                    return;
                };
                *slot = facet;
                keep_columns(&st);
            }
            crate::panel::cull::show_filter(&state.borrow(), &app);
        });
    }
    {
        let (state, weak) = (state.clone(), app.as_weak());
        app.on_filter_column_removed(move |place| {
            let Some(app) = weak.upgrade() else { return };
            {
                let mut st = state.borrow_mut();
                let place = place.max(0) as usize;
                if st.views.filter_columns.len() <= 1 || place >= st.views.filter_columns.len() {
                    return;
                }
                st.views.filter_columns.remove(place);
                keep_columns(&st);
            }
            crate::panel::cull::show_filter(&state.borrow(), &app);
        });
    }
    {
        let (state, weak) = (state.clone(), app.as_weak());
        app.on_filter_column_added(move || {
            let Some(app) = weak.upgrade() else { return };
            {
                let mut st = state.borrow_mut();
                if st.views.filter_columns.len() >= MOST {
                    return;
                }
                // The first facet no column shows yet, else the first.
                let next = (Facet::ALL.iter().copied())
                    .find(|f| !st.views.filter_columns.contains(f))
                    .unwrap_or(Facet::ALL[0]);
                st.views.filter_columns.push(next);
                keep_columns(&st);
            }
            crate::panel::cull::show_filter(&state.borrow(), &app);
        });
    }
    // A column's value, or the strip's: a chip facet's ticked or held
    // out as its chip was, a range's picked; All, the column's facet
    // cleared.
    {
        let (state, weak) = (state.clone(), app.as_weak());
        app.on_filter_value_clicked(move |code, key, ctrl, shift| {
            let Some(app) = weak.upgrade() else { return };
            let Some(&facet) = Facet::ALL.get(code.max(0) as usize) else {
                return;
            };
            if filter::ranged(facet).is_some() {
                let text = {
                    let st = state.borrow();
                    if key.is_empty() {
                        filter::without_range(&st.views.filter.text, facet)
                    } else {
                        ranged_click(&st, facet, &key, shift)
                    }
                };
                crate::panel::cull::set_filter_text(&state, &app, text, true);
                return;
            }
            {
                let filter = &mut state.borrow_mut().views.filter;
                if key.is_empty() {
                    filter::clear_part(filter, "facet", code.max(0) as usize);
                } else if ctrl {
                    filter.exclude_facet(facet, &key);
                } else {
                    filter.toggle_facet(facet, &key);
                }
            }
            crate::panel::cull::apply_filter(&state, &app);
        });
    }
    {
        let (state, weak) = (state.clone(), app.as_weak());
        app.on_strip_filter_chosen(move |kind, code| {
            let Some(app) = weak.upgrade() else { return };
            let chosen = match kind.as_str() {
                "facet" => Facet::ALL
                    .get(code.max(0) as usize)
                    .map_or(StripKind::Off, |f| StripKind::Facet(*f)),
                other => StripKind::from_key(other),
            };
            {
                let mut st = state.borrow_mut();
                st.views.strip_filter = chosen;
                let key = chosen.key();
                crate::panel::prefs::keep(&st, |s| s.strip_filter = key);
            }
            crate::panel::cull::show_filter(&state.borrow(), &app);
        });
    }
}

#[cfg(test)]
mod tests;
