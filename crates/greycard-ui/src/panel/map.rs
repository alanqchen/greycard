//! The Map module (§759): the frames listed with a position, as pins on
//! a map drawn on the window's own device.
//!
//! The map ([`greycard_map::MapView`]) is made the first time the
//! module is shown, once the window has said which device it draws on
//! ([`device_ready`]) and how big the map is. It draws on a thread of
//! its own and wakes the window, which takes the newest frame as the
//! sheet's picture ([`pump`]). The pins are the rows of the list (the
//! folder or collection, the filter applied) whose files have a
//! position, each pin's id its row, so a click on one is a click on
//! that row. A position is the index's where the file has a row there,
//! else read from the file itself on a thread of its own (a folder
//! opened outside the library's roots has no rows) and kept by path.
//!
//! Nothing is asked of the network until the user agrees to a tile
//! host on the card the sheet shows (§3.6); until then the map is the
//! base built into the binary.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use greycard_map::provider::Style;
use greycard_map::{Camera, Gps, Gpu, MapView, Net, Photo, PinImage, Provider, Theme, View};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::filter;
use crate::settings::Settings;
use crate::{App, Shared, State, tr};
use greycard_gpu::wgpu;

mod consent;
mod lookup;
mod mini;
mod pins;
mod place;
mod positions;
mod select;
pub(crate) use lookup::names_follow;
mod seek;
mod settings;
mod stack;
mod usage;
pub(crate) use mini::show as show_mini;
use pins::{fit, keep_camera, pins};
pub(crate) use pins::{refresh_faded, show_pins};
pub(crate) use place::any_by_hand;
pub(crate) use positions::{
    Reach, file_position, known_position, located, refresh_positions, show_located,
};
pub(crate) use seek::go_to;
use select::{choose_rows, clicked, lassoed};

/// What the map keeps across runs, in the settings file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    /// Whose tiles the map draws: "" until the user has chosen,
    /// "offline", or a provider's id ("free", "maptiler"),
    /// whose key, if it takes one, is in the credential store and never
    /// here.
    pub(crate) tiles: String,
    /// Each provider agreed to, by id, and the revision of its terms
    /// agreed to ([`Provider::terms_revised`]): a later one asks again.
    pub(crate) agreed: std::collections::BTreeMap<String, String>,
    /// The view last chosen: "street", "satellite", "hybrid" or
    /// "terrain"; one the provider has not is drawn as Street.
    pub(crate) view: String,
    /// The pins stay put: a press on one does not drag it (Ctrl+K).
    pub(crate) locked: bool,
    /// Where the map last looked, `[lat, lon, zoom]`: where it opens
    /// next run, while any of the photos shown is in view there.
    pub(crate) camera: Option<[f64; 3]>,
    /// The tile cache's limit, in megabytes.
    pub(crate) cache_mb: u32,
    /// The MapTiler plan its usage counts against (§1062): "" until the
    /// user picks, which counts as Free; "free", "flex" or "custom".
    pub(crate) plan: String,
    /// A Custom plan's requests a month, 0 for none given; kept when
    /// another plan is picked.
    pub(crate) plan_limit: u64,
    /// Before `tiles`: online maps on, and the provider chosen. Read
    /// from an older settings file by [`Kept::settled`], never written.
    #[serde(skip_serializing)]
    pub(crate) free: bool,
    #[serde(skip_serializing)]
    pub(crate) provider: String,
}

impl Kept {
    /// An older file's online switch as the choice it stood for: online
    /// maps on were the provider chosen, agreed to on the card or in
    /// Settings, so its terms as they are now.
    pub(crate) fn settled(mut self) -> Self {
        if self.tiles.is_empty() && self.free {
            let p = Provider::by_id(&self.provider).unwrap_or_else(Provider::free);
            self.agreed
                .insert(p.id.to_string(), p.terms_revised().to_string());
            self.tiles = p.id.to_string();
        }
        self.free = false;
        self.provider.clear();
        self
    }
}

impl Default for Kept {
    fn default() -> Self {
        Kept {
            tiles: String::new(),
            agreed: std::collections::BTreeMap::new(),
            view: "street".into(),
            locked: false,
            camera: None,
            cache_mb: DEFAULT_CACHE_MB,
            plan: String::new(),
            plan_limit: 0,
            free: false,
            provider: String::new(),
        }
    }
}

fn view_of(name: &str) -> View {
    match name {
        "satellite" => View::Satellite,
        "hybrid" => View::Hybrid,
        "terrain" => View::Terrain,
        _ => View::Street,
    }
}

fn view_name(view: View) -> &'static str {
    match view {
        View::Street => "street",
        View::Satellite => "satellite",
        View::Hybrid => "hybrid",
        View::Terrain => "terrain",
    }
}

/// The view drawn: the one chosen, or the provider's first where it
/// has no such map. The choice is kept, for a provider that has it.
fn shown_view(l: &Live) -> View {
    let view = view_of(&l.kept.view);
    if l.provider.draws(view) {
        view
    } else {
        l.provider.views.first().copied().unwrap_or(View::Street)
    }
}

/// The views the switcher offers: the provider's own list while its
/// maps are on; offline, the one plain map, and so no switcher.
fn offered(l: &Live) -> Vec<View> {
    if l.net.online() {
        l.provider.views.to_vec()
    } else {
        vec![View::Street]
    }
}

/// A view's name on the switcher.
fn view_label(view: View) -> String {
    match view {
        // The map's view: roads and places
        View::Street => tr!("Street"),
        // The map's view: aerial imagery
        View::Satellite => tr!("Satellite"),
        // The map's view: imagery with roads and labels
        View::Hybrid => tr!("Hybrid"),
        // The map's view: contours, hill shading and trails
        View::Terrain => tr!("Terrain"),
    }
    .to_string()
}

/// The view switcher: the provider's views, and the one drawn.
pub(super) fn show_views(app: &App) {
    let (shown, offered) = LIVE.with(|l| {
        let l = l.borrow();
        (shown_view(&l), offered(&l))
    });
    let model = |v: Vec<slint::SharedString>| slint::ModelRc::new(slint::VecModel::from(v));
    app.set_map_views(model(
        offered.iter().map(|&v| view_name(v).into()).collect(),
    ));
    app.set_map_view_labels(model(
        offered.iter().map(|&v| view_label(v).into()).collect(),
    ));
    app.set_map_view(view_name(shown).into());
}

/// The map's part of the window, kept beside it on the UI thread: the
/// map holds GPU textures and its wakes come here, so it is not in
/// `State`, which is saved and tested without one.
struct Live {
    gpu: Option<Gpu>,
    view: Option<MapView>,
    net: Net,
    provider: Provider,
    kept: Kept,
    /// The card was put away without a choice in this run (Escape, or
    /// Other providers…): asked again next run.
    declined: bool,
    /// The provider the prompt asks about, and whether for its terms'
    /// change.
    asking: Option<(&'static str, bool)>,
    /// Providers that turned the key kept for them down, this run.
    refused: std::collections::HashSet<&'static str>,
    /// What the chip's button does.
    chip: consent::Act,
    /// Why the chosen provider's maps aren't showing, when it's known.
    trouble: Option<consent::Trouble>,
    /// The provider is being asked why its tiles fail.
    probing: bool,
    /// The pins last given the map, hashed, so an unchanged list is not
    /// sent again.
    pins_hash: Option<u64>,
    /// Whether the map has been fitted to its pins since it was made.
    fitted: bool,
    /// The style the map draws, as (view, online) it was loaded for.
    styled: Option<(View, bool, Theme)>,
    /// The window's theme, light or dark, which the map's styles follow.
    theme: Theme,
    /// The window's accent, which a chosen pin is drawn in.
    accent: &'static str,
    /// The window's state, for what a wake or a loaded style does.
    state: std::rc::Weak<Shared>,
    /// Positions read from files with no row in the index, by path:
    /// `None` for a file read and found to have none.
    read: HashMap<PathBuf, Option<Gps>>,
    /// A read of files' positions is out.
    reading: bool,
    /// METADATA's Show on map asked for the chosen frames in view, done
    /// once the map has its pins.
    centre: bool,
    /// The row whose pin is being dragged, left off the map's pins
    /// while it is drawn at the pointer.
    lifted: Option<i64>,
    /// The lasso's points so far, in the map's logical pixels.
    lasso: Vec<(f64, f64)>,
    /// The user's own provider keys: the platform's credential store, or
    /// in a test one of the process's own.
    keys: greycard_map::Keys,
    /// The provider chosen has what it needs: no key wanted, or one kept.
    key_ready: bool,
    /// MapTiler's usage as last read, and what came of asking (§1062).
    meter: usage::Meter,
    /// The index's positions for the list's files, by row id, read when
    /// the list is built and after a pass: what the thumbnails' pin
    /// marks are read from, the map open or not.
    indexed: HashMap<i64, Gps>,
    /// While placing photos, the files the filter would show but for
    /// its "no position": their pins drawn faded, to show where the
    /// others are (§1047). Made when the list is.
    faded: Vec<usize>,
    /// The pins' pictures the map has been given since its style last
    /// loaded (§1050): drawn again when their photo's thumbnail comes or
    /// changes.
    pin_images: std::collections::HashSet<PinImage>,
    /// The pin or stack whose card is up (§1051), and the one the pointer is
    /// resting on, waiting to put its card up.
    stack: Option<stack::Stack>,
    stack_waiting: Option<Vec<i64>>,
    stack_timer: slint::Timer,
}

thread_local! {
    static LIVE: RefCell<Live> = RefCell::new(Live {
        gpu: None,
        view: None,
        net: Net::new(),
        provider: Provider::free(),
        kept: Kept::default(),
        declined: false,
        asking: None,
        refused: std::collections::HashSet::new(),
        chip: consent::Act::None,
        trouble: None,
        probing: false,
        pins_hash: None,
        fitted: false,
        styled: None,
        theme: Theme::Dark,
        accent: ACCENT,
        state: std::rc::Weak::new(),
        read: HashMap::new(),
        reading: false,
        centre: false,
        lifted: None,
        lasso: Vec::new(),
        keys: if cfg!(test) {
            greycard_map::Keys::in_memory()
        } else {
            greycard_map::Keys::system()
        },
        key_ready: true,
        meter: usage::Meter::default(),
        indexed: HashMap::new(),
        faded: Vec::new(),
        pin_images: std::collections::HashSet::new(),
        stack: None,
        stack_waiting: None,
        stack_timer: slint::Timer::default(),
    });
}

/// The window's device, from its first frame: what the map draws on.
pub(crate) fn device_ready(instance: &wgpu::Instance, device: &wgpu::Device, queue: &wgpu::Queue) {
    LIVE.with(|l| {
        l.borrow_mut().gpu = Some(Gpu {
            instance: instance.clone(),
            device: device.clone(),
            queue: queue.clone(),
        });
    });
}

/// How long the window's close waits for the map's thread to let the
/// map go. A frame takes a few milliseconds, and a slow one under a
/// tenth of a second.
const SHUT_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// The map, the device and the network let go of while the process
/// still runs: wgpu's device reaches thread-locals as it drops, which
/// are gone by the time this one's destructor runs, and the network's
/// thread is joined by its last holder as it drops, which panics if
/// that is this thread once the process is exiting (§1066). The map's
/// thread is waited for first, for a moment, since it holds both.
pub(crate) fn shut() {
    keep_camera();
    let (view, gpu) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        (l.view.take(), l.gpu.take())
    });
    if let Some(view) = view {
        view.close(SHUT_WAIT);
    }
    drop(gpu);
    mini::shut();
    LIVE.with(|l| l.borrow().net.shut());
}

/// The tile cache's limit unless the user sets one, in megabytes.
pub(crate) const DEFAULT_CACHE_MB: u32 = 512;

/// A faded pin's id: this and its file's index, above any row's
/// (§1047).
pub(crate) const FADED: i64 = 1_000_000_000;

/// The file a faded pin's id stands for.
pub(crate) fn faded_file(id: i64) -> Option<usize> {
    (id >= FADED).then(|| (id - FADED) as usize)
}

/// The pins a few pixels in from the map's edge when it is fitted.
const FIT_PAD: f64 = 48.0;
/// No closer than a street when fitted to one frame.
const FIT_MOST: f64 = 15.0;

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<crate::worker::Worker>) {
    place::install(app, state, worker);
    seek::install(app, state);
    lookup::install(app, state);
    let kept = Settings::load_untouched().map.settled();
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.kept = kept;
        l.state = Rc::downgrade(state);
    });
    app.set_map_view(LIVE.with(|l| l.borrow().kept.view.clone()).into());
    app.set_map_locked(LIVE.with(|l| l.borrow().kept.locked));
    set_theme(app, &app.get_theme());
    settings::install(app);
    consent::install(app);
    settings::apply(app);
    app.set_map_free_hosts(Provider::free().name.into());

    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_map_shown(move |shown| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if shown {
                consent::ask_card(&app);
                show_pins(&state.borrow(), &app);
            } else {
                keep_camera();
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_map_resized(move |w, h| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            resized(&app, w, h);
            show_pins(&state.borrow(), &app);
        });
    }
    {
        app.on_map_dragged(move |dx, dy| {
            with_view(|v| v.pan(f64::from(dx), f64::from(dy)));
        });
    }
    {
        // A key's zoom: about the map's middle.
        let app_weak = app.as_weak();
        app.on_map_zoom_key(move |by| {
            if let Some(app) = app_weak.upgrade() {
                stack::zoomed(&app);
            }
            with_view(|v| {
                let (w, h) = v.size();
                v.zoom_at(f64::from(w) / 2.0, f64::from(h) / 2.0, f64::from(by))
            });
        });
    }
    {
        let app_weak = app.as_weak();
        app.on_map_zoomed(move |x, y, by| {
            if let Some(app) = app_weak.upgrade() {
                stack::zoomed(&app);
            }
            with_view(|v| v.zoom_at(f64::from(x), f64::from(y), f64::from(by)));
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_map_clicked(move |x, y, ctrl, shift| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            clicked(&state, &app, f64::from(x), f64::from(y), ctrl, shift);
        });
    }
    stack::install(app, state, worker);
    {
        let app_weak = app.as_weak();
        app.on_map_view_picked(move |v| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            LIVE.with(|l| l.borrow_mut().kept.view = v.to_string());
            Settings::change(|s| s.map.view = v.to_string());
            show_views(&app);
            restyle(&app);
            if let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) {
                show_mini(&state.borrow(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_map_lassoed({
            let (state, app_weak) = (state.clone(), app.as_weak());
            move |x, y, phase, adding| {
                if let Some(app) = app_weak.upgrade() {
                    lassoed(&state, &app, f64::from(x), f64::from(y), phase, adding);
                }
            }
        });
        app.on_mini_map_resized({
            let (state, app_weak) = (state.clone(), app.as_weak());
            move |width| {
                let Some(app) = app_weak.upgrade() else {
                    return;
                };
                if (app.get_mini_map_width() - width).abs() >= 1.0 {
                    app.set_mini_map_width(width);
                    show_mini(&state.borrow(), &app);
                }
            }
        });
        app.on_map_centre_asked({
            let (state, app_weak) = (state.clone(), app.as_weak());
            move || {
                LIVE.with(|l| l.borrow_mut().centre = true);
                // Open already: no showing to wait for.
                if let Some(app) = app_weak.upgrade()
                    && app.get_map_open()
                {
                    show_pins(&state.borrow(), &app);
                }
            }
        });
        app.on_map_unplaced_asked({
            let state = state.clone();
            let app_weak = app.as_weak();
            move || {
                let Some(app) = app_weak.upgrade() else {
                    return;
                };
                let text = filter::with_placing(&state.borrow().views.filter.text);
                crate::panel::cull::set_filter_text(&state, &app, text, true);
            }
        });
        app.on_map_placing_done({
            let state = state.clone();
            let app_weak = app.as_weak();
            move || {
                let Some(app) = app_weak.upgrade() else {
                    return;
                };
                let text = filter::without_placing(&state.borrow().views.filter.text);
                crate::panel::cull::set_filter_text(&state, &app, text, true);
            }
        });
        app.on_map_fit_asked(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            fit(&state.borrow(), &app);
        });
    }
}

/// Runs `f` on the map, if there is one; a failure is logged.
pub(super) fn with_view(f: impl FnOnce(&mut MapView) -> greycard_map::Result<()>) {
    LIVE.with(|l| {
        if let Some(view) = &mut l.borrow_mut().view
            && let Err(e) = f(view)
        {
            tracing::warn!("map: {e}");
        }
    });
}

/// The map at the sheet's new size, made the first time.
fn resized(app: &App, w: f32, h: f32) {
    let ratio = app.window().scale_factor();
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    let made = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if let Some(view) = &mut l.view {
            if let Err(e) = view.resize(w, h, ratio) {
                tracing::warn!("map: resize: {e}");
            }
            return false;
        }
        let Some(gpu) = l.gpu.clone() else {
            return false;
        };
        let wake = waker(app);
        match MapView::new(gpu, w, h, ratio, &palette(&l), &l.net, wake) {
            Ok(mut view) => {
                let opening = l
                    .kept
                    .camera
                    .map_or(Camera::WORLD, |[lat, lon, zoom]| Camera { lat, lon, zoom });
                if let Err(e) = view.jump(opening) {
                    tracing::warn!("map: {e}");
                }
                // Told in a pump, with the map borrowed: what they do
                // waits for the pump to end.
                let app_weak = app.as_weak();
                let on: greycard_map::OnTiles = Box::new(move |news| {
                    let _ =
                        app_weak.upgrade_in_event_loop(move |app| consent::tiles_news(&app, news));
                });
                let app_weak = app.as_weak();
                let images: greycard_map::OnImages = Box::new(move |wanted| {
                    let _ = app_weak.upgrade_in_event_loop(move |app| images_wanted(&app, wanted));
                });
                view.watch(on, images);
                l.view = Some(view);
                l.styled = Some((View::Street, false, l.theme));
                true
            }
            Err(e) => {
                tracing::warn!("map: not made: {e}");
                false
            }
        }
    });
    if made {
        restyle(app);
    }
}

/// The pins' pictures the map asks for, drawn from their photos'
/// thumbnails: a stand-in for one not come yet, drawn again when it
/// comes ([`thumb_came`]).
fn images_wanted(app: &App, wanted: Vec<PinImage>) {
    let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) else {
        return;
    };
    let Ok(st) = state.try_borrow() else {
        return;
    };
    for which in wanted {
        draw_pin(&st, app, which, None);
    }
}

/// A thumbnail came or changed for cell `c`, turned so: the pins'
/// pictures of it the map holds, drawn again.
pub(crate) fn thumb_came(st: &State, app: &App, c: usize, turns: u8, flip: bool) {
    let held: Vec<PinImage> = LIVE.with(|l| {
        let l = l.borrow();
        l.pin_images
            .iter()
            .filter(|p| p.shows(c as i64))
            .copied()
            .collect()
    });
    for which in held {
        draw_pin(st, app, which, Some((c, turns, flip)));
    }
    if card_cell(st, app.get_map_stack_row()) == Some(c) {
        stack_picture(st, app, Some((turns, flip)));
    }
}

/// The cell a card's row (-1 for none) shows.
fn card_cell(st: &State, row: i32) -> Option<usize> {
    st.views.shown.get(usize::try_from(row).ok()?).copied()
}

/// A pin's or a stack's card's picture (§1052), made from its
/// thumbnail: the strip and the grid carry a row's picture only while
/// they have a cell for it, and the card is for any pin on the map.
pub(super) fn stack_picture(st: &State, app: &App, turned: Option<(u8, bool)>) {
    let c = card_cell(st, app.get_map_stack_row());
    let picture = c.and_then(|c| crate::panel::browser::picture_of(st, app, c, turned));
    app.set_map_stack_picture(picture.unwrap_or_default());
}

/// Pin picture `which` given the map, from its photos' thumbnails,
/// turned as the frames are, or cell `c`'s as `turned` says.
fn draw_pin(st: &State, app: &App, which: PinImage, turned: Option<(usize, u8, bool)>) {
    let picture = |key: i64| {
        let c = usize::try_from(key).ok()?;
        let (w, h, rgb) = st.views.thumb_base.get(c)?.as_ref()?;
        let (turns, flip) = match turned {
            Some((at, turns, flip)) if at == c => (turns, flip),
            _ => crate::panel::browser::thumb_turns(st, app, c),
        };
        Some(greycard_edit::geometry::turn_pixels(
            *w, *h, rgb, turns, flip,
        ))
    };
    let top = picture(which.key());
    let under = which.under().and_then(picture);
    fn photo(p: &Option<(u32, u32, Vec<u8>)>) -> Option<Photo<'_>> {
        p.as_ref().map(|(width, height, rgb)| Photo {
            width: *width,
            height: *height,
            rgb,
        })
    }
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let palette = palette(&l);
        let Some(view) = &mut l.view else {
            return;
        };
        if let Err(e) = view.set_pin_image(which, photo(&top), photo(&under), &palette) {
            tracing::warn!("map: a pin's picture: {e}");
            return;
        }
        l.pin_images.insert(which);
    });
}

/// What the map's wakes do: a pump on the window's thread.
fn waker(app: &App) -> greycard_map::Wake {
    let app_weak = app.as_weak();
    Arc::new(move || {
        let _ = app_weak.upgrade_in_event_loop(|app| pump(&app));
    })
}

/// The map pumped (§1066): the newest frame its thread finished, as the
/// sheet's picture, with the stack's card moved to match.
fn pump(app: &App) {
    let (frame, hover) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let Some(view) = l.view.as_mut() else {
            return (None, None);
        };
        (view.pump(), view.hover_answer())
    });
    if let Some(texture) = frame {
        stack::moved(app);
        match slint::Image::try_from(texture) {
            Ok(image) => app.set_map_picture(image),
            Err(e) => tracing::warn!("map: the frame was not taken: {e:?}"),
        }
    }
    if let Some(hit) = hover {
        place::hover_answered(app, &hit);
    }
}

/// The window's theme by its name ("Light", or one of the dark ones):
/// the map's styles drawn again to match.
pub(crate) fn set_theme(app: &App, name: &str) {
    let theme = if name == "Light" {
        Theme::Light
    } else {
        Theme::Dark
    };
    let accent = if name == "Lambda" {
        LAMBDA_ACCENT
    } else {
        ACCENT
    };
    let (moved, tinted) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        (
            std::mem::replace(&mut l.theme, theme) != theme,
            std::mem::replace(&mut l.accent, accent) != accent,
        )
    });
    if moved {
        restyle(app);
    } else if tinted {
        // The same style, its chosen pins' pictures drawn again.
        redraw_pins(app);
    }
    if (moved || tinted)
        && let Some(state) = LIVE.with(|l| l.borrow().state.upgrade())
    {
        show_mini(&state.borrow(), app);
    }
}

/// The window's accent (`Theme.accent`), and Lambda's: what a chosen
/// pin is drawn in.
const ACCENT: &str = "#6ea8ff";
const LAMBDA_ACCENT: &str = "#fb7e14";

/// The colours the map is drawn in: its theme's, the chosen pins in the
/// window's accent.
fn palette(l: &Live) -> greycard_map::style::Palette {
    greycard_map::style::Palette {
        chosen: l.accent,
        ..l.theme.palette()
    }
}

/// Every pin picture the map holds drawn again, as the colours changed.
fn redraw_pins(app: &App) {
    let Some(state) = LIVE.with(|l| l.borrow().state.upgrade()) else {
        return;
    };
    let Ok(st) = state.try_borrow() else {
        return;
    };
    let held: Vec<PinImage> = LIVE.with(|l| l.borrow().pin_images.iter().copied().collect());
    for which in held {
        draw_pin(&st, app, which, None);
    }
}

/// The style for the view chosen: the provider's while online, the
/// base alone otherwise. A host's style loads on a thread of its own,
/// and the pins go back on once it has.
fn restyle(app: &App) {
    let wanted = LIVE.with(|l| {
        let l = l.borrow();
        let view = shown_view(&l);
        let online = l.net.online() && l.key_ready;
        (l.styled != Some((view, online, l.theme))).then_some((view, online, l.theme))
    });
    let Some((view, online, theme)) = wanted else {
        return;
    };
    let (style, credit, mix, palette) = LIVE.with(|l| {
        let l = l.borrow();
        let palette = palette(&l);
        let (style, credit, mix) = match online.then(|| l.provider.style(view, theme)).flatten() {
            Some(style) => (style, l.provider.credits(view).join(" · "), l.provider.mix),
            None => (
                Style::Json(
                    serde_json::from_str(&greycard_map::style::offline(&palette))
                        .expect("the base is JSON"),
                ),
                String::new(),
                true,
            ),
        };
        (style, credit, mix, palette)
    });
    let app_weak = app.as_weak();
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let Some(map) = &l.view else {
            return;
        };
        map.prepare_style(style, palette, mix, move |prepared| {
            let _ = app_weak.upgrade_in_event_loop(move |app| {
                let done = prepared.and_then(|style| {
                    LIVE.with(|l| match &mut l.borrow_mut().view {
                        Some(view) => view.set_style(&style),
                        None => Ok(()),
                    })
                });
                match done {
                    Ok(()) => {
                        app.set_map_credit(credit.into());
                        consent::trouble(&app, None);
                    }
                    Err(e) => {
                        let e = greycard_map::redact(&e.to_string());
                        tracing::warn!("map: the style did not load: {e}");
                        consent::tiles_news(&app, greycard_map::TileNews::Failed);
                    }
                }
                // The style's frames source is new: the pins again,
                // their pictures asked for afresh.
                let state = LIVE.with(|l| {
                    let mut l = l.borrow_mut();
                    l.pins_hash = None;
                    l.pin_images.clear();
                    l.state.upgrade()
                });
                if let Some(state) = state {
                    show_pins(&state.borrow(), &app);
                }
            });
        });
        l.styled = Some((view, online, theme));
    });
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use greycard_map::style::Palette;
    use slint::Model;

    #[test]
    fn the_map_follows_the_window_s_theme() {
        let app = crate::testing::window(1);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
        set_theme(&app, "Light");
        assert_eq!(LIVE.with(|l| l.borrow().theme), Theme::Light);
        assert_eq!(
            LIVE.with(|l| l.borrow().theme.palette()).ground,
            Palette::LIGHT.ground
        );
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, ACCENT);
        // Lambda's map is the dark one, its chosen pins in its orange.
        set_theme(&app, "Lambda");
        assert_eq!(LIVE.with(|l| l.borrow().theme), Theme::Dark);
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, LAMBDA_ACCENT);
        set_theme(&app, "Charcoal");
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, ACCENT);
    }
    /// The switcher offers the provider's own views: MapTiler's four,
    /// the free maps' three, one offline (and so no switcher). A view
    /// chosen that a provider has not draws its first, and is kept for
    /// one that has it.
    #[test]
    fn the_switcher_offers_the_providers_own_views() {
        let app = crate::testing::window(1);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
        let views = |app: &App| -> Vec<String> {
            app.get_map_views().iter().map(|s| s.to_string()).collect()
        };
        LIVE.with(|l| {
            let mut l = l.borrow_mut();
            l.provider = Provider::maptiler();
            l.net.set_online(true);
            l.kept.view = "terrain".into();
        });
        show_views(&app);
        assert_eq!(views(&app), ["street", "satellite", "hybrid", "terrain"]);
        assert_eq!(app.get_map_view_labels().row_count(), 4);
        assert_eq!(app.get_map_view(), "terrain");
        LIVE.with(|l| l.borrow_mut().provider = Provider::free());
        show_views(&app);
        assert_eq!(views(&app), ["street", "satellite", "hybrid"]);
        assert_eq!(app.get_map_view(), "street");
        assert_eq!(LIVE.with(|l| l.borrow().kept.view.clone()), "terrain");
        LIVE.with(|l| l.borrow().net.set_online(false));
        show_views(&app);
        assert_eq!(views(&app), ["street"], "offline: the one plain map");
    }
}
