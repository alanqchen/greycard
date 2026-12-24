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
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use greycard_edit::meta::Place;
use greycard_map::provider::Style;
use greycard_map::{
    Camera, Gps, Gpu, Hit, MapView, Net, Photo, Pin, PinImage, Provider, Theme, View,
};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model};

use crate::filter;
use crate::panel::browser::{chosen_frames, show_set};
use crate::settings::Settings;
use crate::{App, Shared, State, tr};
use greycard_gpu::wgpu;

mod consent;
mod mini;
mod place;
mod places;
pub(crate) use places::names_follow;
mod seek;
mod settings;
mod stack;
mod usage;
pub(crate) use mini::show as show_mini;
pub(crate) use place::any_by_hand;
pub(crate) use seek::go_to;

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
    /// The MapTiler plan its usage counts against (§1038): "" until the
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
    /// MapTiler's usage as last read, and what came of asking (§1038).
    meter: usage::Meter,
    /// The index's positions for the list's files, by row id, read when
    /// the list is built and after a pass: what the thumbnails' pin
    /// marks are read from, the map open or not.
    indexed: HashMap<i64, Gps>,
    /// While placing photos, the files the filter would show but for
    /// its "no position": their pins drawn faded, to show where the
    /// others are (§1023). Made when the list is.
    faded: Vec<usize>,
    /// The pins' pictures the map has been given since its style last
    /// loaded (§1026): drawn again when their photo's thumbnail comes or
    /// changes.
    pin_images: std::collections::HashSet<PinImage>,
    /// The pin or stack whose card is up (§1027), and the one the pointer is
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

/// The map and the device let go of while the window's thread still
/// runs: mln-rs's session and wgpu's device each reach thread-locals as
/// they drop, which are gone by the time this one's destructor runs.
pub(crate) fn shut() {
    keep_camera();
    let (view, gpu) = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        (l.view.take(), l.gpu.take())
    });
    drop(view);
    drop(gpu);
    mini::shut();
}

/// The tile cache's limit unless the user sets one, in megabytes.
pub(crate) const DEFAULT_CACHE_MB: u32 = 512;

/// A faded pin's id: this and its file's index, above any row's
/// (§1023).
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
    places::install(app, state);
    let kept = Settings::load_untouched().map.settled();
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.kept = kept;
        l.state = Rc::downgrade(state);
    });
    app.set_map_view(LIVE.with(|l| l.borrow().kept.view.clone()).into());
    app.set_map_locked(LIVE.with(|l| l.borrow().kept.locked));
    set_theme(app);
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

/// A pin's or a stack's card's picture (§1028), made from its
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

/// The map pumped (§1042): the newest frame it finished, as the sheet's
/// picture, and the next pump set for when the map moves on its own.
fn pump(app: &App) {
    let pumped = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let view = l.view.as_mut()?;
        let pumped = view.pump();
        if let Some(summary) = view.timing() {
            tracing::info!("map: frames on the window's thread: {summary}");
        }
        match pumped {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::warn!("map: {e}");
                None
            }
        }
    });
    let Some(pumped) = pumped else {
        return;
    };
    if let Some(at) = pumped.again {
        again(app, at);
    }
    if let Some(texture) = pumped.frame {
        stack::moved(app);
        match slint::Image::try_from(texture) {
            Ok(image) => app.set_map_picture(image),
            Err(e) => tracing::warn!("map: the frame was not taken: {e:?}"),
        }
    }
}

thread_local! {
    /// The pump set for when the map moves on its own, and when.
    static AGAIN: RefCell<(slint::Timer, Option<std::time::Instant>)> =
        RefCell::new((slint::Timer::default(), None));
}

/// A pump at `at`, unless one is set sooner.
fn again(app: &App, at: std::time::Instant) {
    AGAIN.with(|a| {
        let mut a = a.borrow_mut();
        if a.0.running() && a.1.is_some_and(|set| set <= at) {
            return;
        }
        a.1 = Some(at);
        let app_weak = app.as_weak();
        a.0.start(
            slint::TimerMode::SingleShot,
            at.saturating_duration_since(std::time::Instant::now()),
            move || {
                AGAIN.with(|a| a.borrow_mut().1 = None);
                if let Some(app) = app_weak.upgrade() {
                    pump(&app);
                }
            },
        );
    });
}

/// The map drawn to match the window's theme: light or dark as the
/// palette in force says it is (`Theme.light`), its chosen pins in
/// that palette's accent. Asked of the palette and never of the
/// theme's name, so a theme from a file is followed as a built-in one.
pub(crate) fn set_theme(app: &App) {
    let window = app.global::<crate::Theme>();
    let theme = if window.get_light() {
        Theme::Light
    } else {
        Theme::Dark
    };
    let accent = window.get_accent();
    let accent = interned(format!(
        "#{:02x}{:02x}{:02x}",
        accent.red(),
        accent.green(),
        accent.blue()
    ));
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

/// The built-in themes' accent (`Theme.accent`), and Lambda's: what a
/// chosen pin is drawn in until the window's theme is asked.
const ACCENT: &str = "#6ea8ff";
#[cfg(test)]
const LAMBDA_ACCENT: &str = "#fb7e14";

/// An accent's text for as long as the program runs, as the map's
/// palette holds its colors: one kept for each accent ever in force,
/// which is as many as the themes tried in a run.
fn interned(hex: String) -> &'static str {
    thread_local! {
        static KEPT: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    if hex == ACCENT {
        return ACCENT;
    }
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some(found) = kept.iter().find(|k| **k == hex) {
            return *found;
        }
        let leaked: &'static str = Box::leak(hex.into_boxed_str());
        kept.push(leaked);
        leaked
    })
}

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

/// The index's positions for the files of the list, read again: at the
/// list's build, and after a pass of the index's.
pub(crate) fn refresh_positions(st: &State) {
    let mut ids: Vec<i64> = st.views.index_ids.iter().flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    let indexed = match &st.views.index_reader {
        Some(lib) if !ids.is_empty() => lib.gps_of(&ids).unwrap_or_else(|e| {
            tracing::warn!("map: positions: {e}");
            HashMap::new()
        }),
        _ => HashMap::new(),
    };
    LIVE.with(|l| l.borrow_mut().indexed = indexed);
}

/// Whether cell `c`'s frame has a position, as far as is known: put on
/// it by hand, else the camera's from the index or a read of the file.
pub(crate) fn located(st: &State, c: usize) -> bool {
    known_position(st, c).is_some()
}

/// Where cell `c`'s frame was taken, as far as is known without reading
/// a file: put on it by hand, else the camera's from the index or a
/// read the map already made.
pub(crate) fn known_position(st: &State, c: usize) -> Option<Gps> {
    file_position(st, st.cells.get(c)?.file)
}

/// [`known_position`] by file.
fn file_position(st: &State, file: usize) -> Option<Gps> {
    match st.sidecars.get(file).and_then(|s| s.meta.position) {
        Some(Place::At(at)) => Some(at.into()),
        Some(Place::Withheld) => None,
        None => LIVE.with(|l| {
            let l = l.borrow();
            st.views
                .index_ids
                .get(file)
                .copied()
                .flatten()
                .and_then(|id| l.indexed.get(&id).copied())
                .or_else(|| l.read.get(st.files.get(file)?).copied().flatten())
        }),
    }
}

/// Every row's pin mark put out again, where it moved.
pub(crate) fn show_located(st: &State, app: &App) {
    let model = app.get_thumbs();
    for (row, &c) in st.views.shown.iter().enumerate() {
        let want = located(st, c);
        if let Some(mut t) = model.row_data(row)
            && t.located != want
        {
            t.located = want;
            model.set_row_data(row, t);
        }
    }
}

/// The rows' pins: every row of the list whose file has a position, its
/// id the row, chosen as the row is. Files neither in the index nor
/// read yet are sent to be read, and come in a later call.
fn pins(st: &State, app: &App) -> Vec<Pin> {
    placed(st, app).0
}

/// [`pins`], and for each row of the list whether it is known to have
/// no position (a file still being read is not).
fn placed(st: &State, app: &App) -> (Vec<Pin>, Vec<bool>) {
    let mut unplaced = vec![false; st.views.shown.len()];
    let files: Vec<(usize, usize)> = st
        .views
        .shown
        .iter()
        .enumerate()
        .filter_map(|(row, &c)| Some((row, st.cells.get(c)?.file)))
        .collect();
    let id_of = |file: usize| st.views.index_ids.get(file).copied().flatten();
    let indexed: HashMap<i64, Gps> = match &st.views.index_reader {
        Some(lib) => {
            let mut ids: Vec<i64> = files.iter().filter_map(|&(_, f)| id_of(f)).collect();
            ids.sort_unstable();
            ids.dedup();
            lib.gps_of(&ids).unwrap_or_else(|e| {
                tracing::warn!("map: positions: {e}");
                HashMap::new()
            })
        }
        None => HashMap::new(),
    };
    let chosen = chosen_frames(st);
    let mut unread = Vec::new();
    let pins: Vec<Pin> = LIVE.with(|l| {
        let l = l.borrow();
        files
            .iter()
            .filter_map(|&(row, file)| {
                // The sidecar in hand has the last word: a position set
                // or removed by hand there, before the index has it.
                let hand = st.sidecars.get(file).and_then(|s| s.meta.position);
                let at = match (
                    hand,
                    id_of(file).filter(|_| st.views.index_reader.is_some()),
                ) {
                    (Some(Place::At(at)), _) => Some(at.into()),
                    (Some(Place::Withheld), _) => None,
                    (None, Some(id)) => indexed.get(&id).copied(),
                    (None, None) => {
                        let path = st.files.get(file)?;
                        match l.read.get(path) {
                            Some(at) => *at,
                            None => {
                                unread.push(path.clone());
                                return None;
                            }
                        }
                    }
                };
                let Some(at) = at else {
                    unplaced[row] = true;
                    return None;
                };
                Some(Pin {
                    id: row as i64,
                    key: st.views.shown[row] as i64,
                    at,
                    selected: chosen.binary_search(&st.views.shown[row]).is_ok(),
                    current: st.current == Some(st.views.shown[row]),
                    faded: false,
                })
            })
            .collect()
    });
    if !unread.is_empty() {
        read_later(app, unread);
    }
    // While placing, the others the filter would show, faded.
    let faded = LIVE.with(|l| l.borrow().faded.clone());
    let pins = pins.into_iter().chain(faded.into_iter().filter_map(|file| {
        Some(Pin {
            id: FADED + file as i64,
            key: file as i64,
            at: file_position(st, file)?,
            selected: false,
            current: false,
            faded: true,
        })
    }));
    let lifted = LIVE.with(|l| l.borrow().lifted);
    let pins: Vec<Pin> = pins.filter(|p| Some(p.id) != lifted).collect();
    (pins, unplaced)
}

/// While the filter asks for the frames with no position, the files it
/// would show without that, and doesn't: placed already, drawn faded
/// for where they are (§1023). Made with the list, as the index's answer
/// costs a query.
pub(crate) fn refresh_faded(st: &State) {
    let faded = if filter::placing(&st.views.filter.text) {
        let mut others = st.views.filter.clone();
        others.text = filter::without_placing(&others.text);
        let index = crate::library::index_pass_of(st, &others, false);
        let frames: Vec<filter::Frame<'_>> = st
            .files
            .iter()
            .zip(&st.sidecars)
            .enumerate()
            .map(|(i, (path, s))| filter::Frame {
                path,
                meta: &s.meta,
                index: index.get(i).copied().unwrap_or(true),
            })
            .collect();
        let shown: std::collections::HashSet<usize> = st
            .views
            .shown
            .iter()
            .filter_map(|&c| st.cells.get(c).map(|cell| cell.file))
            .collect();
        others
            .apply(&frames)
            .into_iter()
            .filter(|f| !shown.contains(f))
            .collect()
    } else {
        Vec::new()
    };
    LIVE.with(|l| l.borrow_mut().faded = faded);
}

/// The position read from the file at `path` for the map, when the
/// map has read it: for a file the index has no row for yet.
pub(crate) fn read_position(path: &std::path::Path) -> Option<Gps> {
    LIVE.with(|l| l.borrow().read.get(path).copied().flatten())
}

/// Where the files on disk say `path` was taken: another tool's word
/// in the XMP beside it, else the camera's in the file. A read of both,
/// so not on the window's thread for a list of them.
fn on_disk(path: &Path) -> Option<Gps> {
    greycard_edit_io::xmp::gps_beside(path)
        .map(Gps::from)
        .or_else(|| greycard_library::gps_of_path(path))
}

/// Reads `paths`' positions on a thread of its own, then shows the pins
/// again. One read at a time; what a later call finds unread waits for
/// the next.
fn read_later(app: &App, mut paths: Vec<PathBuf>) {
    if LIVE.with(|l| std::mem::replace(&mut l.borrow_mut().reading, true)) {
        return;
    }
    paths.sort();
    paths.dedup();
    let app_weak = app.as_weak();
    std::thread::spawn(move || {
        let read: Vec<(PathBuf, Option<Gps>)> = paths
            .into_iter()
            .map(|p| {
                let at = on_disk(&p);
                (p, at)
            })
            .collect();
        let _ = app_weak.upgrade_in_event_loop(move |app| {
            let state = LIVE.with(|l| {
                let mut l = l.borrow_mut();
                l.reading = false;
                l.read.extend(read);
                l.state.upgrade()
            });
            // The rows' GPS too, which read these when the index
            // has not.
            if let Some(state) = state {
                crate::panel::words::show_frame_words(&state.borrow(), &app);
                show_located(&state.borrow(), &app);
            }
        });
    });
}

fn hash_of(pins: &[Pin]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in pins {
        (
            p.id,
            p.at.lat.to_bits(),
            p.at.lon.to_bits(),
            p.selected,
            p.current,
        )
            .hash(&mut h);
    }
    h.finish()
}

/// The list's pins on the map, while it is shown: after the list or the
/// selection changes. The first time there are pins, the map is fitted
/// to them.
pub(crate) fn show_pins(st: &State, app: &App) {
    let placing = filter::placing(&st.views.filter.text);
    if app.get_map_placing() != placing {
        app.set_map_placing(placing);
    }
    if !app.get_map_open() || LIVE.with(|l| l.borrow().view.is_none()) {
        return;
    }
    let (pins, unplaced) = placed(st, app);
    stack::kept(app, &pins);
    stack::show(st, app);
    let chosen_placed = pins.iter().any(|p| p.selected);
    if app.get_map_chosen_placed() != chosen_placed {
        app.set_map_chosen_placed(chosen_placed);
    }
    let count = unplaced.iter().filter(|&&u| u).count() as i32;
    if app.get_map_unplaced_count() != count {
        app.set_map_unplaced_count(count);
    }
    let now = app.get_map_unplaced();
    if now.row_count() != unplaced.len() || now.iter().zip(&unplaced).any(|(a, &b)| a != b) {
        app.set_map_unplaced(slint::ModelRc::new(slint::VecModel::from(unplaced)));
    }
    let hash = hash_of(&pins);
    let fit_now = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if l.pins_hash == Some(hash) {
            return false;
        }
        l.pins_hash = Some(hash);
        if let Some(view) = &mut l.view
            && let Err(e) = view.set_pins(&pins)
        {
            tracing::warn!("map: pins: {e}");
        }
        let first = !l.fitted && !pins.is_empty();
        l.fitted |= first;
        // Where the last run left the map, while it shows any of these.
        first
            && !(l.kept.camera.is_some() && l.view.as_ref().is_some_and(|v| any_in_view(v, &pins)))
    });
    let reading = LIVE.with(|l| l.borrow().reading);
    app.set_map_note(
        if pins.is_empty() && !st.views.shown.is_empty() && !reading {
            // Over the map: no photo in the folder or collection has a position
            tr!("None of these photos has a position").into()
        } else {
            "".into()
        },
    );
    // Show on map: the chosen frames' pins in view, in place of the
    // first fit to them all. None of them placed: the map as it was,
    // the frames chosen for a drag from the strip.
    // Positions still being read wait for them.
    if LIVE.with(|l| l.borrow().centre) {
        let chosen: Vec<_> = pins.iter().filter(|p| p.selected).map(|p| p.at).collect();
        if !chosen.is_empty() || !reading {
            LIVE.with(|l| l.borrow_mut().centre = false);
        }
        if !chosen.is_empty() {
            fit_to(&chosen);
            return;
        }
    }
    if fit_now {
        fit(st, app);
    }
}

/// Whether any of `pins` is drawn inside `view`.
fn any_in_view(view: &MapView, pins: &[Pin]) -> bool {
    let (w, h) = view.size();
    pins.iter().any(|p| {
        view.point_of(p.at).is_ok_and(|(x, y)| {
            (0.0..f64::from(w)).contains(&x) && (0.0..f64::from(h)).contains(&y)
        })
    })
}

/// Where the map looks now, kept for the next run.
fn keep_camera() {
    let camera = LIVE.with(|l| l.borrow().view.as_ref().and_then(|v| v.camera().ok()));
    let Some(c) = camera else {
        return;
    };
    let kept = Some([c.lat, c.lon, c.zoom]);
    LIVE.with(|l| l.borrow_mut().kept.camera = kept);
    Settings::change(|s| s.map.camera = kept);
}

/// Every pin in view.
fn fit(st: &State, app: &App) {
    let points: Vec<_> = pins(st, app).iter().map(|p| p.at).collect();
    fit_to(&points);
}

/// `points` in view.
fn fit_to(points: &[Gps]) {
    let (w, h) = LIVE.with(|l| l.borrow().view.as_ref().map_or((0, 0), MapView::size));
    if let Some(camera) = Camera::fitting(points, f64::from(w), f64::from(h), FIT_PAD, FIT_MOST) {
        with_view(|v| v.jump(camera));
    }
}

/// `rows` chosen, the first of them open; `adding` to the chosen ones
/// already, as Ctrl or Shift has a click.
fn choose_rows(state: &Rc<Shared>, app: &App, rows: &[i64], adding: bool) {
    let Some(&first) = rows.first() else {
        return;
    };
    // Nothing chosen to add to (the bare map clicked): the first of
    // them opens, as without Ctrl.
    let adding = adding && state.borrow().current.is_some();
    if !adding {
        app.invoke_frame_clicked(first as i32, false, false);
    }
    let mut st = state.borrow_mut();
    // A faded pin's frame isn't in the list, so isn't chosen.
    let mut cells: Vec<usize> = rows
        .iter()
        .filter(|&&r| r < FADED)
        .filter_map(|&r| st.views.shown.get(r as usize).copied())
        .collect();
    if adding {
        cells.extend(chosen_frames(&st));
    }
    cells.sort_unstable();
    cells.dedup();
    st.views.picked = cells;
    show_set(&mut st, app);
}

/// A lasso drawn on the map, `x`, `y` its newest point: begun (0),
/// drawn on (1), or closed (2), when every pin inside it is chosen
/// and the lasso is put away, so the next drag moves the map again.
fn lassoed(state: &Rc<Shared>, app: &App, x: f64, y: f64, phase: i32, adding: bool) {
    let points = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        if phase == 0 {
            l.lasso.clear();
        }
        l.lasso.push((x, y));
        if phase == 2 {
            std::mem::take(&mut l.lasso)
        } else {
            l.lasso.clone()
        }
    });
    if phase != 2 {
        let mut path = String::new();
        for (i, (x, y)) in points.iter().enumerate() {
            path.push_str(&format!(
                "{} {x:.1} {y:.1} ",
                if i == 0 { 'M' } else { 'L' }
            ));
        }
        if points.len() > 2 {
            path.push('Z');
        }
        app.set_map_lasso_path(path.into());
        return;
    }
    app.set_map_lasso_path("".into());
    app.set_map_lasso(false);
    let caught: Vec<i64> = {
        let st = state.borrow();
        let pins = pins(&st, app);
        LIVE.with(|l| {
            let l = l.borrow();
            let Some(view) = &l.view else {
                return Vec::new();
            };
            pins.iter()
                .filter(|p| {
                    view.point_of(p.at)
                        .is_ok_and(|at| greycard_map::inside(&points, at))
                })
                .map(|p| p.id)
                .collect()
        })
    };
    if !caught.is_empty() {
        choose_rows(state, app, &caught, adding);
    }
}

/// A click on the map: a pin's row clicked as the grid's would be, a
/// cluster's rows chosen with the first of them open, the bare map the
/// set let go of.
fn clicked(state: &Rc<Shared>, app: &App, x: f64, y: f64, ctrl: bool, shift: bool) {
    let hit = LIVE.with(|l| l.borrow_mut().view.as_mut().map(|v| v.hit(x, y)));
    match hit {
        // A faded pin's frame isn't in the list: a click on it chooses
        // nothing.
        Some(Ok(Hit::Pin(id))) if id >= FADED => {}
        Some(Ok(Hit::Pin(row))) if ctrl || shift => {
            stack::end(app);
            app.invoke_frame_clicked(row as i32, ctrl, shift);
        }
        // A lone pin is a stack of one: a second click on it chosen
        // pins its card up.
        Some(Ok(Hit::Pin(row))) => stack::clicked(state, app, vec![row], false),
        Some(Ok(Hit::Cluster(rows))) => stack::clicked(state, app, rows, ctrl || shift),
        Some(Ok(Hit::Nothing)) => {
            stack::end(app);
            bare_clicked(state, app, ctrl, shift);
        }
        None => {}
        Some(Err(e)) => tracing::warn!("map: hit: {e}"),
    }
}

/// A plain click on the bare map: nothing chosen any more, no pin lit
/// and no frame open (in culling, whose panel is no frame's, the set
/// back to the frame on screen, as Escape has it).
fn bare_clicked(state: &Rc<Shared>, app: &App, ctrl: bool, shift: bool) {
    if ctrl || shift {
        return;
    }
    let mut st = state.borrow_mut();
    if st.culling.cull.is_some() {
        drop(st);
        if app.get_set_count() > 1 {
            app.invoke_set_collapsed();
        }
        return;
    }
    crate::panel::browser::deselect(&mut st, app);
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use greycard_map::style::Palette;

    #[test]
    fn the_map_follows_the_window_s_theme() {
        let app = crate::testing::window(1);
        let (_state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
        app.set_theme("Light".into());
        set_theme(&app);
        assert_eq!(LIVE.with(|l| l.borrow().theme), Theme::Light);
        assert_eq!(
            LIVE.with(|l| l.borrow().theme.palette()).ground,
            Palette::LIGHT.ground
        );
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, ACCENT);
        // Lambda's map is the dark one, its chosen pins in its orange.
        app.set_theme("Lambda".into());
        set_theme(&app);
        assert_eq!(LIVE.with(|l| l.borrow().theme), Theme::Dark);
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, LAMBDA_ACCENT);
        app.set_theme("Charcoal".into());
        set_theme(&app);
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, ACCENT);
        // A theme from a file: light as its palette says, whatever it
        // is called, and its own accent on the chosen pins.
        let paper = crate::themes::derived(&crate::themes::Seeds {
            background: [0xe8, 0xe4, 0xdc, 255],
            accent: [0xb5, 0x53, 0x2a, 255],
            light: true,
        });
        crate::panel::themes::apply(&app, &paper);
        set_theme(&app);
        assert_eq!(LIVE.with(|l| l.borrow().theme), Theme::Light);
        assert_eq!(LIVE.with(|l| palette(&l.borrow())).chosen, "#b5532a");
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

#[cfg(test)]
mod chosen_tests {
    use super::*;
    use crate::panel::browser::chosen_frames;
    use crate::testing::{folder, settle, state_for, window};

    /// Frames `0..n` of `folder(n)` listed, the first open and the
    /// first two chosen, the launch's own open done.
    fn listed(n: usize) -> (App, Rc<Shared>) {
        let app = window(n);
        let (state, _worker) = state_for(&app, folder(n));
        state.borrow_mut().launch.setup_ran = true;
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
        }
        (app, state)
    }

    fn chosen_rows(app: &App) -> Vec<usize> {
        let model = app.get_thumbs();
        (0..model.row_count())
            .filter(|&r| model.row_data(r).is_some_and(|t| t.chosen))
            .collect()
    }

    /// The lasso button readies one lasso: drawn and closed, it is put
    /// away, and the next drag moves the map.
    #[test]
    fn a_lasso_drawn_puts_the_lasso_away() {
        let (app, _state) = listed(3);
        app.set_map_lasso(true);
        app.invoke_map_lassoed(10.0, 10.0, 0, false);
        app.invoke_map_lassoed(60.0, 10.0, 1, false);
        app.invoke_map_lassoed(60.0, 60.0, 1, false);
        assert!(app.get_map_lasso(), "still on while it is drawn");
        assert!(!app.get_map_lasso_path().is_empty());
        app.invoke_map_lassoed(10.0, 60.0, 2, false);
        assert!(!app.get_map_lasso());
        assert!(app.get_map_lasso_path().is_empty());
    }

    #[test]
    fn a_click_on_the_bare_map_chooses_nothing_and_keeps_the_edit() {
        let (app, state) = listed(3);
        app.set_exposure(0.7);
        bare_clicked(&state, &app, true, false);
        assert_eq!(state.borrow().current, Some(0), "Ctrl adds nothing");
        bare_clicked(&state, &app, false, false);
        let st = state.borrow();
        assert_eq!(st.current, None);
        assert_eq!(chosen_frames(&st), Vec::<usize>::new());
        assert_eq!(chosen_rows(&app), Vec::<usize>::new());
        assert_eq!(app.get_selected(), -1);
        assert_eq!(app.get_file_name(), "");
        assert_eq!(
            st.sidecars[0].current().light.exposure,
            0.7,
            "the edit left is saved"
        );
    }

    #[test]
    fn an_arrow_from_nothing_chosen_lands_on_an_end() {
        let (app, state) = listed(3);
        bare_clicked(&state, &app, false, false);
        app.invoke_step(1, false);
        assert_eq!(state.borrow().current, Some(0));
        bare_clicked(&state, &app, false, false);
        app.invoke_step(-1, false);
        assert_eq!(state.borrow().current, Some(2));
    }

    #[test]
    fn a_view_of_one_photo_with_nothing_chosen_opens_the_first() {
        let (app, state) = listed(3);
        app.set_grid_open(true);
        app.set_map_open(true);
        settle(&app);
        bare_clicked(&state, &app, false, false);
        // Develop, by whatever way.
        app.set_grid_open(false);
        settle(&app);
        assert_eq!(state.borrow().current, Some(0));
        assert_eq!(app.get_selected(), 0);
        // The loupe's Cull.
        app.set_grid_open(true);
        settle(&app);
        bare_clicked(&state, &app, false, false);
        app.invoke_cull_asked();
        assert_eq!(state.borrow().current, Some(0));
    }

    #[test]
    fn a_cluster_added_to_nothing_chosen_is_chosen_whole() {
        let (app, state) = listed(3);
        bare_clicked(&state, &app, false, false);
        choose_rows(&state, &app, &[1, 2], true);
        let st = state.borrow();
        assert_eq!(st.current, Some(1));
        assert_eq!(chosen_frames(&st), [1, 2]);
    }
}
