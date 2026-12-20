//! The panes' sizes, kept between runs: the left pane's and the
//! develop panel's widths and the strip's pictures' height, as their
//! edges were last dragged. The drag and the ranges are the window's
//! (`left-size`, `right-size`, and `strip-size` in app.slint); this
//! only reads them out for the settings file and puts them back at the
//! start.

use crate::settings::Settings;
use crate::{App, Theme};
use slint::ComponentHandle;

/// The left pane's width the window starts at, and a double-click on
/// its edge goes back to: the theme's (§1000), the one place it is set.
pub(crate) fn left_default(app: &App) -> f32 {
    app.global::<Theme>().get_left_pane()
}

/// The develop panel's.
pub(crate) fn right_default(app: &App) -> f32 {
    app.global::<Theme>().get_right_pane()
}

/// The defaults the tests expect, checked against the theme's.
#[cfg(test)]
pub(crate) const LEFT: f32 = 240.0;
#[cfg(test)]
pub(crate) const RIGHT: f32 = 334.0;

/// The sizes the last run left; one not kept is the default.
pub(crate) fn show(app: &App, kept: &Settings) {
    app.set_left_size(kept.left_width.unwrap_or(left_default(app)));
    app.set_right_size(kept.right_width.unwrap_or(right_default(app)));
    app.set_strip_size(kept.strip_photo.unwrap_or(crate::strip::PHOTO));
}

/// A size as the file keeps it: none at its default.
fn kept(size: f32, default: f32) -> Option<f32> {
    (size != default).then_some(size)
}

/// The left pane's width now, as the file keeps it.
pub(crate) fn left(app: &App) -> Option<f32> {
    kept(app.get_left_size(), left_default(app))
}

/// The develop panel's.
pub(crate) fn right(app: &App) -> Option<f32> {
    kept(app.get_right_size(), right_default(app))
}

/// The strip's pictures' height.
pub(crate) fn strip(app: &App) -> Option<f32> {
    kept(app.get_strip_size(), crate::strip::PHOTO)
}

#[cfg(test)]
mod tests;
