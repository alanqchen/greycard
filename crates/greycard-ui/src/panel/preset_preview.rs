//! A preset previewed under the pointer: resting on a row of the PRESETS
//! list shows the open photo with that preset applied, until the pointer
//! leaves.
//!
//! The preview is a click with nothing kept. The preset is fitted to the
//! photo by the click's own code (`sync::preset_over_open`), and the
//! edit it gives is drawn as a history row's is (`Develop::peek`): no
//! history step, no sidecar, and the panel keeps its own edit.
//!
//! A preset the viewport can draw over the photo's own picture shows at
//! once. Any other has the photo developed with it (`Job::Preview`), and
//! shows when that develop is done, whole: never part of what a click
//! gives. The photo's own develop is left as it is, and its picture is
//! kept to go back up ([`Developing`]). The develop stops when the pointer
//! goes elsewhere.
//!
//! Entering a row and leaving the list both wait [`REST`], so moving from
//! row to row goes from one preset to the next without the photo's own
//! edit between them. Everything else ends the preview at once. The rows
//! put up again and the list going off the screen report it
//! ([`forget`]), and each draw ends a preview that no longer fits what it
//! was made from ([`settle`]).

use std::rc::Rc;
use std::sync::Arc;

use greycard_edit::Edit;
use greycard_render::refine::{MaskPicture, refines};
use slint::ComponentHandle;

use crate::panel::deliver::Landed;
use crate::panel::edit::{current_turn, develop_of, edit_to_develop, read_edit};
use crate::panel::history::{keep_view, put_view_back};
use crate::panel::look_preview::REST;
use crate::panel::original::{Shown, edit_picture_whole};
use crate::worker::{DepthReport, FillReport, Job};
use crate::{App, STATE, Shared, State, WORKER};

/// A preset's row in the list. A favorite is listed twice, so the row's
/// place tells the two apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    /// Its place in the list as shown.
    place: i32,
    /// The preset's place in `Develop::presets`.
    preset: i32,
}

/// The row under the pointer and the preview from it.
#[derive(Default)]
pub(crate) struct Hover {
    under: Option<Row>,
    rest: slint::Timer,
    preview: Option<Preview>,
    developing: Developing,
}

/// What a preset was applied to. A change of either ends its preview.
#[derive(Clone, PartialEq)]
struct Preview {
    frame: Option<usize>,
    panel: Edit,
    /// The photo's develop, by its generation.
    generation: u64,
}

/// The generations of the previews' develops: apart from the photo's own,
/// which count from 1, and the before and after view's
/// (`beside::is_ours`).
const GENERATIONS: std::ops::Range<u64> = 1 << 61..1 << 62;

/// The presets developed for a preview.
#[derive(Default)]
struct Developing {
    /// How many were asked for.
    count: u64,
    /// The one asked for and not here yet.
    asked: Option<Asked>,
    /// The last one done, kept for the next hover of a preset that
    /// develops the same picture.
    made: Option<Made>,
    /// The photo's own picture, while a preview's is up in its place.
    under: Option<Under>,
}

struct Asked {
    /// The develop's generation. None while it waits for the photo's own
    /// picture to be all made.
    generation: Option<u64>,
    /// Whether that develop comes with what refined masks are made
    /// against, whichever edit is wanted of it since.
    refines: bool,
    /// The photo's edit with the preset applied.
    edit: Edit,
    of: Preview,
}

struct Made {
    edit: Edit,
    /// Its develop's generation.
    generation: u64,
    /// The generation of the photo's develop then: with another, the
    /// picture goes.
    beside: u64,
    /// None until it is on the GPU, and once the card took it back.
    picture: Option<Shown>,
}

struct Under {
    /// None once the card took it back: the photo is developed again.
    picture: Option<Shown>,
    /// What it was drawn as.
    generation: u64,
    turn: Option<(usize, u8)>,
}

/// The pointer came onto a preset's row (`on`) or left it. A leave
/// reported after the pointer reached another row is nothing.
fn hovered(st: &mut State, row: Row, on: bool) {
    let app_weak = st.window.app.clone();
    let hover = &mut st.develop.preset_hover;
    if on {
        hover.under = Some(row);
    } else if hover.under == Some(row) {
        hover.under = None;
    } else {
        return;
    }
    let Some(state) = STATE.with(|s| s.borrow().clone()) else {
        return;
    };
    hover
        .rest
        .start(slint::TimerMode::SingleShot, REST, move || {
            if let Some(app) = app_weak.upgrade() {
                rested(&mut state.borrow_mut(), &app);
            }
        });
}

/// The pointer has rested: the preset under it is shown, or the photo's
/// own edit where there is none to show.
fn rested(st: &mut State, app: &App) {
    let under = st.develop.preset_hover.under;
    let panel = read_edit(app, &st.develop.edit, st.develop.target);
    let Some(edit) = under.and_then(|row| previewed(st, app, row.preset, &panel)) else {
        end(st, app);
        return;
    };
    let of = Preview {
        frame: st.current,
        panel,
        generation: st.develop.generation,
    };
    if draws_alike(st, app, &edit, &of.panel) {
        let_go_of_asked(st, app);
        photo_back(st, app);
        show(st, app, edit, of);
    } else {
        develop(st, app, edit, of);
    }
}

/// The open photo's edit with preset `i` applied over `panel`. `None`
/// for a preset that changes nothing here, and for one with a mask no
/// model has made yet.
fn previewed(st: &mut State, app: &App, i: i32, panel: &Edit) -> Option<Edit> {
    if !shows(st, app) {
        return None;
    }
    let c = st.current?;
    // The click reaches the selection, less what the filter hides.
    if !crate::panel::browser::chosen_frames(st).contains(&c) {
        return None;
    }
    let entry = st.develop.presets.get(usize::try_from(i).ok()?)?;
    let preset = entry.preset.clone();
    let edit = crate::panel::sync::preset_over_open(st, &preset, c, panel)?;
    let whole = edit != *panel && crate::panel::mask::no_more_to_make(st, &edit, panel);
    whole.then_some(edit)
}

/// Whether the viewport draws all of `edit` over the photo's own picture,
/// whose edit is `panel`: that picture develops the same, and came with
/// what `edit`'s refined masks are made against. A photo whose corners are
/// filled is never developed for a preview ([`develop`]), so there it is
/// asked of the worker once the preset shows, as after a click.
fn draws_alike(st: &State, app: &App, edit: &Edit, panel: &Edit) -> bool {
    let own_refines = match &st.develop.preset_hover.developing.under {
        Some(under) => under.picture.as_ref().is_some_and(Shown::refines),
        None => st.develop.drawn_guide.picture.is_some(),
    };
    let refined = own_refines || !refines(edit) || edit.geometry.fills_edge();
    refined && develops_as(st, app, edit, panel)
}

/// Whether `edit` develops the picture of the photo's own edit, `panel`.
fn develops_as(st: &State, app: &App, edit: &Edit, panel: &Edit) -> bool {
    crate::panel::beside::develops_alike(st, app, edit, panel)
        && !crate::panel::crop::fills_see_otherwise(st, &edit.geometry)
        && !crate::panel::crop::negative_auto_sees_otherwise(st, &edit.geometry)
}

/// Whether `a` and `b`, each a preset over the photo, develop the same
/// picture.
fn same_picture(st: &State, app: &App, a: &Edit, b: &Edit) -> bool {
    a.geometry == b.geometry && crate::panel::beside::develops_alike(st, app, a, b)
}

/// The last preview's picture, where it is up or can go up again and is
/// all `edit` needs of a develop.
fn made_for<'a>(st: &'a State, app: &App, edit: &Edit) -> Option<&'a Made> {
    let made = st.develop.preset_hover.developing.made.as_ref()?;
    let picture = made.picture.as_ref()?;
    ((picture.refines() || !refines(edit)) && same_picture(st, app, &made.edit, edit))
        .then_some(made)
}

/// `edit` drawn in place of the panel's from the next draw on.
fn show(st: &mut State, app: &App, edit: Edit, of: Preview) {
    // A lens's squeeze moves the frame the view is on; any other preset
    // leaves the zoom and the place alone.
    if edit.geometry == of.panel.geometry {
        put_view_back(st);
    } else {
        keep_view(st);
    }
    st.develop.peek = Some(edit);
    st.develop.preset_hover.preview = Some(of);
    app.window().request_redraw();
}

/// The photo developed with `edit` for its preview, or the last such
/// develop put up again where it is the same picture. What is on show
/// stays until then.
fn develop(st: &mut State, app: &App, edit: Edit, of: Preview) {
    // The corners past the picture's edge are filled from the photo's own
    // develop alone.
    if edit.geometry.fills_edge() {
        end(st, app);
        return;
    }
    let d = &st.develop.preset_hover.developing;
    if d.under.is_some() && made_for(st, app, &edit).is_some() {
        let_go_of_asked(st, app);
        show(st, app, edit, of);
        return;
    }
    let coming = d.asked.as_ref();
    if coming.is_some_and(|a| {
        let refined = a.generation.is_none() || a.refines || !refines(&edit);
        a.of == of && refined && same_picture(st, app, &a.edit, &edit)
    }) {
        if let Some(asked) = &mut st.develop.preset_hover.developing.asked {
            asked.edit = edit;
        }
        return;
    }
    st.develop.preset_hover.developing.asked = Some(Asked {
        generation: None,
        refines: false,
        edit,
        of,
    });
    ask(st, app);
}

/// The develop wanted is sent for, once the photo's own picture is all
/// made and no other develop is beside it, so that picture can go back up
/// and none of its rounds is given up. Tried again at each draw.
fn ask(st: &mut State, app: &App) {
    let d = &st.develop.preset_hover.developing;
    let Some(asked) = d.asked.as_ref().filter(|a| a.generation.is_none()) else {
        return;
    };
    if d.under.is_none() && !edit_picture_whole(st) || crate::panel::beside::busy(st) {
        return;
    }
    // No GPU to keep the photo's own picture on.
    if d.under.is_none() && Shown::on_screen(st).is_none() {
        end(st, app);
        return;
    }
    let kept = made_for(st, app, &asked.edit);
    if kept.is_some_and(|m| m.beside == st.develop.generation) {
        put_made_up(st, app);
        return;
    }
    let job = Job::Preview {
        edit: edit_to_develop(app, &asked.edit),
        generation: GENERATIONS.start + d.count,
        turn: current_turn(st),
        of: develop_of(st),
    };
    WORKER.with(|w| {
        if let Some(w) = &*w.borrow() {
            w.send(job);
        }
    });
    let d = &mut st.develop.preset_hover.developing;
    if let Some(asked) = &mut d.asked {
        asked.generation = Some(GENERATIONS.start + d.count);
        asked.refines = refines(&asked.edit);
    }
    d.count += 1;
    app.set_preset_busy(true);
}

/// The picture kept of the last preview up again, for the preset asked
/// for now.
fn put_made_up(st: &mut State, app: &App) {
    if !photo_under(st) {
        end(st, app);
        return;
    }
    let d = &mut st.develop.preset_hover.developing;
    let (Some(asked), Some(made)) = (d.asked.take(), d.made.take()) else {
        return;
    };
    if let Some(picture) = &made.picture {
        picture.up_now(st, made.generation);
    }
    st.develop.preset_hover.developing.made = Some(made);
    show(st, app, asked.edit, asked.of);
}

/// The photo's own picture kept to go back up, where it is the one on the
/// GPU. False where it cannot be kept (no GPU to keep it on).
fn photo_under(st: &mut State) -> bool {
    if st.develop.preset_hover.developing.under.is_some() {
        return true;
    }
    let Some(picture) = Shown::on_screen(st) else {
        return false;
    };
    st.develop.preset_hover.developing.under = Some(Under {
        picture: Some(picture),
        generation: st.develop.drawn_generation,
        turn: st.develop.shown_turn,
    });
    true
}

/// The photo's own picture up again, where a preview's stands in its
/// place. A develop of the photo's landed meanwhile is up, or goes up,
/// instead.
fn photo_back(st: &mut State, app: &App) {
    let Some(under) = st.develop.preset_hover.developing.under.take() else {
        return;
    };
    let ours = |l: &mut Landed| is_ours(l.generation);
    let not_up_yet = st.develop.pending.take_if(ours).is_some();
    let replaced = st.develop.pending.is_some() || !is_ours(st.develop.drawn_generation);
    if replaced && !not_up_yet {
        return;
    }
    if under
        .picture
        .is_some_and(|p| p.up_now(st, under.generation))
    {
        st.develop.shown_turn = under.turn;
    } else if crate::panel::edit::develops_here(st) {
        crate::panel::original::develop_put_back(st, app);
    }
    app.window().request_redraw();
}

/// Whether a develop of `generation` is a preview's.
pub(crate) fn is_ours(generation: u64) -> bool {
    GENERATIONS.contains(&generation)
}

/// The preview's develop of `generation` is delivered. It goes up in the
/// photo's place, or is let go where it is not all of what a click gives:
/// a fill or the depth still to make.
pub(crate) fn landed(st: &mut State, app: &App, turn: u8, landed: Landed, fills: &FillReport) {
    let d = &mut st.develop.preset_hover.developing;
    let ours = |a: &mut Asked| a.generation == Some(landed.generation);
    let Some(asked) = d.asked.take_if(ours) else {
        return;
    };
    app.set_preset_busy(false);
    let part =
        !fills.pending.is_empty() || fills.highlight_pending || fills.depth == DepthReport::Pending;
    if part {
        tracing::info!(
            "a preset's preview: its develop has a fill or the depth to make; not shown"
        );
    }
    let panel = read_edit(app, &st.develop.edit, st.develop.target);
    if part || !fits(st, app, &asked.of, &panel) {
        end(st, app);
        return;
    }
    if st.develop.preset_hover.developing.under.is_none() && !edit_picture_whole(st) {
        // The photo's own is being made again: asked for once it is in.
        st.develop.preset_hover.developing.asked = Some(Asked {
            generation: None,
            ..asked
        });
        return;
    }
    if !photo_under(st) {
        end(st, app);
        return;
    }
    // Kept with the photo's own picture too, so a click that develops
    // nothing draws its masks refined at once.
    if develops_as(st, app, &asked.edit, &panel)
        && let Some(under) = &mut st.develop.preset_hover.developing.under
        && let Some(own) = &mut under.picture
        && let Some(picture) = &landed.guide.picture
    {
        own.refine_by(picture);
    }
    tracing::info!(
        "a preset's preview: {}x{}, generation {}",
        landed.image.width(),
        landed.image.height(),
        landed.generation
    );
    st.develop.preset_hover.developing.made = Some(Made {
        edit: asked.edit.clone(),
        generation: landed.generation,
        beside: st.develop.generation,
        picture: None,
    });
    st.develop.shown_size = (landed.image.width(), landed.image.height());
    st.develop.shown_turn = st.current.map(|c| (c, turn % 4));
    st.develop.planes_wants = landed.planes.as_ref().map(|p| p.wants).unwrap_or_default();
    st.develop.planes_asked = Default::default();
    st.develop.pending = Some(landed);
    show(st, app, asked.edit, asked.of);
}

/// The refined masks' picture of the photo's own develop of `generation`
/// has come while a preview's picture stands in its place: kept with the
/// photo's, which is asked for it once only.
pub(crate) fn mask_picture_landed(st: &mut State, generation: u64, picture: &Arc<MaskPicture>) {
    let under = st.develop.preset_hover.developing.under.as_mut();
    if let Some(under) = under.filter(|u| u.generation == generation)
        && let Some(own) = &mut under.picture
    {
        own.refine_by(picture);
    }
}

/// The preview's develop of `generation` failed, which the log says.
pub(crate) fn failed(st: &mut State, app: &App, generation: u64) {
    let d = &st.develop.preset_hover.developing;
    if d.asked
        .as_ref()
        .is_some_and(|a| a.generation == Some(generation))
    {
        end(st, app);
    }
}

/// `landed` has gone up on the GPU: a preview's is kept for the next
/// hover.
pub(crate) fn went_up(st: &mut State, landed: &Landed) {
    if !is_ours(landed.generation) {
        return;
    }
    let turn = current_turn(st) % 4;
    let picture = Shown::landed(st, landed, turn);
    let made = &mut st.develop.preset_hover.developing.made;
    if let Some(made) = made.as_mut().filter(|m| m.generation == landed.generation) {
        made.picture = Some(picture);
    }
}

/// The edit the picture on the GPU was developed under, while it is a
/// preview's: it is drawn through that edit's camera profile.
pub(crate) fn shown(st: &State) -> Option<&Edit> {
    let peek = st.develop.peek.as_ref();
    peek.filter(|_| is_ours(st.develop.drawn_generation))
}

/// Whether the viewport shows the open photo's own develop under the
/// panel's edit, with the list on the screen and no tool in hand that
/// develops the photo otherwise.
fn shows(st: &State, app: &App) -> bool {
    let Some(c) = st.current else {
        return false;
    };
    app.get_presets_shown()
        && !app.get_crop_mode()
        && app.get_picking().is_empty()
        && !st.develop.original.on
        && !crate::panel::cull::loupe_draws(st)
        && st.views.pick_pending.is_none()
        && crate::rows::panel_is_frames(st, c)
        && crate::panel::edit::develops_here(st)
        && crate::panel::viewport::own_develop(st).is_some()
}

/// Whether a preset applied to `of` is still one over what is on show,
/// with the photo's edit at `panel`.
fn fits(st: &State, app: &App, of: &Preview, panel: &Edit) -> bool {
    of.frame == st.current
        && of.panel == *panel
        && of.generation == st.develop.generation
        && shows(st, app)
}

/// At each draw, with the panel's edit, once a develop that landed is up:
/// a preview is ended where the photo, its edit or the view is not what
/// it was made from, and a develop that waited is sent for.
pub(crate) fn settle(st: &mut State, app: &App, panel: &Edit) {
    let hover = &st.develop.preset_hover;
    let shown = hover.preview.iter();
    let mut of = shown.chain(hover.developing.asked.iter().map(|a| &a.of));
    if of.any(|of| !fits(st, app, of, panel)) {
        end(st, app);
    }
    let hover = &st.develop.preset_hover;
    if hover.preview.is_none() && hover.developing.under.is_some() {
        clicked_over(st, app, panel);
    }
    let d = &mut st.develop.preset_hover.developing;
    // Of the photo as it was developed before.
    if d.under.is_none() {
        d.made.take_if(|m| m.beside != st.develop.generation);
    }
    ask(st, app);
}

/// The row previewed was clicked ([`clicked`]): the preview's picture
/// stays up where the photo's develop on its way makes the same one, and
/// the photo's own goes back up where none is.
fn clicked_over(st: &mut State, app: &App, panel: &Edit) {
    let d = &st.develop.preset_hover.developing;
    let stands = d.made.as_ref().is_some_and(|m| {
        m.beside != st.develop.generation && same_picture(st, app, &m.edit, panel)
    });
    if stands {
        st.develop.preset_hover.developing.under = None;
    } else {
        photo_back(st, app);
    }
}

/// The preset is about to be applied by a click: its preview is over, but
/// for the picture, which the next draw decides on ([`clicked_over`]).
pub(crate) fn clicked(st: &mut State, app: &App) {
    let_go_of_asked(st, app);
    let hover = &mut st.develop.preset_hover;
    hover.rest.stop();
    if hover.preview.take().is_some() {
        st.develop.peek = None;
        put_view_back(st);
        app.window().request_redraw();
    }
}

/// The develop asked for is not wanted any more.
fn let_go_of_asked(st: &mut State, app: &App) {
    let asked = st.develop.preset_hover.developing.asked.take();
    if asked.is_some_and(|a| a.generation.is_some()) {
        WORKER.with(|w| {
            if let Some(w) = &*w.borrow() {
                w.cancel_preview();
            }
        });
    }
    app.set_preset_busy(false);
}

/// The preview over, the photo's own edit and picture back on the next
/// draw. The row under the pointer is still known, so a later leave is
/// matched.
pub(crate) fn end(st: &mut State, app: &App) {
    clicked(st, app);
    photo_back(st, app);
}

/// A history or snapshot row is about to be shown in the preview's
/// place: the peek is that row's from here, and so is the view kept.
pub(crate) fn give_way(st: &mut State, app: &App) {
    let_go_of_asked(st, app);
    let hover = &mut st.develop.preset_hover;
    hover.rest.stop();
    hover.preview = None;
    photo_back(st, app);
}

/// The preview over and the pointer taken to be off the list: its rows
/// were put up again, a menu opened over it, or it went off the screen,
/// and none of them reports a leave. The next move over a row reports it
/// afresh.
pub(crate) fn forget(st: &mut State, app: &App) {
    end(st, app);
    st.develop.preset_hover.under = None;
}

/// The photo is left: everything kept of it goes.
pub(crate) fn left(st: &mut State) {
    let d = &mut st.develop.preset_hover.developing;
    d.asked = None;
    d.made = None;
    d.under = None;
}

/// The pictures kept are not the photo's develop any more (a turn, a
/// profile or a lens database changed under them).
pub(crate) fn drop_pictures(st: &mut State) {
    let d = &mut st.develop.preset_hover.developing;
    d.made = None;
    if let Some(under) = &mut d.under {
        under.picture = None;
    }
}

impl Hover {
    /// The pictures kept, for the card to take back
    /// (`original::let_go_for_card`).
    pub(crate) fn kept_pictures(&mut self) -> impl Iterator<Item = &mut Option<Shown>> {
        let d = &mut self.developing;
        let made = d.made.as_mut().map(|m| &mut m.picture);
        made.into_iter()
            .chain(d.under.as_mut().map(|u| &mut u.picture))
    }
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    {
        let state = state.clone();
        app.on_preset_hovered(move |place, preset, on| {
            hovered(&mut state.borrow_mut(), Row { place, preset }, on);
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_preset_list_gone(move || {
            // Raised by properties the window's own code may set while it
            // holds the state: the draw ends the preview then.
            if let (Some(app), Ok(mut st)) = (app_weak.upgrade(), state.try_borrow_mut()) {
                forget(&mut st, &app);
            }
        });
    }
}

#[cfg(test)]
mod tests;
