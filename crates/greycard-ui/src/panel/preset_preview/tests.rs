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
/// presets the viewport can draw, with others it cannot.
struct Desk {
    app: App,
    state: Rc<Shared>,
    _worker: Rc<Worker>,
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
            _worker: worker,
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

    /// The edit the next draw is under.
    fn drawn(&self) -> Edit {
        let panel = self.panel();
        let mut st = self.state.borrow_mut();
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

/// A preset that needs a develop, or a mask a model has yet to make,
/// shows nothing, not even the part the viewport could draw, and takes
/// down the preview of the row before it.
#[test]
fn a_preset_the_viewport_cannot_draw_whole_shows_nothing() {
    let desk = Desk::new("whole");
    let bright = desk.at("Bright");
    for name in DEVELOPED.into_iter().chain(["Subject"]) {
        let at = desk.at(name);
        desk.point(bright);
        rest();
        assert!(desk.previews());
        desk.point(at);
        rest();
        assert!(!desk.previews(), "{name}");
    }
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
