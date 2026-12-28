//! A local's mask made ready to be read at every pixel of a frame.
//!
//! [`Local::weight_sampled`] reads a mask at one point from the edit as
//! it is written: a radial's turn through a sine and a cosine, a
//! linear's length, the join's walk past the shapes switched off, all
//! made again at every point, and all of it made wherever the point
//! is, however far from anything the mask reaches. A [`Reader`] makes
//! what does not change from point to point once, and knows the box
//! outside which the mask is nothing. What it reads at a point is what
//! `weight_sampled` reads there, to the bit: the same arithmetic on the
//! same values, and nothing skipped but a sum that is zero.

use greycard_edit::brush::{Raster, Raster16};
use greycard_edit::mask::{LinearRamp, Mode, Sample, Shape, smoothstep};

use crate::finish::Local;

/// A shape with what a read of it needs made already.
enum Ready<'a> {
    /// `Shape::Linear`: its ramp, none for one of no length.
    Linear(Option<LinearRamp>),
    /// `Shape::Radial`: its center, its turn's sine and cosine, its
    /// radii held over nothing, and where its feather starts.
    Radial {
        center: [f32; 2],
        turn: (f32, f32),
        radii: (f32, f32),
        inside: f32,
    },
    /// A brush's or a model's raster; nothing while it is not made.
    Raster(Option<&'a Raster>),
    /// A window on the picture's sample.
    Range(&'a Shape),
    /// A window on the frame's depth map; nothing while it is not made.
    Depth(&'a Shape, Option<&'a Raster16>),
    /// `Shape::FillFrame`: one everywhere.
    Whole,
}

/// A live component of the mask.
struct Step<'a> {
    ready: Ready<'a>,
    mode: Mode,
    invert: bool,
    /// A brush that paints on the mask (`Component::paints_on_mask`).
    paints: bool,
}

/// Where a mask can be anything but nothing, in the masks' units: from
/// and to across, then down.
#[derive(Clone, Copy)]
enum Reach {
    Nowhere,
    Within([f32; 4]),
    Anywhere,
}

impl Reach {
    fn or(self, other: Reach) -> Reach {
        match (self, other) {
            (Reach::Anywhere, _) | (_, Reach::Anywhere) => Reach::Anywhere,
            (Reach::Nowhere, r) | (r, Reach::Nowhere) => r,
            (Reach::Within(a), Reach::Within(b)) => Reach::Within([
                a[0].min(b[0]),
                a[1].max(b[1]),
                a[2].min(b[2]),
                a[3].max(b[3]),
            ]),
        }
    }

    fn and(self, other: Reach) -> Reach {
        match (self, other) {
            (Reach::Nowhere, _) | (_, Reach::Nowhere) => Reach::Nowhere,
            (Reach::Anywhere, r) | (r, Reach::Anywhere) => r,
            (Reach::Within(a), Reach::Within(b)) => {
                let r = [
                    a[0].max(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].min(b[3]),
                ];
                if r[0] > r[1] || r[2] > r[3] {
                    Reach::Nowhere
                } else {
                    Reach::Within(r)
                }
            }
        }
    }
}

/// Where `raster` reads anything but nothing: the box of its texels
/// that hold something, and two texels more each way, since a read
/// between texels takes the two either side (`Raster::at`). A side
/// whose last texel holds something is open, since a read past the
/// raster's edge is held to that texel.
fn raster_reach(raster: &Raster) -> Reach {
    let (w, h) = (raster.width, raster.height);
    let data = raster.data();
    let rows = |y: usize| &data[y * w..(y + 1) * w];
    let Some(top) = (0..h).find(|&y| rows(y).iter().any(|&t| t != 0)) else {
        return Reach::Nowhere;
    };
    let bottom = (top..h)
        .rev()
        .find(|&y| rows(y).iter().any(|&t| t != 0))
        .unwrap_or(top);
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let row = rows(y);
        if let Some(x) = row[..left].iter().position(|&t| t != 0) {
            left = x;
        }
        if let Some(x) = row[right..].iter().rposition(|&t| t != 0) {
            right += x;
        }
    }
    let open = f32::INFINITY;
    let (fw, fh) = (w as f32, h as f32);
    Reach::Within([
        if left == 0 {
            -open
        } else {
            (left as f32 - 2.0) / fw
        },
        if right + 1 >= w {
            open
        } else {
            (right as f32 + 3.0) / fw
        },
        if top == 0 {
            -open
        } else {
            (top as f32 - 2.0) / fh * raster.aspect
        },
        if bottom + 1 >= h {
            open
        } else {
            (bottom as f32 + 3.0) / fh * raster.aspect
        },
    ])
}

impl Ready<'_> {
    /// Where the shape, not inverted, is anything but nothing. A
    /// radial is nothing from its ellipse out, exactly (its step is
    /// one there), so its box with a thousandth to spare; a linear and
    /// a window on the picture can be something anywhere.
    fn reach(&self) -> Reach {
        match *self {
            Ready::Linear(_) | Ready::Range(_) | Ready::Depth(_, Some(_)) | Ready::Whole => {
                Reach::Anywhere
            }
            Ready::Radial {
                center,
                turn: (s, c),
                radii: (rx, ry),
                ..
            } => {
                let across = ((rx * c).powi(2) + (ry * s).powi(2)).sqrt() * 1.001 + 1e-5;
                let down = ((rx * s).powi(2) + (ry * c).powi(2)).sqrt() * 1.001 + 1e-5;
                if across.is_finite() && down.is_finite() {
                    Reach::Within([
                        center[0] - across,
                        center[0] + across,
                        center[1] - down,
                        center[1] + down,
                    ])
                } else {
                    Reach::Anywhere
                }
            }
            Ready::Raster(None) | Ready::Depth(_, None) => Reach::Nowhere,
            Ready::Raster(Some(r)) => raster_reach(r),
        }
    }
}

/// A local's mask, ready to be read at every pixel of a frame.
pub(crate) struct Reader<'a> {
    /// The mask refined, read in place of its shapes.
    refined: Option<&'a Raster>,
    steps: Vec<Step<'a>>,
    invert: bool,
    /// The box outside which the mask is nothing, when there is one.
    within: Option<[f32; 4]>,
}

impl<'a> Reader<'a> {
    pub(crate) fn of(local: &'a Local) -> Self {
        let steps: Vec<Step<'a>> = local
            .mask
            .live()
            .map(|(i, c)| {
                let ready = if c.shape.is_raster() {
                    Ready::Raster(local.rasters.get(i).and_then(|r| r.as_ref()).map(|r| &*r.0))
                } else {
                    match c.shape {
                        Shape::Linear {
                            from,
                            to,
                            curvature,
                        } => Ready::Linear(LinearRamp::new(from, to, curvature, local.aspect)),
                        Shape::Radial {
                            center,
                            radius,
                            angle,
                            feather,
                        } => Ready::Radial {
                            center,
                            turn: angle.to_radians().sin_cos(),
                            radii: (radius[0].max(1e-6), radius[1].max(1e-6)),
                            inside: 1.0 - feather.clamp(0.0, 1.0),
                        },
                        _ if c.shape.is_depth() => {
                            Ready::Depth(&c.shape, local.depth.as_ref().map(|d| &*d.0))
                        }
                        Shape::FillFrame {} => Ready::Whole,
                        _ => Ready::Range(&c.shape),
                    }
                };
                Step {
                    ready,
                    mode: c.mode,
                    invert: c.invert,
                    paints: c.paints_on_mask(),
                }
            })
            .collect();
        let refined = local.refined.as_ref().map(|r| &*r.0);
        // Where the join can be anything but nothing: a shape added
        // widens it, one intersected narrows it, one taken away leaves
        // it, and an inverted shape or mask is something anywhere.
        let reach = match refined {
            Some(r) => raster_reach(r),
            None if local.mask.invert => Reach::Anywhere,
            None => steps.iter().fold(Reach::Nowhere, |so_far, step| {
                let of = if step.invert && !step.paints {
                    Reach::Anywhere
                } else {
                    step.ready.reach()
                };
                match step.mode {
                    _ if step.paints => so_far.or(of),
                    Mode::Add => so_far.or(of),
                    Mode::Intersect => so_far.and(of),
                    Mode::Subtract => so_far,
                }
            }),
        };
        Reader {
            refined,
            steps,
            invert: local.mask.invert,
            within: match reach {
                Reach::Anywhere => None,
                Reach::Within(r) => Some(r),
                // A box nothing is in.
                Reach::Nowhere => Some([f32::INFINITY, f32::NEG_INFINITY, 0.0, 0.0]),
            },
        }
    }

    /// The mask's value at (u, v), as [`Local::weight_sampled`] reads
    /// it.
    #[inline]
    pub(crate) fn weight(&self, u: f32, v: f32, sample: Option<Sample>) -> f32 {
        // Outside the box every shape that adds is nothing, and the
        // join of nothing is nothing. A point that is not a number is
        // read as it was.
        if let Some(b) = &self.within
            && (u < b[0] || u > b[1] || v < b[2] || v > b[3])
            && !u.is_nan()
            && !v.is_nan()
        {
            return 0.0;
        }
        if let Some(r) = self.refined {
            return r.at(u, v);
        }
        if self.steps.is_empty() {
            return 0.0;
        }
        let mut acc = 0.0f32;
        for step in &self.steps {
            let s = match step.ready {
                Ready::Linear(ramp) => {
                    ramp.map_or(0.0, |ramp| 1.0 - smoothstep(0.0, 1.0, ramp.at(u, v)))
                }
                Ready::Radial {
                    center,
                    turn: (s, c),
                    radii: (rx, ry),
                    inside,
                } => {
                    let (dx, dy) = (u - center[0], v - center[1]);
                    let (x, y) = (c * dx + s * dy, -s * dx + c * dy);
                    let e = ((x / rx).powi(2) + (y / ry).powi(2)).sqrt();
                    1.0 - smoothstep(inside, 1.0, e)
                }
                Ready::Raster(r) => r.map_or(0.0, |r| r.at(u, v)),
                Ready::Depth(shape, map) => map.map_or(0.0, |m| shape.of_depth(m.at(u, v))),
                Ready::Range(shape) => sample.map_or(0.0, |s| shape.of_sample(s)),
                Ready::Whole => 1.0,
            };
            if step.paints {
                let cut = match step.ready {
                    Ready::Raster(Some(r)) => r.cut_at(u, v),
                    _ => 0.0,
                };
                acc = (acc + s - acc * s - cut * acc).clamp(0.0, 1.0);
                continue;
            }
            let s = if step.invert { 1.0 - s } else { s };
            acc = match step.mode {
                Mode::Add => acc + s - acc * s,
                Mode::Subtract => acc * (1.0 - s),
                Mode::Intersect => acc * s,
            };
        }
        if self.invert { 1.0 - acc } else { acc }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finish::{Baked, RasterRef};
    use greycard_edit::brush::{Op, Stroke};
    use greycard_edit::mask::Component;
    use greycard_edit::{Look, Mask};
    use std::sync::Arc;

    const ASPECT: f32 = 0.6;

    fn local(components: Vec<Component>, rasters: Vec<Option<RasterRef>>, invert: bool) -> Local {
        Local {
            baked: Baked::of(&Look::default()),
            mask: Mask {
                components,
                invert,
                ..Default::default()
            },
            aspect: ASPECT,
            enabled: true,
            opacity: 1.0,
            rasters,
            refined: None,
            depth: None,
        }
    }

    fn painted(strokes: &[Stroke]) -> Option<RasterRef> {
        Some(RasterRef(Arc::new(Raster::of(strokes, ASPECT))))
    }

    fn stroke(op: Op, at: [f32; 2], to: [f32; 2], radius: f32) -> Stroke {
        Stroke {
            points: vec![at, to],
            ..Stroke::new(op, radius, 0.5, 0.8)
        }
    }

    /// Masks of every kind of shape and join: those with a box and
    /// those without.
    fn zoo() -> Vec<Local> {
        let radial = |center: [f32; 2], angle: f32, feather: f32| Shape::Radial {
            center,
            radius: [0.2, 0.07],
            angle,
            feather,
        };
        let linear = Shape::Linear {
            from: [0.3, 0.1],
            to: [0.6, 0.5],
            curvature: 0.0,
        };
        let bent = Shape::Linear {
            from: [0.3, 0.1],
            to: [0.6, 0.5],
            curvature: 1.3,
        };
        let depth = Shape::Depth {
            near: 0.3,
            far: 0.8,
            near_feather: 0.1,
            far_feather: 0.1,
        };
        let map = Raster16::from_data(ASPECT, 4, [[0u16, 20000, 45000, 65535]; 2].concat());
        let luminance = Shape::Luminance {
            low: 0.2,
            high: 0.7,
            low_feather: 0.1,
            high_feather: 0.2,
        };
        let brush = || Shape::Brush {
            strokes: Vec::new(),
        };
        let c = |shape: Shape, mode: Mode, invert: bool| Component {
            shape,
            mode,
            invert,
            enabled: true,
        };
        let add = |shape: Shape| c(shape, Mode::Add, false);
        let paint = painted(&[stroke(Op::Add, [0.3, 0.2], [0.6, 0.35], 0.04)]);
        let cutting = painted(&[
            stroke(Op::Add, [0.3, 0.2], [0.6, 0.35], 0.04),
            stroke(Op::Subtract, [0.2, 0.25], [0.5, 0.2], 0.05),
        ]);
        // Paint against the raster's top and left edges, which a read
        // past them is held to.
        let edged = painted(&[stroke(Op::Add, [0.0, 0.0], [0.1, 0.0], 0.03)]);
        let far = painted(&[stroke(Op::Add, [0.98, 0.59], [1.0, 0.6], 0.03)]);
        let mut off = add(radial([0.5, 0.3], 0.0, 0.5));
        off.enabled = false;
        let mut refined = local(vec![add(radial([0.4, 0.3], 0.0, 0.5))], vec![None], false);
        refined.refined = paint.clone();
        vec![
            local(vec![add(radial([0.4, 0.3], 0.0, 0.5))], vec![None], false),
            local(vec![add(radial([0.4, 0.3], 33.0, 0.0))], vec![None], false),
            local(vec![add(radial([0.4, 0.3], -71.0, 1.0))], vec![None], true),
            local(
                vec![c(radial([0.4, 0.3], 10.0, 0.3), Mode::Add, true)],
                vec![None],
                false,
            ),
            local(
                vec![
                    add(radial([0.3, 0.3], 0.0, 0.5)),
                    add(radial([0.8, 0.2], 45.0, 0.2)),
                    c(radial([0.35, 0.3], 0.0, 0.1), Mode::Subtract, false),
                ],
                vec![None, None, None],
                false,
            ),
            local(vec![add(linear.clone())], vec![None], false),
            local(
                vec![
                    add(linear.clone()),
                    c(radial([0.4, 0.3], 20.0, 0.6), Mode::Intersect, false),
                ],
                vec![None, None],
                false,
            ),
            local(
                vec![
                    add(radial([0.4, 0.3], 20.0, 0.6)),
                    c(radial([0.9, 0.5], 0.0, 0.6), Mode::Intersect, false),
                ],
                vec![None, None],
                false,
            ),
            local(vec![add(brush())], vec![paint.clone()], false),
            local(vec![add(brush())], vec![None], false),
            local(vec![add(brush())], vec![edged], false),
            local(vec![add(brush())], vec![far], false),
            local(
                vec![add(radial([0.4, 0.25], 0.0, 0.5)), add(brush())],
                vec![None, cutting.clone()],
                false,
            ),
            local(
                vec![c(brush(), Mode::Intersect, false), add(brush())],
                vec![paint.clone(), cutting],
                false,
            ),
            local(
                vec![
                    add(Shape::Subject {}),
                    c(luminance.clone(), Mode::Intersect, false),
                ],
                vec![paint.clone(), None],
                false,
            ),
            local(vec![add(luminance)], vec![None], false),
            local(vec![add(Shape::color_at(40.0))], vec![None], false),
            local(
                vec![off, add(Shape::Unknown), add(radial([0.6, 0.4], 0.0, 0.5))],
                vec![None, None, None],
                false,
            ),
            local(Vec::new(), Vec::new(), true),
            refined,
            local(vec![add(bent)], vec![None], false),
            local(vec![add(Shape::FillFrame {})], vec![None], false),
            local(
                vec![
                    add(radial([0.4, 0.3], 0.0, 0.5)),
                    c(Shape::FillFrame {}, Mode::Subtract, true),
                    add(Shape::FillFrame {}),
                ],
                vec![None, None, None],
                false,
            ),
            local(vec![add(depth)], vec![None], false).with_depth(Some(&Arc::new(map))),
        ]
    }

    /// A reader's weight is `Local::weight_sampled`'s at every point,
    /// to the bit: across the frame, past its edges, and along each
    /// box's own edge.
    #[test]
    fn a_reader_reads_what_the_local_reads() {
        for (k, local) in zoo().iter().enumerate() {
            let reader = Reader::of(local);
            let mut inside = 0;
            let mut points: Vec<(f32, f32)> = (0..=140)
                .flat_map(|j| {
                    (0..=140).map(move |i| {
                        (
                            -0.2 + 1.4 * i as f32 / 140.0,
                            -0.2 + (ASPECT + 0.4) * j as f32 / 140.0,
                        )
                    })
                })
                .collect();
            if let Some(b) = reader.within.filter(|b| b.iter().all(|v| v.is_finite())) {
                // Either side of each edge of the box, a rounding apart.
                for t in 0..=200 {
                    let f = t as f32 / 200.0;
                    let (u, v) = (b[0] + (b[1] - b[0]) * f, b[2] + (b[3] - b[2]) * f);
                    for e in [b[0], b[0].next_down(), b[1], b[1].next_up()] {
                        points.push((e, v));
                    }
                    for e in [b[2], b[2].next_down(), b[3], b[3].next_up()] {
                        points.push((u, e));
                    }
                }
            }
            points.push((f32::NAN, 0.3));
            points.push((0.3, f32::NAN));
            for (u, v) in points {
                let sample = Some(Sample {
                    lightness: (u * 1.3).clamp(0.0, 1.2),
                    a: 0.1 * (v * 9.0).sin(),
                    b: 0.1 * (u * 7.0).cos(),
                });
                for s in [sample, None] {
                    let (got, want) = (reader.weight(u, v, s), local.weight_sampled(u, v, s));
                    assert!(
                        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                        "mask {k} at ({u}, {v}): {got} for {want}"
                    );
                    inside += usize::from(want > 0.0);
                }
            }
            // Every mask but the empty ones, the two radials apart and
            // the brush not painted yet is something somewhere.
            if !local.mask.is_empty() && k != 7 && k != 9 {
                assert!(inside > 0, "mask {k} is nothing everywhere");
            }
        }
    }

    /// A mask of bounded shapes has a box, and one a linear, a window
    /// or an invert opens has none.
    #[test]
    fn a_box_only_where_the_mask_ends() {
        let zoo = zoo();
        let boxed = |k: usize| Reader::of(&zoo[k]).within.is_some();
        assert!(boxed(0) && boxed(1) && boxed(4) && boxed(7) && boxed(8) && boxed(12));
        assert!(!boxed(2) && !boxed(3) && !boxed(5) && !boxed(15) && !boxed(16));
        // A linear held inside a radial ends where the radial does.
        assert!(boxed(6));
        // Two radials apart, intersected, are nowhere.
        let nowhere = Reader::of(&zoo[7]).within.unwrap();
        assert!(nowhere[0] > nowhere[1]);
    }
}
