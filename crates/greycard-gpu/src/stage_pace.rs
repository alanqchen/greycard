//! How long one submission of a develop's stage is let run, so that
//! the window's frames, which share the queue and wait behind whatever
//! submission runs when they are sent, are drawn on time.
//!
//! The sharpen's submissions have their own budgets
//! ([`crate::SUBMIT_BUDGET`], [`crate::BACKGROUND_BUDGET`]); this is
//! the same for the stages before it and beside it (the CA, the
//! demosaics, the lens, the upload), and a shorter one for the
//! sharpen's while the window draws. A stage cut into more submissions
//! writes the same planes: its pieces are rows or tiles no other piece
//! reads the output of.
//!
//! The local contrast, the dehaze, the lens blur, the effects and the
//! film are cut by [`crate::pace`] instead, to the watchdog's budget
//! whether the window draws or not (§922).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The variable that names the pacing a context starts with: `off`, a
/// count of milliseconds (always), or one with `d` after it (while the
/// window draws).
pub const STAGE_PACE: &str = "GREYCARD_STAGE_PACE";

/// How the stages' submissions are held to a length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pacing {
    /// Each stage's submissions as large as it makes them: as before
    /// the pacing, and for measuring what it costs.
    Off,
    /// No submission longer than this, whatever the window does.
    Always(Duration),
    /// No submission longer than this while the window draws (a frame
    /// in the last [`DRAWING`]); as [`Pacing::Off`] otherwise, so an
    /// open nobody pans or zooms over pays nothing.
    WhileDrawing(Duration),
}

impl Pacing {
    /// The pacing `name` says ([`STAGE_PACE`]'s forms), none for a name
    /// that is not one.
    pub fn named(name: &str) -> Option<Pacing> {
        let ms = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| Duration::from_secs_f64(v / 1e3))
        };
        match name.trim() {
            "off" | "0" => Some(Pacing::Off),
            n => match n.strip_suffix('d') {
                Some(n) => ms(n).map(Pacing::WhileDrawing),
                None => ms(n).map(Pacing::Always),
            },
        }
    }

    /// What a context starts with: the environment's, else
    /// [`DEFAULT`].
    fn from_env() -> Pacing {
        std::env::var(STAGE_PACE)
            .ok()
            .and_then(|v| Pacing::named(&v))
            .unwrap_or(DEFAULT)
    }
}

/// The pacing of a context nothing names one for: half a frame at
/// 60 Hz while the window draws. A panned open's worst frame is a
/// tenth of what it was for a sixth more time, and an open the window
/// rests through, or one with no window, is as it was.
pub const DEFAULT: Pacing = Pacing::WhileDrawing(Duration::from_millis(8));

/// How long after a frame the window counts as drawing: a few frames
/// of a display at 60 Hz, so a pan's frames keep it up and a window at
/// rest lets it go before the next stage's submission.
pub const DRAWING: Duration = Duration::from_millis(100);

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// When the window last drew, nanoseconds after [`epoch`], plus one;
/// zero for never.
static DRAWN: AtomicU64 = AtomicU64::new(0);

/// The window drew a frame now: said by whatever draws on the device
/// the develop shares (the viewport's renderer says it for its own
/// draws).
pub fn frame_drawn() {
    let at = epoch().elapsed().as_nanos() as u64 + 1;
    DRAWN.store(at, Ordering::Relaxed);
}

/// Whether the window drew within [`DRAWING`].
pub fn drawing() -> bool {
    match DRAWN.load(Ordering::Relaxed) {
        0 => false,
        at => {
            let now = epoch().elapsed().as_nanos() as u64 + 1;
            now.saturating_sub(at) <= DRAWING.as_nanos() as u64
        }
    }
}

struct Inner {
    pacing: Mutex<Pacing>,
    /// What each stage has measured of its own speed on this context,
    /// seconds a unit of its work (a row, a tile, a pixel), by the
    /// stage's name: the next run's submissions are sized from it.
    rates: Mutex<HashMap<&'static str, f64>>,
}

/// A context's stage pacing: a hold of it that outlives a context
/// handed to the worker, to switch it and to read it.
#[derive(Clone)]
pub struct StagePace(Arc<Inner>);

impl Default for StagePace {
    fn default() -> Self {
        Self(Arc::new(Inner {
            pacing: Mutex::new(Pacing::from_env()),
            rates: Mutex::default(),
        }))
    }
}

impl StagePace {
    pub fn set(&self, pacing: Pacing) {
        *self.0.pacing.lock().unwrap_or_else(|e| e.into_inner()) = pacing;
    }

    pub fn get(&self) -> Pacing {
        *self.0.pacing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How long a submission may run now, none for as long as the
    /// stage makes it.
    pub fn budget(&self) -> Option<Duration> {
        match self.get() {
            Pacing::Off => None,
            Pacing::Always(b) => Some(b),
            Pacing::WhileDrawing(b) => drawing().then_some(b),
        }
    }

    /// The seconds a unit of `stage`'s work last took here.
    pub(crate) fn rate(&self, stage: &'static str) -> Option<f64> {
        let rates = self.0.rates.lock().unwrap_or_else(|e| e.into_inner());
        rates.get(stage).copied()
    }
}

/// The most pieces a kernel's rows are cut into: on a device too slow
/// for a piece of that size in the budget the pieces run longer
/// instead, so a stage's submissions stay bounded in number.
pub(crate) const MOST_PIECES: u32 = 64;

/// The units of a first piece on a context that has timed none of the
/// kernel: what the first submission is sized to before a rate is known.
/// Small, so it is short on any device, and the next is sized from it.
pub(crate) fn probe_rows(rows: u32) -> u32 {
    rows.div_ceil(MOST_PIECES).max(1)
}

/// The rows of a next piece: as many of the `left` as fit `budget` at
/// `rate` seconds a row, no fewer than a [`MOST_PIECES`]th of `rows`,
/// and with no rate yet that fewest.
pub(crate) fn piece_rows(rows: u32, left: u32, rate: Option<f64>, budget: Duration) -> u32 {
    let fewest = probe_rows(rows);
    let fit = match rate {
        Some(r) => {
            let fit = (budget.as_secs_f64() / r.max(f64::MIN_POSITIVE)).floor();
            if fit.is_finite() {
                fit.clamp(0.0, f64::from(u32::MAX)) as u32
            } else {
                u32::MAX
            }
        }
        None => 0,
    };
    fit.max(fewest).min(left)
}

/// The groups a list of `kernels` run one after another is cut into,
/// each a submission: one when they fit `budget` together at `rate`
/// seconds for all of them, else as many as that takes, of as even a
/// count as can be. The ends of the groups, the last being `kernels`.
pub(crate) fn kernel_groups(kernels: usize, whole: Option<f64>, budget: Duration) -> Vec<usize> {
    let groups = match whole {
        Some(s) => (s / budget.as_secs_f64().max(f64::MIN_POSITIVE)).ceil(),
        None => kernels as f64,
    };
    let groups = if groups.is_finite() {
        (groups.max(1.0) as usize).min(kernels.max(1))
    } else {
        kernels.max(1)
    };
    (1..=groups).map(|g| g * kernels / groups).collect()
}

/// One stage's run under the pacing: its submissions waited for one by
/// one while a budget holds, each timed, and the next sized from the
/// quickest seen. What it learned goes to the context when it is done.
pub(crate) struct Pacer<'a> {
    ctx: &'a crate::Context,
    /// The least seconds a unit each kernel showed this run: a wait
    /// holds the window's frames it stood behind, so the least is the
    /// nearest to the kernel's own.
    best: std::cell::RefCell<HashMap<&'static str, f64>>,
}

impl crate::Context {
    pub(crate) fn pacer(&self) -> Pacer<'_> {
        Pacer {
            ctx: self,
            best: Default::default(),
        }
    }
}

impl Pacer<'_> {
    /// How long a submission may run now: none for as long as the
    /// stage makes it, and under the probe, whose submissions are its
    /// own.
    pub(crate) fn budget(&self) -> Option<Duration> {
        if crate::probe::on() {
            return None;
        }
        self.ctx.pace.budget()
    }

    /// Whether this run may be paced at all: the pacing is not off,
    /// though the window may not be drawing now. What a run sizes its
    /// uniform slots by, since a budget may come while it runs.
    pub(crate) fn armed(&self) -> bool {
        !crate::probe::on() && self.ctx.pace.get() != Pacing::Off
    }

    /// The bytes of a next piece of a transfer `kernel`: `most` with no
    /// budget; under one as many as fit it at the rate seen, no fewer
    /// than a megabyte, and four megabytes before any was timed.
    pub(crate) fn bytes(&self, kernel: &'static str, most: u64) -> u64 {
        let Some(budget) = self.budget() else {
            return most;
        };
        let fit = match self.rate(kernel) {
            Some(r) => {
                let fit = budget.as_secs_f64() / r.max(f64::MIN_POSITIVE);
                if fit.is_finite() {
                    fit.clamp(0.0, u64::MAX as f64) as u64
                } else {
                    u64::MAX
                }
            }
            None => 4 << 20,
        };
        fit.max(1 << 20).min(most)
    }

    /// The seconds a unit of `kernel`'s work takes: this run's least,
    /// else what the context last learned.
    pub(crate) fn rate(&self, kernel: &'static str) -> Option<f64> {
        let best = self.best.borrow().get(kernel).copied();
        best.or_else(|| self.ctx.pace.rate(kernel))
    }

    /// `units` of `kernel`'s work took `took`.
    pub(crate) fn learn(&self, kernel: &'static str, took: Duration, units: f64) {
        if units <= 0.0 {
            return;
        }
        let rate = took.as_secs_f64() / units;
        let mut best = self.best.borrow_mut();
        let e = best.entry(kernel).or_insert(rate);
        *e = e.min(rate);
    }

    /// Submit `encoder`, `units` of `kernel`'s work, and wait for it,
    /// so that nothing is queued behind it but the window's frames.
    pub(crate) fn submit(
        &self,
        kernel: &'static str,
        encoder: wgpu::CommandEncoder,
        units: f64,
    ) -> crate::Result<()> {
        let started = Instant::now();
        let sent = self.ctx.queue.submit(Some(encoder.finish()));
        self.ctx.wait_for(sent)?;
        self.learn(kernel, started.elapsed(), units);
        Ok(())
    }

    /// One kernel's dispatches over `rows` rows of workgroups, each
    /// `per_row` units of its work: `record` is given a pass, the
    /// first row and how many. With no budget, one pass over every row
    /// in `encoder`, as before the pacing. Under one, what `encoder`
    /// holds is submitted and waited for first, then the rows piece by
    /// piece, each a submission of its own waited for.
    pub(crate) fn rows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        kernel: &'static str,
        rows: u32,
        per_row: f64,
        record: &dyn Fn(&mut wgpu::ComputePass<'_>, u32, u32),
    ) -> crate::Result<()> {
        let Some(_) = self.budget() else {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            record(&mut pass, 0, rows);
            return Ok(());
        };
        let held = std::mem::replace(encoder, self.ctx.encoder("paced"));
        let sent = self.ctx.queue.submit(Some(held.finish()));
        self.ctx.wait_for(sent)?;
        let mut row0 = 0;
        while row0 < rows {
            // Asked again each piece: a window that stops drawing lets
            // the rest go in one.
            let n = match self.budget() {
                Some(budget) => {
                    let rate = self.rate(kernel).map(|r| r * per_row);
                    piece_rows(rows, rows - row0, rate, budget)
                }
                None => rows - row0,
            };
            let mut one = self.ctx.encoder("paced");
            {
                let mut pass = one.begin_compute_pass(&Default::default());
                record(&mut pass, row0, n);
            }
            self.submit(kernel, one, f64::from(n) * per_row)?;
            row0 += n;
        }
        Ok(())
    }
}

impl Drop for Pacer<'_> {
    fn drop(&mut self) {
        let mut rates = self
            .ctx
            .pace
            .0
            .rates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (kernel, rate) in self.best.borrow().iter() {
            rates.insert(kernel, *rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pacing_is_named_as_the_variable_names_it() {
        assert_eq!(Pacing::named("off"), Some(Pacing::Off));
        assert_eq!(
            Pacing::named("8"),
            Some(Pacing::Always(Duration::from_millis(8)))
        );
        assert_eq!(
            Pacing::named("4.5d"),
            Some(Pacing::WhileDrawing(Duration::from_micros(4500)))
        );
        assert_eq!(Pacing::named("fast"), None);
        assert_eq!(Pacing::named("-3"), None);
    }

    #[test]
    fn a_piece_is_what_fits_and_never_under_a_sixty_fourth() {
        let b = Duration::from_millis(8);
        // No rate: the fewest.
        assert_eq!(piece_rows(640, 640, None, b), 10);
        // A millisecond a row: eight rows fit, the fewest is ten.
        assert_eq!(piece_rows(640, 640, Some(1e-3), b), 10);
        // A tenth of that: eighty.
        assert_eq!(piece_rows(640, 640, Some(1e-4), b), 80);
        assert_eq!(piece_rows(640, 30, Some(1e-4), b), 30);
        // Everything fits.
        assert_eq!(piece_rows(640, 640, Some(1e-9), b), 640);
        assert_eq!(piece_rows(3, 3, None, b), 1);
    }

    #[test]
    fn kernels_are_grouped_evenly_to_the_budget() {
        let b = Duration::from_millis(8);
        assert_eq!(kernel_groups(16, Some(0.004), b), vec![16]);
        assert_eq!(kernel_groups(16, Some(0.016), b), vec![8, 16]);
        assert_eq!(kernel_groups(16, Some(0.020), b), vec![5, 10, 16]);
        // No rate, or one past a kernel a submission: a kernel each.
        assert_eq!(kernel_groups(3, None, b), vec![1, 2, 3]);
        assert_eq!(kernel_groups(3, Some(1.0), b), vec![1, 2, 3]);
    }

    #[test]
    fn a_budget_while_drawing_is_one_only_after_a_frame() {
        let pace = StagePace::default();
        pace.set(Pacing::Always(Duration::from_millis(8)));
        assert_eq!(pace.budget(), Some(Duration::from_millis(8)));
        pace.set(Pacing::Off);
        assert_eq!(pace.budget(), None);
        pace.set(Pacing::WhileDrawing(Duration::from_millis(8)));
        frame_drawn();
        assert_eq!(pace.budget(), Some(Duration::from_millis(8)));
    }
}
