//! What the viewport shows a picture at: the zoom asked for, or the
//! fit that brings the whole of it into the room it has, and how
//! much room that is when the compare view has laid several out, and
//! where it lays them.
//!
//! Pure, and here rather than in the viewport's callbacks, because
//! the fit is read in six places a frame — the pan, the wheel, the
//! crop's drag, the mask handles, the readout — and every one of
//! them has to come out with the same number.

/// The gap between compared frames, physical pixels.
pub const TILE_GAP: u32 = 4;

/// The compare view's grid: one frame, two side by side, or three or
/// four in a square (a set of four at the end of a folder of three
/// is three tiles, and the fourth cell is empty).
pub fn tile_grid(n: usize) -> (u32, u32) {
    match n {
        0 | 1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    }
}

/// Where each of `n` tiles goes in a view of `width` by `height`
/// physical pixels: x, y, width, height, with [`TILE_GAP`] between.
/// Two tiles or more start `top` pixels down, the room Compare's row
/// of controls over the photos takes; one tile has the whole view.
pub fn tile_rects(width: u32, height: u32, n: usize, top: u32) -> Vec<(u32, u32, u32, u32)> {
    let (cols, rows) = tile_grid(n);
    let top = if n > 1 { top.min(height / 2) } else { 0 };
    let height = height - top;
    let w = (width.saturating_sub(TILE_GAP * (cols - 1)) / cols).max(1);
    let h = (height.saturating_sub(TILE_GAP * (rows - 1)) / rows).max(1);
    (0..n.max(1))
        .map(|k| {
            let (c, r) = (k as u32 % cols, k as u32 / cols);
            (c * (w + TILE_GAP), top + r * (h + TILE_GAP), w, h)
        })
        .collect()
}

/// A point's offset from the center of the picture's place it is over:
/// the view's center with one picture, the center of the tile under
/// the point in a compare view of `n` tiles. Every tile shows its
/// frame at the one zoom and center, so a zoom about the point holds
/// what is under it only when measured from its own tile. Between the
/// tiles, or over an empty cell, there is nothing to hold: no offset,
/// and each tile zooms about its middle.
pub fn offset_in_tile(width: u32, height: u32, n: usize, top: u32, at: (f32, f32)) -> (f32, f32) {
    if n <= 1 {
        return (at.0 - width as f32 / 2.0, at.1 - height as f32 / 2.0);
    }
    tile_rects(width, height, n, top)
        .into_iter()
        .map(|(x, y, w, h)| (x as f32, y as f32, w as f32, h as f32))
        .find(|&(x, y, w, h)| at.0 >= x && at.0 < x + w && at.1 >= y && at.1 < y + h)
        .map_or((0.0, 0.0), |(x, y, w, h)| {
            (at.0 - (x + w / 2.0), at.1 - (y + h / 2.0))
        })
}

/// The part of a `vw` by `vh` view one picture has: all of it, or
/// its tile of a compare view of `compare` frames. The tiles are all
/// one size, so the first one's is every one's.
pub fn cell(vw: u32, vh: u32, compare: usize, top: u32) -> (u32, u32) {
    if compare > 1 {
        let (_, _, w, h) = tile_rects(vw, vh, compare, top)[0];
        (w, h)
    } else {
        (vw, vh)
    }
}

/// The mat's band on each side of a fitted picture, as a share of
/// the view's shorter side.
pub const MAT: f32 = 0.06;

/// The room a fit has inside the mat: a `cell` less the band on each
/// side, the band a share of its shorter side. Only the fit reads
/// it; a zoom asked for is the zoom, and fills the view.
pub fn matted(cell: (u32, u32)) -> (u32, u32) {
    let band = (cell.0.min(cell.1) as f32 * MAT).round() as u32;
    (
        cell.0.saturating_sub(2 * band).max(1),
        cell.1.saturating_sub(2 * band).max(1),
    )
}

/// The zoom in display pixels per image pixel: `asked` when it is
/// one, else the fit of an `image` into a `cell`.
///
/// A fit never enlarges. A picture smaller than the cell is shown at
/// 1:1 with room around it rather than blown up, which is what "Fit"
/// means everywhere else and what keeps a thumbnail-sized frame from
/// arriving as a wall of soft pixels.
pub fn effective(asked: f32, cell: (u32, u32), image: (u32, u32)) -> f32 {
    if asked > 0.0 {
        return asked;
    }
    let (cw, ch) = (cell.0 as f32, cell.1 as f32);
    let (iw, ih) = (image.0 as f32, image.1 as f32);
    (cw / iw).min(ch / ih).min(1.0)
}

/// The zoom at which an `image` fills a `cell`: the picture's shorter
/// side to the cell's, the rest cut at the cell's edges. It may
/// enlarge, as asking for it says to.
pub fn fill(cell: (u32, u32), image: (u32, u32)) -> f32 {
    let (cw, ch) = (cell.0 as f32, cell.1 as f32);
    let (iw, ih) = (image.0.max(1) as f32, image.1.max(1) as f32);
    (cw / iw).max(ch / ih)
}

/// One axis of a touchpad's pan: the view's center along a `frame`
/// of image pixels, moved `by` image pixels the way the content goes
/// (so the center goes the other).
///
/// The pan can carry past the photo's edges up to placing either edge
/// at the view's center (`0..=frame`), so corners and borders can be
/// worked on comfortably at any zoom, while still keeping the photo
/// from flying off the view. A center already past `0..=frame`, as a
/// drag can leave it, is never pulled back in a jump: the wheel only
/// stops it going further out.
pub fn wheel_pan(center: f32, by: f32, _shown: f32, frame: f32) -> f32 {
    (center - by).clamp(center.min(0.0), center.max(frame))
}

/// Whether a point of a `view` (physical pixels from its top left)
/// lies on a picture of `image` pixels shown at `zoom` with its pixel
/// `center` in the middle of the view, rather than on the canvas
/// round it. A picture zoomed past the view covers all of it; a fit,
/// or a zoom out, leaves canvas on two sides or all four.
pub fn on_picture(
    point: (f32, f32),
    view: (u32, u32),
    zoom: f32,
    center: (f32, f32),
    image: (u32, u32),
) -> bool {
    let at = |p: f32, v: u32, c: f32| (p - v as f32 / 2.0) / zoom + c;
    let (u, v) = (at(point.0, view.0, center.0), at(point.1, view.1, center.1));
    (0.0..=image.0 as f32).contains(&u) && (0.0..=image.1 as f32).contains(&v)
}

/// Whether any of a picture placed as [`on_picture`] places it shows
/// in the `view`, or a drag has carried all of it off.
pub fn in_view(view: (u32, u32), zoom: f32, center: (f32, f32), image: (u32, u32)) -> bool {
    let shows = |v: u32, c: f32, i: u32| {
        let low = v as f32 / 2.0 - c * zoom;
        i > 0 && low < v as f32 && low + i as f32 * zoom > 0.0
    };
    shows(view.0, center.0, image.0) && shows(view.1, center.1, image.1)
}

/// How long a zoom's glide takes, from the view it left to the one it
/// lands on: a click on the picture, the zoom keys, the Navigator's.
pub const GLIDE: std::time::Duration = std::time::Duration::from_millis(180);

/// The glide's curve: how far along a glide is a share `t` of its time
/// in, quick at first and landing softly (`1 − (1 − t)²`). The window's
/// `Theme.glide` is the same curve, for what Slint animates itself.
pub fn eased(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// The view a share `t` of the glide's time from `from` to `to`, each a
/// zoom (display pixels per image pixel, as drawn) and the image point
/// at the view's center. The zoom is `z0 · (z1/z0)^(1 − (1 − t)²)`: on a
/// log scale, so each step reads as the same change of size, and eased
/// out, quick at first and landing softly. The center goes so that the
/// image point both views put at the same place on screen (a click's)
/// stays there all the way. Views of one zoom slide, eased the same
/// ([`eased`]).
pub fn between(from: (f32, (f32, f32)), to: (f32, (f32, f32)), t: f32) -> (f32, (f32, f32)) {
    let (z0, c0) = from;
    let (z1, c1) = to;
    if z0 <= 0.0 || z1 <= 0.0 {
        return to;
    }
    let eased = eased(t);
    let z = z0 * (z1 / z0).powf(eased);
    if (z1 - z0).abs() <= z1 * 1e-4 {
        let lerp = |a: f32, b: f32| a + (b - a) * eased;
        return (z, (lerp(c0.0, c1.0), lerp(c0.1, c1.1)));
    }
    // The point held: (p - c0) z0 = (p - c1) z1 on each axis.
    let held = |a: f32, b: f32| (z1 * b - z0 * a) / (z1 - z0);
    let (px, py) = (held(c0.0, c1.0), held(c0.1, c1.1));
    (z, (px - (px - c0.0) * z0 / z, py - (py - c0.1) * z0 / z))
}

#[cfg(test)]
mod tests {
    #[test]
    fn fill_covers_the_cell_on_both_axes() {
        // A 3:2 frame in a square cell: its height to the cell's.
        assert_eq!(super::fill((1000, 1000), (6000, 4000)), 0.25);
        // In a wide cell: its width.
        assert_eq!(super::fill((2000, 500), (6000, 4000)), 1.0 / 3.0);
        // A small frame is enlarged to fill.
        assert_eq!(super::fill((1200, 800), (600, 400)), 2.0);
        let z = super::fill((1500, 900), (6000, 4000));
        assert!(6000.0 * z >= 1500.0 && 4000.0 * z >= 900.0);
    }

    use super::*;

    #[test]
    fn a_wheel_pan_moves_past_the_edge_and_stops_at_the_frame_bounds() {
        // 6000 wide, 1000 in view: center moves freely through 0..=6000,
        // letting the photo's edges reach the middle of the view.
        assert_eq!(wheel_pan(3000.0, 100.0, 1000.0, 6000.0), 2900.0);
        assert_eq!(wheel_pan(3000.0, -100.0, 1000.0, 6000.0), 3100.0);
        assert_eq!(wheel_pan(600.0, 400.0, 1000.0, 6000.0), 200.0);
        assert_eq!(wheel_pan(200.0, 400.0, 1000.0, 6000.0), 0.0);
        assert_eq!(wheel_pan(5400.0, -400.0, 1000.0, 6000.0), 5800.0);
        assert_eq!(wheel_pan(5800.0, -400.0, 1000.0, 6000.0), 6000.0);
        // Even when the whole frame fits, it can still pan within 0..=frame.
        assert_eq!(wheel_pan(3000.0, 100.0, 6000.0, 6000.0), 2900.0);
        assert_eq!(wheel_pan(3000.0, 100.0, 9000.0, 6000.0), 2900.0);
        // Dragged out past 0..=frame: back in is free, further out is
        // held where it is, and nothing jumps.
        assert_eq!(wheel_pan(-200.0, 100.0, 1000.0, 6000.0), -200.0);
        assert_eq!(wheel_pan(-200.0, -100.0, 1000.0, 6000.0), -100.0);
    }

    #[test]
    fn a_point_is_on_the_picture_inside_its_placed_rectangle_only() {
        // 6000 by 4000 fitted into 1000 by 800 at a sixth: 1000 by
        // 667 in the middle, a band of canvas above and below.
        let fit = 1.0 / 6.0;
        let on = |x, y| on_picture((x, y), (1000, 800), fit, (3000.0, 2000.0), (6000, 4000));
        assert!(on(500.0, 400.0));
        assert!(on(5.0, 100.0) && on(995.0, 700.0));
        assert!(!on(500.0, 50.0), "the canvas above");
        assert!(!on(500.0, 760.0), "the canvas below");
        // Zoomed in, the picture covers the view: every point is on it.
        for (x, y) in [(0.0, 0.0), (999.0, 0.0), (0.0, 799.0), (999.0, 799.0)] {
            assert!(on_picture(
                (x, y),
                (1000, 800),
                1.0,
                (3000.0, 2000.0),
                (6000, 4000)
            ));
        }
        // Panned to the picture's right edge, the canvas shows past it.
        let edge = |x| on_picture((x, 400.0), (1000, 800), 1.0, (5800.0, 2000.0), (6000, 4000));
        assert!(edge(600.0) && !edge(800.0));
        // A small picture at 1:1 sits in the middle with canvas round it.
        let small = |x, y| on_picture((x, y), (1000, 800), 1.0, (200.0, 150.0), (400, 300));
        assert!(small(500.0, 400.0) && small(301.0, 251.0));
        assert!(!small(250.0, 400.0) && !small(500.0, 600.0));

        // Any of the picture in view, or none: a fit, a zoom, a pan to
        // the edge with canvas past it, and one dragged clean off.
        assert!(in_view((1000, 800), fit, (3000.0, 2000.0), (6000, 4000)));
        assert!(in_view((1000, 800), 1.0, (5800.0, 2000.0), (6000, 4000)));
        assert!(in_view((1000, 800), 1.0, (200.0, 150.0), (400, 300)));
        assert!(!in_view((1000, 800), 1.0, (-600.0, 150.0), (400, 300)));
        assert!(!in_view((1000, 800), 1.0, (200.0, 800.0), (400, 300)));
        assert!(!in_view((1000, 800), 1.0, (0.0, 0.0), (0, 0)));
    }

    /// The wheel's zoom holds the pixel under the pointer: measured
    /// from the view's middle with one picture, from the middle of the
    /// tile under the pointer in a compare view, and from nowhere in
    /// the gap between tiles or over an empty cell.
    #[test]
    fn a_point_is_measured_from_the_middle_of_its_own_tile() {
        assert_eq!(
            offset_in_tile(1000, 600, 1, 0, (700.0, 100.0)),
            (200.0, -200.0)
        );
        // Two side by side: tiles of 498 at 0 and 502.
        assert_eq!(offset_in_tile(1000, 600, 2, 0, (249.0, 300.0)), (0.0, 0.0));
        assert_eq!(offset_in_tile(1000, 600, 2, 0, (751.0, 300.0)), (0.0, 0.0));
        assert_eq!(
            offset_in_tile(1000, 600, 2, 0, (851.0, 100.0)),
            (100.0, -200.0)
        );
        assert_eq!(
            offset_in_tile(1000, 600, 2, 0, (500.0, 300.0)),
            (0.0, 0.0),
            "the gap"
        );
        // Four in a square: the lower right tile's middle is (751, 451).
        assert_eq!(
            offset_in_tile(1000, 600, 4, 0, (761.0, 441.0)),
            (10.0, -10.0)
        );
        // Three tiles of a set of four: the fourth cell is empty.
        assert_eq!(offset_in_tile(1000, 600, 3, 0, (761.0, 441.0)), (0.0, 0.0));
    }

    #[test]
    fn a_fit_brings_the_whole_picture_in_and_never_enlarges() {
        // The long side decides: a wide picture in a square cell
        // fits by its width.
        assert!((effective(0.0, (1000, 1000), (6000, 4000)) - 1.0 / 6.0).abs() < 1e-6);
        assert!((effective(0.0, (1000, 1000), (4000, 6000)) - 1.0 / 6.0).abs() < 1e-6);
        // Smaller than the cell: 1:1 with room around it.
        assert_eq!(effective(0.0, (1000, 1000), (400, 300)), 1.0);
        // A zoom asked for is the zoom, whatever would have fitted.
        assert_eq!(effective(2.0, (1000, 1000), (6000, 4000)), 2.0);
        assert_eq!(effective(0.25, (10, 10), (6000, 4000)), 0.25);

        // One frame has the whole view; a compare view of four gives
        // it a quarter of it, less the gaps, and the fit follows.
        assert_eq!(cell(1000, 800, 1, 0), (1000, 800));
        assert_eq!(cell(1000, 800, 0, 0), (1000, 800));
        let (cw, ch) = cell(1000, 800, 4, 0);
        assert!(cw < 1000 / 2 + 1 && ch < 800 / 2 + 1, "{cw} by {ch}");
        assert!(
            effective(0.0, (cw, ch), (6000, 4000)) < effective(0.0, (1000, 800), (6000, 4000)),
            "a tile fits smaller than the whole view"
        );
    }

    #[test]
    fn the_mat_takes_a_band_off_each_side_of_the_fit() {
        // 6% of the shorter side, 800: a band of 48 all round.
        assert_eq!(matted((1000, 800)), (904, 704));
        // A wide picture fits the narrower room by its width.
        let fit = effective(0.0, matted((1000, 800)), (6000, 4000));
        assert!((fit - 904.0 / 6000.0).abs() < 1e-6);
        assert!(fit < effective(0.0, (1000, 800), (6000, 4000)));
        // A zoom asked for fills the view whatever the mat.
        assert_eq!(effective(1.0, matted((1000, 800)), (6000, 4000)), 1.0);
        // A view too small for the band keeps a pixel of room.
        assert_eq!(matted((10, 1)), (10, 1));
        assert_eq!(matted((1, 1)), (1, 1));
    }

    /// From fit to 1:1 about a clicked point: the ends are the two
    /// views, the zoom goes as `z0 · (z1/z0)^(1 − (1 − t)²)`, and the
    /// point clicked stays under the pointer all the way.
    #[test]
    fn a_glide_holds_the_point_both_views_put_in_one_place() {
        let from = (0.25, (3000.0, 2000.0));
        // A click 400 px right of the middle, at 1:1 (`zoom_to`).
        let to = (1.0, (3000.0 + 400.0 / 0.25 - 400.0, 2000.0));
        assert_eq!(between(from, to, 0.0), from);
        let end = between(from, to, 1.0);
        assert!((end.0 - 1.0).abs() < 1e-5);
        assert!((end.1.0 - to.1.0).abs() < 1e-2 && (end.1.1 - to.1.1).abs() < 1e-2);
        let (z, _) = between(from, to, 0.5);
        // Half the time: 1 − (1 − ½)² = ¾ of the way on a log scale.
        assert!((z - 0.25 * 4f32.powf(0.75)).abs() < 1e-5, "{z}");
        // The image point under the click: 400 px right of the middle
        // at both ends and every step between.
        let clicked = 3000.0 + 400.0 / 0.25;
        for k in 0..=10 {
            let (z, c) = between(from, to, k as f32 / 10.0);
            assert!(((clicked - c.0) * z - 400.0).abs() < 1e-2, "step {k}");
            assert!((c.1 - 2000.0).abs() < 1e-3);
        }
        // One zoom: the center slides.
        let slid = between((1.0, (0.0, 0.0)), (1.0, (100.0, 50.0)), 0.5);
        assert_eq!(slid, (1.0, (75.0, 37.5)));
    }

    /// Compare keeps its top clear: two tiles or more start `top` down
    /// and share what is left; one tile has the whole view.
    #[test]
    fn compare_tiles_start_under_the_top() {
        assert_eq!(tile_rects(1000, 600, 1, 44), vec![(0, 0, 1000, 600)]);
        let two = tile_rects(1000, 600, 2, 44);
        assert_eq!(two[0], (0, 44, 498, 556));
        assert_eq!(two[1].1, 44);
        let four = tile_rects(1000, 600, 4, 44);
        assert_eq!(four[0].1, 44);
        assert_eq!(four[2].1 + four[2].3, 600);
        assert_eq!(cell(1000, 600, 2, 44), (498, 556));
    }
}
