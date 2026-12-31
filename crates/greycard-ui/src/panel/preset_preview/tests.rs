//! The preset preview over the headless window, by real pointer moves on
//! the list's rows.

use std::sync::Arc;

use greycard_edit::mask::{Component, Mask, Mode, Shape};
use greycard_edit::preset::{self, Store};
use greycard_edit::{Adjustment, Preset, Section, WhiteBalance};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{Key, PointerEventButton, WindowEvent};

use super::*;
use crate::panel::assets::refresh_presets;
use crate::panel::startup::view_edit;
use crate::testing::{Scratch, all_by_id, click, press, settle as time_passes, state_for, window};
use crate::worker::{WhiteBase, Worker};

/// Three photos, the first open with its develop up, and a store of
/// presets, some the viewport can draw over it and some only a develop
/// can show.
struct Desk {
    app: App,
    state: Rc<Shared>,
    worker: Rc<Worker>,
    _dir: Scratch,
}

const ROW: &str = "PresetsSection::preset-row";

/// The presets only a develop can show.
const DEVELOPED: [&str; 3] = ["Sharp", "Soft light and sharp", "White"];

fn made(name: &str, sections: &[Section], set: impl FnOnce(&mut Edit)) -> Preset {
    let mut edit = Edit::default();
    set(&mut edit);
    Preset::from_edit(name, &edit, sections)
}

fn mask_of(id: u64, shape: Shape) -> Adjustment {
    Adjustment {
        id,
        mask: Mask {
            components: vec![Component {
                shape,
                mode: Mode::Add,
                invert: false,
                enabled: true,
            }],
            ..Default::default()
        },
        ..Default::default()
    }
}

fn linear() -> Shape {
    Shape::Linear {
        from: [0.1, 0.1],
        to: [0.1, 0.5],
        curvature: 0.0,
    }
}

/// A mask with Refine edge on.
fn refined() -> Adjustment {
    let mut a = mask_of(7, linear());
    a.mask.refine = 0.5;
    a
}

fn presets() -> Vec<Preset> {
    use Section::*;
    vec![
        made("Bright", &[Light], |e| e.light.exposure = 0.7),
        made("Grainy", &[Light, Grain], |e| {
            e.light.tone.contrast = 0.2;
            e.grain.amount = 0.5;
        }),
        made("Sharp", &[Sharpen], |e| {
            e.sharpen.iterations += 5;
        }),
        made("Soft light and sharp", &[Light, Sharpen], |e| {
            e.light.tone.contrast = -0.2;
            e.sharpen.iterations += 5;
        }),
        made("White", &[WhiteBalance], |e| {
            e.white_balance = self::WhiteBalance::Custom {
                temperature: 3200.0,
                tint: 0.0,
            };
        }),
        made("Edge", &[Adjustments], |e| {
            e.adjustments = vec![mask_of(7, linear())];
        }),
        made("Refined", &[Adjustments], |e| {
            e.adjustments = vec![refined()];
        }),
        made("Refined and sharp", &[Adjustments, Sharpen], |e| {
            e.adjustments = vec![refined()];
            e.sharpen.iterations += 5;
        }),
        made("Subject", &[Adjustments], |e| {
            e.adjustments = vec![mask_of(7, Shape::Subject {})];
        }),
    ]
}

impl Desk {
    fn new(tag: &str) -> Self {
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 1400.0));
        let (state, worker) = state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        app.set_placeholder(false);
        let dir = crate::testing::scratch_dir(&format!("preset-preview-{tag}"));
        let store = Store::at(dir.join("presets"));
        store.seed();
        for p in presets() {
            store.save(&p).unwrap();
        }
        {
            let mut st = state.borrow_mut();
            st.develop.preset_store = Some(store);
            st.window.settings_file = Some(dir.join("settings.json"));
            developed(&mut st);
            refresh_presets(&mut st, &app);
        }
        // The list grows to its rows over a moment.
        for _ in 0..4 {
            wait(300);
        }
        time_passes(&app);
        let desk = Self {
            app,
            state,
            worker,
            _dir: dir,
        };
        assert!(desk.app.get_presets_shown());
        desk
    }

    fn rows(&self, name: &str) -> Vec<ElementHandle> {
        all_by_id(&self.app, ROW)
            .into_iter()
            .filter(|r| r.accessible_label().as_deref() == Some(name))
            .collect()
    }

    /// The middle of the first row of `name`. Found before a move, since
    /// finding one puts the pointer at the window's corner.
    fn at(&self, name: &str) -> slint::LogicalPosition {
        middle(self.rows(name).first().unwrap_or_else(|| panic!("{name}")))
    }

    fn point(&self, position: slint::LogicalPosition) {
        self.app
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
    }

    /// The pointer on `name`'s row for a rest.
    fn rest_on(&self, name: &str) {
        self.point(self.at(name));
        rest();
    }

    /// Off the list, over nothing a move does anything to.
    fn leave(&self) {
        self.point(slint::LogicalPosition::new(700.0, 700.0));
    }

    fn panel(&self) -> Edit {
        let st = self.state.borrow();
        read_edit(&self.app, &st.develop.edit, st.develop.target)
    }

    /// The edit the next draw is under, a develop that landed up first.
    fn drawn(&self) -> Edit {
        let panel = self.panel();
        let mut st = self.state.borrow_mut();
        crate::panel::startup::land_pending(&mut st, &self.app);
        settle(&mut st, &self.app, &panel);
        view_edit(&st, &panel)
    }

    fn previews(&self) -> bool {
        self.drawn() != self.panel()
    }

    fn steps(&self) -> usize {
        self.state.borrow().sidecars[0].history.len()
    }
}

/// The open photo's develop on the screen, as a landing leaves it.
fn developed(st: &mut State) {
    let turn = crate::panel::edit::current_turn(st);
    st.develop.held = None;
    st.develop.shown_size = (6000, 4000);
    st.develop.source_size = (6000, 4000);
    st.develop.shown_turn = st.current.map(|c| (c, turn));
    st.develop.image_size = (6000, 4000);
    st.develop.drawn_generation = st.develop.generation;
    st.develop.base_white = Some(WhiteBase::IDENTITY);
}

fn middle(row: &ElementHandle) -> slint::LogicalPosition {
    let (at, size) = (row.absolute_position(), row.size());
    // Toward the name, clear of the star and the bin.
    slint::LogicalPosition::new(at.x + size.width / 3.0, at.y + size.height / 2.0)
}

fn wait(ms: u64) {
    mock_elapsed_time(std::time::Duration::from_millis(ms));
    slint::platform::update_timers_and_animations();
}

/// A rest's worth, and a little.
fn rest() {
    wait(REST.as_millis() as u64 + 20);
}

/// Resting on a preset shows exactly the edit a click on it then gives,
/// for the shipped presets and others the viewport can draw, with no
/// step, nothing on the panel, and no develop asked for.
#[test]
fn a_rest_shows_what_a_click_gives() {
    let shipped = preset::SHIPPED.map(|(_, text)| Preset::from_json(text).unwrap().name);
    let names = shipped.iter().map(String::as_str);
    for name in names.chain(["Bright", "Grainy", "Edge"]) {
        let desk = Desk::new("click");
        let (panel, steps) = (desk.panel(), desk.steps());
        let generation = desk.state.borrow().develop.generation;
        let at = desk.at(name);
        desk.point(at);
        assert_eq!(desk.drawn(), panel, "{name}: not before the rest");
        rest();
        let shown = desk.drawn();
        assert_ne!(shown, panel, "{name} previews");
        assert_eq!(desk.panel(), panel, "{name}: the panel keeps its edit");
        assert_eq!(desk.steps(), steps, "{name}: no step");
        click(&desk.app, at.x, at.y);
        assert_eq!(desk.steps(), steps + 1, "{name}: one step for the click");
        let st = desk.state.borrow();
        assert_eq!(*st.sidecars[0].current(), shown, "{name}");
        assert_eq!(st.develop.generation, generation, "{name}: no develop");
        assert!(st.develop.peek.is_none(), "{name}: the photo's own now");
    }
}

/// Leaving the list brings the photo's own edit back after a rest, and a
/// preset already on shows nothing.
#[test]
fn leaving_the_list_brings_the_photo_back() {
    let desk = Desk::new("leave");
    desk.rest_on("Bright");
    assert!(desk.previews());
    desk.leave();
    wait(20);
    assert!(desk.previews(), "still there for a rest");
    rest();
    assert!(!desk.previews());
    let at = desk.at("Bright");
    click(&desk.app, at.x, at.y);
    desk.point(at);
    rest();
    assert!(!desk.previews(), "on already");
}

/// Moving from row to row never shows the photo's own edit between two
/// presets, and a row passed over within a rest is not shown.
#[test]
fn moving_down_the_list_goes_from_preset_to_preset() {
    let desk = Desk::new("sweep");
    let (bright, edge, grainy) = (desk.at("Bright"), desk.at("Edge"), desk.at("Grainy"));
    desk.point(bright);
    rest();
    let first = desk.drawn();
    assert_eq!(first.light.exposure, 0.7);
    desk.point(edge);
    wait(60);
    assert_eq!(desk.drawn(), first);
    desk.point(grainy);
    wait(60);
    assert_eq!(desk.drawn(), first);
    rest();
    let last = desk.drawn();
    assert_eq!((last.grain.amount, last.light.exposure), (0.5, 0.0));
    assert!(last.adjustments.is_empty());
}

/// The photo's picture on a GPU of the test's, which a preview's develop
/// needs to be put back after it. `None` on a machine without one.
struct Card(Rc<Shared>);

impl Card {
    const SIZE: (u32, u32) = (96, 64);

    fn of(desk: &Desk) -> Option<Self> {
        let (device, queue) = greycard_viewport::testing::device("a preset's preview")?;
        let mut renderer = crate::render::Renderer::new(&device, &queue);
        renderer.upload(&Self::picture());
        let mut st = desk.state.borrow_mut();
        st.develop.renderer = Some(renderer);
        st.develop.shown_size = Self::SIZE;
        st.develop.source_size = Self::SIZE;
        st.develop.image_size = Self::SIZE;
        Some(Self(desk.state.clone()))
    }

    fn image() -> greycard_core::image::WorkingImage {
        let (w, h) = (Self::SIZE.0 as usize, Self::SIZE.1 as usize);
        let ramp = greycard_viewport::testing::ramp(w, h);
        let data = ramp.into_iter().flatten().collect();
        greycard_core::image::WorkingImage::from_data(w, h, data).unwrap()
    }

    fn picture() -> greycard_render::halves::Halves {
        greycard_render::halves::Halves::from_image(&Self::image(), None)
    }

    fn mask_picture() -> Arc<greycard_render::refine::MaskPicture> {
        Arc::new(greycard_render::refine::mask_picture(&Self::image()))
    }

    /// The texture the viewport draws.
    fn up(&self) -> greycard_gpu::wgpu::Texture {
        let st = self.0.borrow();
        st.develop
            .renderer
            .as_ref()
            .unwrap()
            .developed()
            .unwrap()
            .clone()
    }
}

/// The renderer goes before the thread's storage does.
impl Drop for Card {
    fn drop(&mut self) {
        if let Ok(mut st) = self.0.try_borrow_mut() {
            left(&mut st);
            st.develop.pending = None;
            st.develop.renderer = None;
        }
    }
}

impl Desk {
    /// The generation of the develop asked for, once it is sent.
    fn asked(&self) -> Option<u64> {
        let st = self.state.borrow();
        let asked = st.develop.preset_hover.developing.asked.as_ref();
        asked.and_then(|a| a.generation)
    }

    /// The develop of `generation` delivered as the worker would, at the
    /// white `gains`.
    fn deliver(&self, generation: u64, gains: [f32; 3], fills: FillReport) {
        // The refined masks' picture where the edit sent refines one.
        let st = self.state.borrow();
        let asked = st.develop.preset_hover.developing.asked.as_ref();
        let refines = asked.is_some_and(|a| a.refines);
        drop(st);
        let guide = crate::finish::Guide::NONE.with_picture(refines.then(Card::mask_picture));
        crate::panel::deliver::deliver(
            &self.app,
            crate::worker::Outcome::Developed {
                generation,
                turn: 0,
                kind: crate::finish::Source::SCENE,
                image: crate::worker::Developed::Halves(Arc::new(Card::picture())),
                guide: Arc::new(guide),
                planes: None,
                white: WhiteBase {
                    gains,
                    ..WhiteBase::IDENTITY
                },
                seconds: 0.1,
                sharpen: None,
                sources: Vec::new(),
                learned: crate::worker::LearnedReport::Off,
                fills,
                settles: false,
            },
        );
    }

    fn done(&self, generation: u64) {
        self.deliver(generation, [2.0, 1.0, 1.5], FillReport::default());
    }

    /// The generation the picture on the viewport was drawn at, and the
    /// white it was developed at.
    fn picture(&self) -> (u64, [f32; 3]) {
        let st = self.state.borrow();
        let white = st.develop.base_white.unwrap();
        (st.develop.drawn_generation, white.gains)
    }
}

/// A preset that needs a develop has the photo developed with it. Nothing
/// changes on the screen until that is done. Then it shows what a click
/// gives, and leaving puts the photo's own picture back with nothing
/// developed.
#[test]
fn a_preset_that_needs_a_develop_is_developed() {
    for name in DEVELOPED {
        let desk = Desk::new("developed");
        let Some(card) = Card::of(&desk) else { return };
        let (own, at, panel) = (card.up(), desk.picture(), desk.panel());
        let generation = desk.state.borrow().develop.generation;
        desk.rest_on(name);
        let asked = desk.asked().expect("sent for");
        assert!(is_ours(asked));
        assert_eq!(desk.worker.previewing_by_test(), Some(asked));
        assert_eq!(desk.drawn(), panel, "{name}: not before it is done");
        assert!(desk.app.get_preset_busy());
        desk.done(asked);
        assert!(!desk.app.get_preset_busy());
        let shown = desk.drawn();
        assert_ne!(shown, panel, "{name}");
        assert_ne!(card.up(), own);
        assert_eq!(desk.picture(), (asked, [2.0, 1.0, 1.5]));
        assert_eq!(desk.panel(), panel);
        assert_eq!(desk.steps(), 0, "{name}: no step");
        desk.leave();
        rest();
        assert_eq!(desk.drawn(), panel);
        assert_eq!((card.up(), desk.picture()), (own, at), "{name}");
        let st = desk.state.borrow();
        assert_eq!(st.develop.generation, generation, "{name}: no develop");
        assert!(edit_picture_whole(&st));
    }
}

/// A click on a preset developed for its preview applies that edit. The
/// preview's picture stays up until the photo's develop lands, so the
/// photo as it was does not show between them.
#[test]
fn a_click_keeps_the_picture_up_until_the_photo_s_develop_lands() {
    let desk = Desk::new("click-developed");
    let Some(card) = Card::of(&desk) else { return };
    let generation = desk.state.borrow().develop.generation;
    let at = desk.at("White");
    desk.point(at);
    rest();
    desk.done(desk.asked().unwrap());
    let (shown, up) = (desk.drawn(), card.up());
    click(&desk.app, at.x, at.y);
    assert_eq!(desk.panel(), shown);
    assert_eq!(*desk.state.borrow().sidecars[0].current(), shown);
    let asked = desk.state.borrow().develop.generation;
    assert_eq!(asked, generation + 1, "the photo's develop is asked for");
    assert_eq!((desk.drawn(), card.up()), (shown.clone(), up));
    desk.done(asked);
    assert_eq!(desk.drawn(), shown);
    assert_eq!(desk.picture().0, asked);
}

/// The pointer gone before the develop is done lets go of it. One that is
/// done all the same is not shown.
#[test]
fn leaving_before_it_is_done_stops_it() {
    let desk = Desk::new("cancel");
    let Some(card) = Card::of(&desk) else { return };
    let own = card.up();
    desk.rest_on("Sharp");
    let asked = desk.asked().unwrap();
    desk.leave();
    rest();
    assert_eq!(desk.worker.previewing_by_test(), None);
    assert!(!desk.app.get_preset_busy());
    desk.done(asked);
    assert!(!desk.previews());
    assert_eq!(card.up(), own);
}

/// A row passed over within a rest is not developed. The next preset
/// rested on takes the place of one still being developed, and the last
/// preview stays up until it is done.
#[test]
fn the_next_preset_takes_the_place_of_the_last() {
    let desk = Desk::new("next");
    let Some(card) = Card::of(&desk) else { return };
    let (sharp, white, bright) = (desk.at("Sharp"), desk.at("White"), desk.at("Bright"));
    let own = card.up();
    desk.point(sharp);
    wait(60);
    assert_eq!(desk.asked(), None);
    rest();
    let first = desk.asked().unwrap();
    desk.point(white);
    rest();
    let second = desk.asked().unwrap();
    assert_ne!(first, second);
    assert_eq!(desk.worker.previewing_by_test(), Some(second));
    desk.done(first);
    assert!(!desk.previews(), "not the first one's");
    desk.done(second);
    let shown = desk.drawn();
    assert_ne!(shown.white_balance, desk.panel().white_balance);
    desk.point(sharp);
    rest();
    assert_eq!(desk.drawn(), shown, "until the next is done");
    // One the viewport draws over the photo's own picture has it back.
    desk.point(bright);
    rest();
    assert_eq!(desk.drawn().light.exposure, 0.7);
    assert_eq!(card.up(), own);
    assert_eq!(desk.worker.previewing_by_test(), None);
}

/// The last preview's picture is kept: the same preset again, and one
/// that develops the same picture, show with nothing developed.
#[test]
fn the_last_picture_is_shown_again_with_no_develop() {
    let desk = Desk::new("again");
    let Some(card) = Card::of(&desk) else { return };
    let (sharp, soft) = (desk.at("Sharp"), desk.at("Soft light and sharp"));
    desk.point(sharp);
    rest();
    desk.done(desk.asked().unwrap());
    let (shown, up) = (desk.drawn(), card.up());
    desk.leave();
    rest();
    assert!(!desk.previews());
    for (at, contrast) in [(soft, -0.2), (sharp, shown.light.tone.contrast)] {
        desk.point(at);
        rest();
        assert_eq!(desk.asked(), None);
        assert_eq!(desk.drawn().light.tone.contrast, contrast);
        assert_eq!(card.up(), up);
    }
    // Not over another develop of the photo.
    desk.leave();
    rest();
    let _ = desk.drawn();
    {
        let mut st = desk.state.borrow_mut();
        st.develop.generation += 1;
        st.develop.drawn_generation = st.develop.generation;
    }
    let _ = desk.drawn();
    desk.point(sharp);
    rest();
    assert!(desk.asked().is_some());
}

/// A preset whose mask has Refine edge is never shown on a picture that
/// came without what the edge is refined against: neither the last
/// preview's nor the photo's own.
#[test]
fn a_refined_mask_waits_for_its_picture() {
    let desk = Desk::new("refined");
    let Some(card) = Card::of(&desk) else { return };
    let refines = || desk.state.borrow().develop.drawn_guide.picture.is_some();
    let (sharp, both, refined) = (
        desk.at("Sharp"),
        desk.at("Refined and sharp"),
        desk.at("Refined"),
    );
    desk.point(sharp);
    rest();
    desk.done(desk.asked().unwrap());
    let shown = desk.drawn();
    assert!(!refines());
    desk.point(both);
    rest();
    assert!(desk.drawn() == shown, "the last preset's until it is done");
    desk.done(desk.asked().expect("sent for"));
    assert_eq!(desk.drawn().adjustments.len(), 1);
    assert!(refines());
    // That picture does for one that refines nothing.
    desk.point(sharp);
    rest();
    assert!(desk.asked().is_none() && desk.drawn() == shown);

    // Over the photo's own picture, which keeps it once it is made.
    let own = {
        desk.leave();
        rest();
        let panel = desk.drawn();
        assert!(panel == desk.panel());
        card.up()
    };
    assert!(!refines());
    desk.point(refined);
    rest();
    assert!(!desk.previews());
    desk.done(desk.asked().expect("sent for"));
    assert!(desk.previews() && refines());
    let generation = desk.state.borrow().develop.generation;
    click(&desk.app, refined.x, refined.y);
    assert_eq!(desk.drawn().adjustments.len(), 1);
    assert_eq!(card.up(), own);
    assert!(refines(), "no draw after the click without it");
    assert_eq!(desk.state.borrow().develop.generation, generation);
    assert_eq!(desk.picture().0, generation);
}

/// A preset that refines a mask takes a develop on its way only where that
/// one was sent for such an edit, whichever preset is wanted since.
#[test]
fn a_refined_mask_takes_only_a_develop_that_refines() {
    let desk = Desk::new("in-flight");
    let Some(_card) = Card::of(&desk) else { return };
    let (sharp, both) = (desk.at("Sharp"), desk.at("Refined and sharp"));
    let asked_at = |row| {
        desk.point(row);
        rest();
        desk.asked().expect("sent for")
    };
    let plain = asked_at(sharp);
    let refines = asked_at(both);
    assert_ne!(refines, plain);
    assert_eq!(asked_at(sharp), refines);
    assert_eq!(asked_at(both), refines);
    desk.done(refines);
    assert_eq!(desk.drawn().adjustments.len(), 1);
    assert!(desk.state.borrow().develop.drawn_guide.picture.is_some());
}

/// A photo whose corners are filled is not developed for a preview. A
/// refined mask over its own picture shows as after a click.
#[test]
fn a_refined_mask_shows_on_filled_corners() {
    let desk = Desk::new("corners");
    desk.app.set_geo_past_edge(true);
    desk.app.set_geo_fill_edge(true);
    assert!(desk.panel().geometry.fills_edge());
    desk.rest_on("Refined");
    assert!(desk.previews() && desk.asked().is_none());
    desk.rest_on("Refined and sharp");
    assert!(!desk.previews() && desk.asked().is_none());
}

/// The picture for the photo's own refined masks is asked of the worker
/// once, so one that comes while a preview's picture is up is kept.
#[test]
fn the_photos_mask_picture_is_kept_under_a_preview() {
    let desk = Desk::new("late");
    let Some(_card) = Card::of(&desk) else { return };
    let refines = || desk.state.borrow().develop.drawn_guide.picture.is_some();
    let generation = desk.picture().0;
    desk.rest_on("Sharp");
    desk.done(desk.asked().expect("sent for"));
    crate::panel::deliver::deliver(
        &desk.app,
        crate::worker::Outcome::MaskPicture {
            generation,
            picture: Some(Card::mask_picture()),
        },
    );
    assert!(desk.previews() && !refines(), "not the preview's");
    desk.leave();
    rest();
    assert_eq!(desk.picture().0, generation);
    assert!(refines());
}

/// The develop is not asked for while the photo's own is still being
/// made, and is once it is in.
#[test]
fn a_preview_waits_for_the_photo_s_own_develop() {
    let desk = Desk::new("waits");
    let Some(_card) = Card::of(&desk) else { return };
    desk.state.borrow_mut().develop.fills_pending = vec![7];
    desk.rest_on("Sharp");
    let _ = desk.drawn();
    assert_eq!(desk.asked(), None);
    desk.state.borrow_mut().develop.fills_pending.clear();
    let _ = desk.drawn();
    assert!(desk.asked().is_some());
}

/// A develop with a fill, the highlights, or the depth still to make is
/// not all of what a click gives, and a failed one is nothing: the photo's
/// own stays.
#[test]
fn a_develop_that_is_not_whole_shows_nothing() {
    let parts = [
        FillReport {
            pending: vec![7],
            ..Default::default()
        },
        FillReport {
            highlight_pending: true,
            ..Default::default()
        },
        FillReport {
            depth: DepthReport::Pending,
            ..Default::default()
        },
    ];
    for fills in parts {
        let desk = Desk::new("part");
        let Some(card) = Card::of(&desk) else { return };
        let own = card.up();
        desk.rest_on("Sharp");
        desk.deliver(desk.asked().unwrap(), [1.0; 3], fills);
        assert!(!desk.previews());
        assert_eq!(card.up(), own);
    }
    let desk = Desk::new("failed");
    let Some(_card) = Card::of(&desk) else { return };
    desk.rest_on("Sharp");
    crate::panel::deliver::deliver(
        &desk.app,
        crate::worker::Outcome::Failed {
            generation: desk.asked().unwrap(),
            message: "no".into(),
        },
    );
    assert!(!desk.app.get_preset_busy());
    assert!(!desk.previews());
}

/// Anything that moves on under a developed preview puts the photo's own
/// picture back: a slider, a history row, another photo.
#[test]
fn what_changes_under_a_developed_preview_puts_the_picture_back() {
    type Change = fn(&Desk);
    let changes: [(&str, Change); 4] = [
        ("a slider", |d| d.app.set_contrast(0.3)),
        ("a history row", |d| d.app.invoke_history_hovered(0)),
        ("the Original", |d| press(&d.app, "\\")),
        ("the crop", |d| d.app.set_crop_mode(true)),
    ];
    for (what, change) in changes {
        let desk = Desk::new("under");
        let Some(card) = Card::of(&desk) else { return };
        let own = card.up();
        desk.rest_on("White");
        desk.done(desk.asked().unwrap());
        assert!(desk.previews(), "{what}");
        change(&desk);
        let _ = desk.drawn();
        assert_eq!(card.up(), own, "{what}");
        assert_eq!(desk.picture().1, [1.0; 3], "{what}");
    }
    let desk = Desk::new("under-photo");
    let Some(card) = Card::of(&desk) else { return };
    let own = card.up();
    desk.rest_on("White");
    desk.done(desk.asked().unwrap());
    assert!(desk.previews());
    desk.app.invoke_select(1);
    assert_eq!(card.up(), own, "held until the next photo's");
    let kept = &desk.state.borrow().develop.preset_hover.developing;
    assert!(kept.made.is_none() && kept.under.is_none());
}

/// The card taking the kept pictures back under a developed preview has
/// the photo developed again once the preview is over.
#[test]
fn the_photo_is_developed_again_where_the_card_took_its_picture() {
    let desk = Desk::new("card");
    let Some(_card) = Card::of(&desk) else { return };
    desk.rest_on("White");
    desk.done(desk.asked().unwrap());
    assert!(desk.previews());
    let generation = desk.state.borrow().develop.generation;
    crate::panel::original::let_go_for_card(&mut desk.state.borrow_mut(), None, false);
    desk.leave();
    rest();
    assert!(!desk.previews());
    assert_eq!(desk.state.borrow().develop.generation, generation + 1);
}

/// A preset with a mask a model has yet to make shows nothing, and takes
/// down the preview of the row before it.
#[test]
fn a_preset_with_a_mask_to_make_shows_nothing() {
    let desk = Desk::new("whole");
    let (bright, subject) = (desk.at("Bright"), desk.at("Subject"));
    desk.point(bright);
    rest();
    assert!(desk.previews());
    desk.point(subject);
    rest();
    assert!(!desk.previews());
    assert_eq!(desk.asked(), None);
}

/// A favorite's two rows, one after the other in the list, are told
/// apart: moving from one to the other leaves the preview up.
#[test]
fn a_favorite_s_two_rows_are_told_apart() {
    let desk = Desk::new("favorite");
    // First of the names, so its rows are next to each other.
    let i = {
        let st = desk.state.borrow();
        let found = st.develop.presets.iter();
        let mut found = found.map(|e| e.preset.name.as_str());
        found.position(|n| n == "Bright").unwrap() as i32
    };
    desk.app.invoke_preset_favorite_toggled(i);
    time_passes(&desk.app);
    let rows = desk.rows("Bright");
    let [one, two] = &rows[..] else {
        panic!("{} rows", rows.len());
    };
    let (one, two) = (middle(one), middle(two));
    for at in [one, two, one] {
        desk.point(at);
        rest();
        wait(200);
        assert!(desk.previews());
    }
}

/// Each thing that moves on without the pointer ends the preview by the
/// next draw, and it does not come back with the list.
#[test]
fn what_changes_under_the_preview_ends_it() {
    type Change = fn(&Desk);
    let changes: [(&str, Change); 9] = [
        ("another photo", |d| d.app.invoke_select(1)),
        ("a slider", |d| d.app.set_contrast(0.3)),
        ("the panel put away", |d| d.app.set_left_hidden(true)),
        ("the section folded", |d| d.app.set_collapsed_presets(true)),
        ("the grid", |d| d.app.set_grid_open(true)),
        ("the crop", |d| d.app.set_crop_mode(true)),
        ("a dropper", |d| d.app.set_picking("White".into())),
        ("the Original", |d| {
            d.state.borrow_mut().develop.original.on = true;
        }),
        ("the list read again", |d| {
            refresh_presets(&mut d.state.borrow_mut(), &d.app);
        }),
    ];
    for (what, change) in changes {
        let desk = Desk::new("ends");
        desk.rest_on("Bright");
        assert!(desk.previews(), "{what}");
        change(&desk);
        let _ = desk.drawn();
        assert!(desk.state.borrow().develop.peek.is_none(), "{what}");
        rest();
        assert!(desk.state.borrow().develop.peek.is_none(), "{what}: later");
    }
}

/// The panel put away and brought back shows the photo's own edit, though
/// no row said the pointer left.
#[test]
fn the_list_back_on_the_screen_previews_nothing_by_itself() {
    let desk = Desk::new("back");
    desk.rest_on("Bright");
    desk.app.set_left_hidden(true);
    wait(20);
    desk.app.set_left_hidden(false);
    wait(300);
    assert!(!desk.previews());
}

/// A preset's menu opened over the list ends the preview.
#[test]
fn a_menu_ends_the_preview() {
    let desk = Desk::new("menu");
    desk.rest_on("Bright");
    assert!(desk.previews());
    let row = desk.rows("Bright").remove(0);
    row.mock_single_click(PointerEventButton::Right);
    rest();
    assert!(!desk.previews());
    press(&desk.app, Key::Escape);
}

/// A history row reached before the preview's leave is acted on keeps
/// its own state on show, and leaving it gives the photo back.
#[test]
fn a_history_row_takes_the_preview_s_place() {
    let desk = Desk::new("history");
    desk.app.set_contrast(0.3);
    let panel = desk.panel();
    crate::panel::edit::save_edit(&mut desk.state.borrow_mut(), panel.clone());
    crate::panel::history::show_history(&desk.state.borrow(), &desk.app);
    desk.rest_on("Bright");
    assert!(desk.previews());
    desk.leave();
    desk.app.invoke_history_hovered(1);
    let row = desk.drawn();
    assert_eq!(row.light.tone.contrast, Edit::default().light.tone.contrast);
    assert_eq!(row.light.exposure, 0.0, "the row's and not the preset's");
    rest();
    assert_eq!(desk.drawn(), row, "the preset's leave does not end it");
    desk.app.invoke_history_hovered(-1);
    assert_eq!(desk.drawn(), panel);
}

/// A lens's squeeze shown and taken back leaves the zoom and the place in
/// the photo as they were.
#[test]
fn the_view_comes_back_where_it_was() {
    let desk = Desk::new("view");
    let mut squeezed = desk.panel();
    squeezed.geometry.desqueeze = 1.33;
    let of = |st: &State| (st.develop.image_size, st.develop.center, st.develop.zoom);
    let mut st = desk.state.borrow_mut();
    st.develop.zoom = 2.0;
    st.develop.center = (1200.0, 900.0);
    let before = of(&st);
    keep_view(&mut st);
    st.develop.peek = Some(squeezed);
    st.develop.preset_hover.preview = Some(Preview {
        frame: st.current,
        panel: desk.panel_of(&st),
        generation: st.develop.generation,
    });
    // As the draw lays the squeezed frame out.
    st.develop.image_size = (7980, 4000);
    st.develop.center = (1596.0, 900.0);
    end(&mut st, &desk.app);
    assert_eq!(of(&st), before);
}

/// A preset that replaces the photo's masks leaves the raster a model
/// made for one of them, so the photo comes back with its mask and asks
/// no model again.
#[test]
fn the_photo_s_own_mask_outlives_a_preview_without_it() {
    let desk = Desk::new("masks");
    let own = {
        let mut st = desk.state.borrow_mut();
        let mut edit = read_edit(&desk.app, &st.develop.edit, None);
        edit.adjustments = vec![mask_of(3, Shape::Subject {})];
        let raster = Arc::new(greycard_edit::brush::Raster::new(2.0 / 3.0));
        let learned = &mut st.develop.learned;
        learned.insert((3, 0), (Shape::Subject {}, raster));
        crate::panel::edit::show_edit(&st, &edit, &desk.app, None);
        st.develop.edit = edit.clone();
        edit
    };
    desk.rest_on("Edge");
    let shown = desk.drawn();
    assert_eq!(shown.adjustments.len(), 1, "the preset's in its place");
    assert_ne!(shown.adjustments, own.adjustments);
    let mut st = desk.state.borrow_mut();
    crate::panel::mask::bake_drawn(&mut st, &shown, 2.0 / 3.0, None);
    end(&mut st, &desk.app);
    let (_, wants) = crate::panel::mask::bake_drawn(&mut st, &own, 2.0 / 3.0, None);
    assert!(wants.is_empty(), "nothing asked of the model again");
    drop(st);
    // One that keeps the photo's masks is drawn with them.
    desk.rest_on("Bright");
    assert_eq!(desk.drawn().adjustments, own.adjustments);
}

impl Desk {
    fn panel_of(&self, st: &State) -> Edit {
        read_edit(&self.app, &st.develop.edit, st.develop.target)
    }
}
