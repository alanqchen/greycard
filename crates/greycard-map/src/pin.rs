//! A frame's pin drawn as its own photo (§1050): a rounded square of
//! the thumbnail in a frame of the pin's colour, with a tail down to
//! the spot, and a cluster as a short stack with a badge for its count.
//!
//! mln-rs draws each as a style image, by the id [`PinImage::id`]
//! names: the style's pin layer asks for `p-<key>`, or `p-<key>-sel`
//! for a chosen frame, and its cluster layer for `c-<key>-<under>`, of
//! the photo on top and the one on the card behind it, `-sel` when one
//! of its frames is chosen and `-all` when every one is. A layer that
//! asks for one the style lacks says so (`StyleImageMissing`); the window then draws it here, from the
//! thumbnail it has, or as an empty frame until it has one. mln-rs
//! lets go of those no tile uses once they take room.

use crate::style::Palette;

/// A style image a pin or a cluster is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PinImage {
    /// A lone frame's pin: the photo `key`.
    Pin { key: i64, chosen: bool },
    /// A cluster's stack, the photo `key` on top and `under` on the
    /// card behind it. When one of its frames is `chosen` the top card
    /// is, and the back card is too when `every` one is.
    Cluster {
        key: i64,
        under: i64,
        chosen: bool,
        every: bool,
    },
}

impl PinImage {
    /// The id the style names it by.
    pub fn id(&self) -> String {
        match *self {
            PinImage::Pin { key, chosen } => format!("p-{key}{}", if chosen { "-sel" } else { "" }),
            PinImage::Cluster {
                key,
                under,
                chosen,
                every,
            } => {
                let suffix = match (chosen, every) {
                    (true, true) => "-all",
                    (true, false) => "-sel",
                    _ => "",
                };
                format!("c-{key}-{under}{suffix}")
            }
        }
    }

    /// The image an id names, if it is one of ours.
    pub fn parse(id: &str) -> Option<PinImage> {
        let (kind, rest) = id.split_once('-')?;
        let (key, chosen, every) = if let Some(key) = rest.strip_suffix("-sel") {
            (key, true, false)
        } else if let Some(key) = rest.strip_suffix("-all") {
            (key, true, true)
        } else {
            (rest, false, false)
        };
        match kind {
            "p" if !every => Some(PinImage::Pin {
                key: key.parse().ok()?,
                chosen,
            }),
            "c" => {
                let (key, under) = key.split_once('-')?;
                Some(PinImage::Cluster {
                    key: key.parse().ok()?,
                    under: under.parse().ok()?,
                    chosen,
                    every,
                })
            }
            _ => None,
        }
    }

    /// The photo on top.
    pub fn key(&self) -> i64 {
        match *self {
            PinImage::Pin { key, .. } | PinImage::Cluster { key, .. } => key,
        }
    }

    /// The photo behind it, a cluster's.
    pub fn under(&self) -> Option<i64> {
        match *self {
            PinImage::Pin { .. } => None,
            PinImage::Cluster { under, .. } => Some(under),
        }
    }

    /// Whether photo `key` is drawn in it.
    pub fn shows(&self, key: i64) -> bool {
        self.key() == key || self.under() == Some(key)
    }
}

/// A thumbnail, as RGB rows, turned as the frame is.
#[derive(Debug, Clone, Copy)]
pub struct Photo<'a> {
    pub width: u32,
    pub height: u32,
    pub rgb: &'a [u8],
}

/// A picture drawn: `width` by `height` pixels of premultiplied RGBA.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

// The pin's shapes, in logical pixels. The image's bottom centre is the
// tail's tip, which the style anchors on the spot.

/// A lone pin's canvas, and its card: a square inside a margin the
/// shadow and a chosen pin's ring draw in.
pub const PIN_W: f32 = 52.0;
pub const PIN_H: f32 = 56.0;
const CARD: f32 = 44.0;
/// The card's corners: the window's `Theme.radius-md`, as its grid's
/// cells have. Drawn here, so the theme's own is not read.
const RADIUS: f32 = 6.0;
const TAIL_W: f32 = 12.0;

/// A cluster's canvas: the front card over a back one up and to the
/// right, turned a little, and the count's badge at the top right.
pub(crate) const STACK_W: f32 = 68.0;
pub(crate) const STACK_H: f32 = 62.0;
/// The badge's centre, from the canvas's top left, where the count is
/// written.
pub(crate) const BADGE: (f32, f32) = (55.0, 12.0);
const BADGE_W: f32 = 26.0;
const BADGE_H: f32 = 20.0;
/// How far the back card is turned, clockwise, in degrees.
const BACK_TURN: f32 = 7.0;

/// What a pin's parts are painted with.
#[derive(Clone, Copy)]
struct Inks {
    frame: [f32; 4],
    ring: Option<[f32; 4]>,
    border: f32,
    empty: [f32; 4],
    back: [f32; 4],
    badge: [f32; 4],
    badge_edge: [f32; 4],
}

/// A photo pin's frame and its count's badge, on every map and in every
/// theme: a light frame reads on a dark map and, with its shadow, on a
/// light one, as a photo's print border does.
pub const FRAME: &str = "#f2f2f2";
/// The count's words on the badge, light or the chosen colour: the
/// window's ink over an accent.
pub const COUNT_INK: &str = "#101010";

fn inks_of(palette: &Palette, chosen: bool) -> Inks {
    let pin = hex(FRAME);
    let chosen_ink = hex(palette.chosen);
    let light = luma(hex(palette.ground)) > 0.5;
    Inks {
        frame: if chosen { chosen_ink } else { pin },
        // A chosen pin parted from the map, and from a pin it overlaps,
        // by a thin edge of the ground's colour.
        ring: chosen.then(|| hex(palette.ground)),
        border: if chosen { 2.5 } else { 2.0 },
        empty: if light {
            [0.85, 0.85, 0.85, 1.0]
        } else {
            [0.15, 0.15, 0.15, 1.0]
        },
        back: if light {
            [0.76, 0.76, 0.76, 1.0]
        } else {
            [0.26, 0.26, 0.26, 1.0]
        },
        badge: if chosen { chosen_ink } else { pin },
        badge_edge: hex(COUNT_INK),
    }
}

/// Draws `which` at `ratio` device pixels a logical one, from `photo`
/// (and for a cluster, `under` on its back card), or as an empty frame
/// where there's none yet.
pub fn draw(
    which: PinImage,
    photo: Option<Photo>,
    under: Option<Photo>,
    palette: &Palette,
    ratio: f32,
) -> Drawn {
    let ratio = ratio.clamp(1.0, 4.0);
    match which {
        PinImage::Pin { chosen, .. } => {
            let inks = inks_of(palette, chosen);
            let card = Rect::new(4.0, 4.0, CARD, CARD, RADIUS);
            let tip = PIN_H - 0.5;
            let tail = tail(PIN_W / 2.0, card.y1(), tip);
            paint(PIN_W, PIN_H, ratio, |x, y, aa| {
                let mut px = shadow(&card, x, y);
                px = over(px, card_at(&card, &tail, x, y, aa, &inks, photo));
                px
            })
        }
        PinImage::Cluster { chosen, every, .. } => {
            let inks = inks_of(palette, chosen);
            let back = Rect::new(22.0, 4.0, CARD, CARD, RADIUS);
            let (sin, cos) = BACK_TURN.to_radians().sin_cos();
            let (bx, by) = (back.x + back.w / 2.0, back.y + back.h / 2.0);
            // A point on the canvas, in the back card's own unturned frame.
            let unturn = move |x: f32, y: f32| {
                let (dx, dy) = (x - bx, y - by);
                (bx + dx * cos + dy * sin, by - dx * sin + dy * cos)
            };
            let front = Rect::new(STACK_W / 2.0 - CARD / 2.0, 10.0, CARD, CARD, RADIUS);
            let tip = STACK_H - 0.5;
            let tail = tail(STACK_W / 2.0, front.y1(), tip);
            let badge = Rect::new(
                BADGE.0 - BADGE_W / 2.0,
                BADGE.1 - BADGE_H / 2.0,
                BADGE_W,
                BADGE_H,
                BADGE_H / 2.0,
            );
            // The back card's frame chosen only when every photo is.
            let back_inks = Inks {
                ring: None,
                frame: fade(inks_of(palette, every).frame, 0.85),
                ..inks
            };
            paint(STACK_W, STACK_H, ratio, |x, y, aa| {
                let (ux, uy) = unturn(x, y);
                let mut px = shadow(&back, ux, uy);
                px = over(px, card_at(&back, &[], ux, uy, aa, &back_inks, under));
                px = over(px, shadow(&front, x, y));
                px = over(px, card_at(&front, &tail, x, y, aa, &inks, photo));
                // The badge, its count written over it by the style.
                let edge = coverage(badge.sdf(x, y) - 1.5, aa);
                px = over(px, with_alpha(inks.badge_edge, edge));
                let fill = coverage(badge.sdf(x, y), aa);
                over(px, with_alpha(inks.badge, fill))
            })
        }
    }
}

/// A card at `x`, `y`: its ring, its frame and tail, and inside, the
/// photo or the empty fill (the back card's).
fn card_at(
    card: &Rect,
    tail: &[(f32, f32)],
    x: f32,
    y: f32,
    aa: f32,
    inks: &Inks,
    photo: Option<Photo>,
) -> [f32; 4] {
    let tail_d = if tail.len() == 3 {
        triangle_sdf(x, y, tail[0], tail[1], tail[2])
    } else {
        f32::INFINITY
    };
    let outer = card.sdf(x, y).min(tail_d);
    let mut px = [0.0; 4];
    if let Some(ring) = inks.ring {
        px = with_alpha(ring, coverage(outer - 2.0, aa));
    }
    px = over(px, with_alpha(inks.frame, coverage(outer, aa)));
    let inner = card.inset(inks.border);
    let inside = coverage(inner.sdf(x, y), aa);
    if inside > 0.0 {
        let fill = match photo {
            Some(photo) => sample(photo, &inner, x, y, aa),
            None if tail.is_empty() => inks.back,
            None => inks.empty,
        };
        px = over(px, with_alpha(fill, inside));
    }
    px
}

/// The tail: a triangle from under the card's foot down to `tip`.
fn tail(cx: f32, top: f32, tip: f32) -> [(f32, f32); 3] {
    // Up into the card, so the two join with no seam.
    let top = top - 2.0;
    [
        (cx - TAIL_W / 2.0, top),
        (cx + TAIL_W / 2.0, top),
        (cx, tip),
    ]
}

/// A soft shadow under `card`, a little below it.
fn shadow(card: &Rect, x: f32, y: f32) -> [f32; 4] {
    let d = card.sdf(x, y - 2.0).max(0.0);
    let a = 0.45 * (1.0 - (d / 4.0).min(1.0)).powi(2);
    [0.0, 0.0, 0.0, a]
}

/// The photo under `x`, `y`, cropped to the square of `inner` from its
/// middle, each pixel the mean of the photo's under it.
fn sample(photo: Photo, inner: &Rect, x: f32, y: f32, aa: f32) -> [f32; 4] {
    let (w, h) = (photo.width as f32, photo.height as f32);
    if photo.width == 0
        || photo.height == 0
        || photo.rgb.len() < (photo.width * photo.height * 3) as usize
    {
        return [0.5, 0.5, 0.5, 1.0];
    }
    let side = w.min(h);
    let (ox, oy) = ((w - side) / 2.0, (h - side) / 2.0);
    let scale = side / inner.w;
    // A device pixel's footprint on the photo, sampled n by n.
    let foot = scale * aa;
    let n = foot.ceil().clamp(1.0, 4.0) as u32;
    let mut sum = [0.0f32; 3];
    for j in 0..n {
        for i in 0..n {
            let lx = x - aa / 2.0 + aa * (i as f32 + 0.5) / n as f32;
            let ly = y - aa / 2.0 + aa * (j as f32 + 0.5) / n as f32;
            let sx = (ox + (lx - inner.x) * scale).clamp(0.0, w - 1.0) as usize;
            let sy = (oy + (ly - inner.y) * scale).clamp(0.0, h - 1.0) as usize;
            let at = (sy * photo.width as usize + sx) * 3;
            for c in 0..3 {
                sum[c] += f32::from(photo.rgb[at + c]) / 255.0;
            }
        }
    }
    let k = (n * n) as f32;
    [sum[0] / k, sum[1] / k, sum[2] / k, 1.0]
}

/// A rounded rectangle.
#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
}

impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32, r: f32) -> Rect {
        Rect { x, y, w, h, r }
    }

    fn y1(&self) -> f32 {
        self.y + self.h
    }

    fn inset(&self, by: f32) -> Rect {
        Rect::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
            (self.r - by).max(0.0),
        )
    }

    /// How far `x`, `y` is outside the edge: negative inside.
    fn sdf(&self, x: f32, y: f32) -> f32 {
        let (cx, cy) = (self.x + self.w / 2.0, self.y + self.h / 2.0);
        let qx = (x - cx).abs() - (self.w / 2.0 - self.r);
        let qy = (y - cy).abs() - (self.h / 2.0 - self.r);
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        outside + qx.max(qy).min(0.0) - self.r
    }
}

/// How far `p` is outside the triangle `a`, `b`, `c`: negative inside.
fn triangle_sdf(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let edge = |p0: (f32, f32), p1: (f32, f32)| {
        let (ex, ey) = (p1.0 - p0.0, p1.1 - p0.1);
        let (wx, wy) = (x - p0.0, y - p0.1);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        let (dx, dy) = (wx - ex * t, wy - ey * t);
        (dx * dx + dy * dy, ex * wy - ey * wx)
    };
    let (d0, s0) = edge(a, b);
    let (d1, s1) = edge(b, c);
    let (d2, s2) = edge(c, a);
    let d = d0.min(d1).min(d2).sqrt();
    let inside = (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0);
    if inside { -d } else { d }
}

/// How much of a device pixel `aa` logical pixels wide lies inside an
/// edge `d` away.
fn coverage(d: f32, aa: f32) -> f32 {
    (0.5 - d / aa).clamp(0.0, 1.0)
}

/// Paints a canvas `w` by `h` logical pixels at `ratio`, asking `at`
/// for each device pixel's colour (straight RGBA) at its centre.
fn paint(w: f32, h: f32, ratio: f32, at: impl Fn(f32, f32, f32) -> [f32; 4]) -> Drawn {
    let width = (w * ratio).round() as u32;
    let height = (h * ratio).round() as u32;
    let aa = 1.0 / ratio;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for j in 0..height {
        for i in 0..width {
            let x = (i as f32 + 0.5) / ratio;
            let y = (j as f32 + 0.5) / ratio;
            let [r, g, b, a] = at(x, y, aa);
            for c in [r * a, g * a, b * a, a] {
                rgba.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    Drawn {
        width,
        height,
        rgba,
    }
}

/// `top` over `under`, both straight RGBA.
fn over(under: [f32; 4], top: [f32; 4]) -> [f32; 4] {
    let a = top[3] + under[3] * (1.0 - top[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |t: f32, u: f32| (t * top[3] + u * under[3] * (1.0 - top[3])) / a;
    [
        mix(top[0], under[0]),
        mix(top[1], under[1]),
        mix(top[2], under[2]),
        a,
    ]
}

fn with_alpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], c[3] * a]
}

fn fade(c: [f32; 4], by: f32) -> [f32; 4] {
    [c[0] * by, c[1] * by, c[2] * by, c[3]]
}

fn luma(c: [f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// `#rrggbb` as straight RGBA; anything else as mid grey.
fn hex(text: &str) -> [f32; 4] {
    let digits = text.trim_start_matches('#');
    let byte = |i: usize| {
        digits
            .get(i..i + 2)
            .and_then(|d| u8::from_str_radix(d, 16).ok())
            .map_or(0.5, |b| f32::from(b) / 255.0)
    };
    [byte(0), byte(2), byte(4), 1.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_names_its_image_both_ways() {
        for which in [
            PinImage::Pin {
                key: 7,
                chosen: false,
            },
            PinImage::Pin {
                key: 7,
                chosen: true,
            },
            PinImage::Cluster {
                key: 1234,
                under: 5,
                chosen: false,
                every: false,
            },
            PinImage::Cluster {
                key: 0,
                under: 0,
                chosen: true,
                every: false,
            },
            PinImage::Cluster {
                key: 2,
                under: 8,
                chosen: true,
                every: true,
            },
        ] {
            assert_eq!(PinImage::parse(&which.id()), Some(which));
        }
        assert_eq!(
            PinImage::Pin {
                key: 7,
                chosen: true
            }
            .id(),
            "p-7-sel"
        );
        assert_eq!(
            PinImage::Cluster {
                key: 3,
                under: 9,
                chosen: false,
                every: false,
            }
            .id(),
            "c-3-9"
        );
        for other in [
            "",
            "p",
            "p-",
            "x-3",
            "p-a",
            "marker-15",
            "p-3-sel-sel",
            "p-3-all",
            "p-3-4",
            "c-3",
            "c-3-a",
        ] {
            assert_eq!(PinImage::parse(other), None, "{other}");
        }
    }

    fn at(d: &Drawn, x: f32, y: f32, ratio: f32) -> [u8; 4] {
        let (i, j) = ((x * ratio) as u32, (y * ratio) as u32);
        let k = ((j * d.width + i) * 4) as usize;
        [d.rgba[k], d.rgba[k + 1], d.rgba[k + 2], d.rgba[k + 3]]
    }

    /// A photo red on its left half and blue on its right.
    fn halves() -> Vec<u8> {
        let (w, h) = (60u32, 40u32);
        (0..w * h)
            .flat_map(|i| {
                if i % w < w / 2 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            })
            .collect()
    }

    #[test]
    fn a_pin_is_its_photo_in_a_frame_with_a_tail_to_the_spot() {
        let rgb = halves();
        let photo = Photo {
            width: 60,
            height: 40,
            rgb: &rgb,
        };
        let ratio = 2.0;
        let d = draw(
            PinImage::Pin {
                key: 1,
                chosen: false,
            },
            Some(photo),
            None,
            &Palette::DARK,
            ratio,
        );
        assert_eq!((d.width, d.height), (104, 112));
        // The photo's middle square, left red and right blue.
        assert_eq!(at(&d, 16.0, 26.0, ratio), [255, 0, 0, 255]);
        assert_eq!(at(&d, 36.0, 26.0, ratio), [0, 0, 255, 255]);
        // The frame, in the pin's colour.
        assert_eq!(at(&d, 26.0, 5.0, ratio), [242, 242, 242, 255]);
        // The tail just above its tip, at the bottom centre; clear beside it.
        assert_eq!(at(&d, 25.9, 53.0, ratio)[3], 255);
        assert!(at(&d, 4.0, 54.0, ratio)[3] < 40);
    }

    #[test]
    fn a_chosen_pin_is_framed_in_the_chosen_colour() {
        let d = draw(
            PinImage::Pin {
                key: 1,
                chosen: true,
            },
            None,
            None,
            &Palette::DARK,
            1.0,
        );
        assert_eq!(at(&d, 26.0, 5.0, 1.0), [91, 141, 239, 255]);
        // Empty inside until its thumbnail comes.
        assert_eq!(at(&d, 26.0, 26.0, 1.0), [38, 38, 38, 255]);
    }

    #[test]
    fn a_stack_has_its_badge_where_the_style_writes_the_count() {
        let d = draw(
            PinImage::Cluster {
                key: 1,
                under: 2,
                chosen: false,
                every: false,
            },
            None,
            None,
            &Palette::LIGHT,
            1.0,
        );
        assert_eq!((d.width, d.height), (68, 62));
        let badge = at(&d, BADGE.0, BADGE.1, 1.0);
        assert_eq!(badge, [242, 242, 242, 255], "light in the light theme too");
    }

    #[test]
    fn a_stack_shows_a_second_photo_on_its_back_card() {
        let red: Vec<u8> = [255, 0, 0].repeat(16 * 16);
        let blue: Vec<u8> = [0, 0, 255].repeat(16 * 16);
        let photo = |rgb| Photo {
            width: 16,
            height: 16,
            rgb,
        };
        let d = draw(
            PinImage::Cluster {
                key: 1,
                under: 2,
                chosen: false,
                every: false,
            },
            Some(photo(&red)),
            Some(photo(&blue)),
            &Palette::DARK,
            2.0,
        );
        // The front card's photo, and the back card's where it shows,
        // right of the front card and under the badge.
        assert_eq!(at(&d, 34.0, 32.0, 2.0), [255, 0, 0, 255]);
        assert_eq!(at(&d, 61.0, 36.0, 2.0), [0, 0, 255, 255]);
    }

    #[test]
    fn a_stack_s_back_card_is_chosen_only_when_every_photo_is() {
        let back = |every| {
            let d = draw(
                PinImage::Cluster {
                    key: 1,
                    under: 2,
                    chosen: true,
                    every,
                },
                None,
                None,
                &Palette::DARK,
                2.0,
            );
            // The back card's frame, right of the front card.
            at(&d, 64.8, 30.0, 2.0)
        };
        let some = back(false);
        let every = back(true);
        assert!(some[0] > 150 && some[2] < some[0] + 30, "{some:?}");
        assert!(every[2] > every[0] + 60, "{every:?}");
    }
}
