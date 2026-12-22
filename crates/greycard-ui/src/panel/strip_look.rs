//! The filmstrip's look (§1041): even tiles, shaped tiles or pictures
//! fitted side by side, a tile's name line, where a rating shows, and
//! the edit badges, as chosen
//! in the strip bar's menu and in Settings.
//!
//! The choices live in the window's `StripLook`, which draws the cells
//! from them. This reads them for the row's arithmetic
//! ([`strip::Look`]), keeps them in the settings file as they are
//! made, and puts them back at the start. The row is laid out again
//! by the window itself, which tells `strip-sized` of another look as
//! of another height.

use std::rc::Rc;

use slint::ComponentHandle;

use crate::panel::prefs::keep;
use crate::strip::{Ratings, Tiling};
use crate::{App, Shared, StripLook, StripRatings, StripTiling, settings, strip};

/// The window's word for a layout, and the arithmetic's.
fn shown(tiling: Tiling) -> StripTiling {
    match tiling {
        Tiling::Even => StripTiling::Even,
        Tiling::Shaped => StripTiling::Shaped,
        Tiling::Fitted => StripTiling::Fitted,
    }
}

fn read(tiling: StripTiling) -> Tiling {
    match tiling {
        StripTiling::Even => Tiling::Even,
        StripTiling::Shaped => Tiling::Shaped,
        StripTiling::Fitted => Tiling::Fitted,
    }
}

/// The window's word for where a rating shows, and the file's.
fn placed(ratings: Ratings) -> StripRatings {
    match ratings {
        Ratings::Below => StripRatings::Below,
        Ratings::Photo => StripRatings::Photo,
        Ratings::Hidden => StripRatings::Hidden,
    }
}

fn place(ratings: StripRatings) -> Ratings {
    match ratings {
        StripRatings::Below => Ratings::Below,
        StripRatings::Photo => Ratings::Photo,
        StripRatings::Hidden => Ratings::Hidden,
    }
}

/// The look the row is laid out in, as the window has it.
pub(crate) fn look(app: &App) -> strip::Look {
    let look = app.global::<StripLook>();
    strip::Look::new(
        read(look.get_tiling()),
        look.get_names(),
        look.get_ratings() == StripRatings::Below,
    )
    .with_dividers(look.get_dividers())
}

/// The look the last run left, onto the window.
pub(crate) fn show(app: &App, kept: settings::StripLook) {
    let look = app.global::<StripLook>();
    look.set_tiling(shown(kept.layout));
    look.set_names(kept.names);
    look.set_ratings(placed(kept.ratings));
    look.set_marks(kept.marks);
    look.set_dividers(kept.dividers);
}

/// The window's choices, for the settings file: a tile's lines as
/// chosen, whether or not the layout shows them.
fn chosen(app: &App) -> settings::StripLook {
    let look = app.global::<StripLook>();
    settings::StripLook {
        layout: read(look.get_tiling()),
        names: look.get_names(),
        ratings: place(look.get_ratings()),
        marks: look.get_marks(),
        dividers: look.get_dividers(),
    }
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    // A choice in the bar's menu or in Settings: kept as made.
    let (state, app_weak) = (state.clone(), app.as_weak());
    app.global::<StripLook>().on_chosen(move || {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        let look = chosen(&app);
        keep(&state.borrow(), |s| s.strip_look = look);
        tracing::info!("strip look: {look:?}");
    });
}

#[cfg(test)]
mod tests;
