//! METADATA's small map (§3.10): the chosen photos' pins on a square
//! the panel's width, drawn once by a [`Still`] on a thread of its own
//! whenever the chosen photos, their positions, the view or the width
//! change. It asks the network only as the big map's [`Net`] allows,
//! the same one; with no map agreed to, the panel shows a placeholder
//! in its place, and with no position nothing at all.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};

use greycard_map::provider::Style;
use greycard_map::style::Palette;
use greycard_map::{Camera, Net, Pin, Still};
use slint::ComponentHandle;

use super::LIVE;
use crate::{App, State};

/// What the box shows: the map, the placeholder, or nothing.
const SHOWN_MAP: &str = "map";
const SHOWN_OFF: &str = "off";

/// No closer than a block of streets for one photo.
const MOST: f64 = 14.0;
/// The pins this far in from the square's edge.
const PAD: f64 = 24.0;

/// One drawing asked of the thread.
struct Ask {
    seq: u64,
    side: u32,
    ratio: f32,
    style: Style,
    styled: u64,
    palette: Palette,
    mix: bool,
    pins: Vec<Pin>,
    camera: Camera,
}

#[derive(Default)]
struct Mini {
    tx: Option<Sender<Ask>>,
    /// The newest drawing asked for; an older one that lands is dropped.
    seq: u64,
    /// What the newest asked for, hashed, so the same is not drawn twice.
    asked: Option<u64>,
}

thread_local! {
    static MINI: RefCell<Mini> = RefCell::new(Mini::default());
}

/// The small map for the chosen photos, from METADATA's width
/// (`app.get_mini_map_width()`): asked of the thread when anything it
/// shows has moved.
pub(crate) fn show(st: &State, app: &App) {
    let side = app.get_mini_map_width().round().max(0.0) as u32;
    // What is known of the chosen frames' positions, reading no file:
    // this runs on every move of the selection.
    let chosen: Vec<Pin> = crate::panel::browser::chosen_frames(st)
        .into_iter()
        .filter_map(|c| {
            Some(Pin {
                id: c as i64,
                key: c as i64,
                at: super::known_position(st, c)?,
                selected: true,
                current: false,
                faded: false,
            })
        })
        .collect();
    let (online, net, style, mix, source, palette) = LIVE.with(|l| {
        let l = l.borrow();
        let view = super::shown_view(&l);
        (
            l.net.online() && l.key_ready,
            l.net.clone(),
            l.provider.style(view, l.theme),
            l.provider.mix,
            // Whose style it is: two providers' street views are two
            // styles, and one provider's with and without its key.
            (l.provider.id, l.key_ready, l.kept.view.clone()),
            super::palette(&l),
        )
    });
    let shown = if chosen.is_empty() || side < 32 {
        ""
    } else if !online || style.is_none() {
        SHOWN_OFF
    } else {
        SHOWN_MAP
    };
    if app.get_mini_map_shown() != shown {
        app.set_mini_map_shown(shown.into());
    }
    let Some(style) = style.filter(|_| shown == SHOWN_MAP) else {
        MINI.with(|m| m.borrow_mut().asked = None);
        return;
    };
    let ratio = app.window().scale_factor();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let styled = styled(source, &palette);
    styled.hash(&mut h);
    (side, ratio.to_bits()).hash(&mut h);
    for p in &chosen {
        (p.at.lat.to_bits(), p.at.lon.to_bits()).hash(&mut h);
    }
    let asked = h.finish();
    if MINI.with(|m| m.borrow().asked == Some(asked)) {
        return;
    }
    let points: Vec<_> = chosen.iter().map(|p| p.at).collect();
    let Some(camera) = Camera::fitting(&points, f64::from(side), f64::from(side), PAD, MOST) else {
        return;
    };
    let seq = MINI.with(|m| {
        let mut m = m.borrow_mut();
        m.seq += 1;
        m.asked = Some(asked);
        if m.tx.is_none() {
            let (tx, rx) = channel();
            let app_weak = app.as_weak();
            std::thread::Builder::new()
                .name("mini-map".into())
                .spawn(move || draw(rx, net, app_weak))
                .ok();
            m.tx = Some(tx);
        }
        m.seq
    });
    let ask = Ask {
        seq,
        side,
        ratio,
        style,
        styled,
        palette,
        mix,
        pins: chosen,
        camera,
    };
    let sent = MINI.with(|m| {
        m.borrow()
            .tx
            .as_ref()
            .is_some_and(|tx| tx.send(ask).is_ok())
    });
    if !sent {
        MINI.with(|m| m.borrow_mut().tx = None);
    }
}

/// What tells one style laid on the small map from another: the
/// provider, whether its key is in, the view, and the theme's colors.
fn styled(source: impl Hash, palette: &Palette) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (source, palette.ground, palette.chosen).hash(&mut h);
    h.finish()
}

/// The thread: each drawing asked, the newest of those waiting, into
/// the window. The map is made again when the size moves, and its
/// style laid again when the view does.
fn draw(rx: Receiver<Ask>, net: Net, app: slint::Weak<App>) {
    let mut still: Option<(Still, u32, f32, u64)> = None;
    while let Ok(mut ask) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            ask = newer;
        }
        let picture = (|| -> greycard_map::Result<greycard_map::Picture> {
            let same = still
                .as_ref()
                .is_some_and(|(_, side, ratio, _)| *side == ask.side && *ratio == ask.ratio);
            if !same {
                let base = greycard_map::style::offline(&ask.palette);
                still = Some((
                    Still::new(ask.side, ask.side, ask.ratio, &base, &net)?,
                    ask.side,
                    ask.ratio,
                    0,
                ));
            }
            let (map, _, _, styled) = still.as_mut().expect("made above");
            if *styled != ask.styled {
                map.set_style(&ask.style, &ask.palette, ask.mix)?;
                *styled = ask.styled;
            }
            map.set_pins(&ask.pins)?;
            map.jump(ask.camera)?;
            map.render()
        })();
        let seq = ask.seq;
        let _ = app.upgrade_in_event_loop(move |app| {
            if MINI.with(|m| m.borrow().seq) != seq {
                return;
            }
            match picture {
                Ok(p) => {
                    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        &p.rgba, p.width, p.height,
                    );
                    app.set_mini_map(slint::Image::from_rgba8_premultiplied(buf));
                }
                Err(e) => {
                    tracing::warn!("mini map: {e}");
                    // Drawn again on the next change, not now.
                    MINI.with(|m| m.borrow_mut().asked = None);
                }
            }
        });
    }
}

/// The thread let go of, with its map: at the window's close.
pub(crate) fn shut() {
    MINI.with(|m| m.borrow_mut().tx = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same view from another provider, or from the same one once
    /// its key is in, is another style: the small map lays it again.
    #[test]
    fn another_provider_or_key_is_another_style() {
        let palette = Palette::DARK;
        let of = |id: &'static str, key: bool| styled((id, key, "street"), &palette);
        assert_eq!(of("maptiler", true), of("maptiler", true));
        assert_ne!(of("maptiler", true), of("free", true));
        assert_ne!(of("maptiler", true), of("maptiler", false));
    }
}
