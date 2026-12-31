//! A preset's preview: another edit of the open frame, developed whole
//! while the pointer rests on the preset ([`super::Job::Preview`]).
//!
//! It walks as a develop aside does, on points of its own, so nothing of
//! the frame's develop is written. It stops when the window no longer
//! wants it ([`super::supersede`]).
//!
//! The slow part of a develop is its base: the demosaic, the denoise, and
//! the lens correction. A preview that made a base of its own leaves it
//! here, one stopped after its base among them. The next preview starts
//! from whichever kept base takes it furthest, and so does the develop of
//! the preset once it is clicked ([`Previews::take_for`]).

use std::sync::Arc;

use greycard_edit::Edit;

use super::base::FrameKept;
use super::{Ai, Deliver, Input, Outcome, Round, develop_round, window_steps};
use crate::stages::{Keep, Steps};
use crate::walk::{Hold, Place};

/// The bases previews of the open frame made, the newest last.
#[derive(Default)]
pub(super) struct Previews {
    kept: Vec<FrameKept>,
}

/// The lens database and the learned denoiser's answers kept on disk.
type Stores<'a> = (
    Option<&'a greycard_ai::DenoiseCache>,
    Option<&'a greycard_lens::Database>,
);

impl Previews {
    /// The most bases kept: each is a picture of the frame's size.
    const MOST: usize = 3;

    pub(super) fn clear(&mut self) {
        self.kept.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.kept.len()
    }

    /// The bytes held beside what the open frame keeps.
    pub(super) fn bytes(&self) -> u64 {
        self.kept.iter().map(FrameKept::picture_bytes).sum()
    }

    /// Let go of the oldest bases until `fits` says the bytes left do.
    pub(super) fn fit(&mut self, fits: impl Fn(u64) -> bool) {
        while !self.kept.is_empty() && !fits(self.bytes()) {
            self.kept.remove(0);
        }
    }

    /// The base kept here that takes a walk of `steps` further than what
    /// the frame's own develop kept does, if one does.
    fn furthest(&self, own: Option<&FrameKept>, steps: &Steps, plan: &[Place]) -> Option<usize> {
        let own = own.map_or(0, |h| h.kept.start(steps, plan));
        self.kept
            .iter()
            .enumerate()
            .map(|(i, h)| (i, h.kept.start(steps, plan)))
            .filter(|(_, at)| *at > own)
            .max_by_key(|(_, at)| *at)
            .map(|(i, _)| i)
    }

    /// The frame as a preview left it, for its own develop of `edit` at
    /// `turn` to go on from: only where that starts further along than
    /// from what the frame keeps (`own`). Its base is a new one for the
    /// frame, so the masks are made against it as against any new base.
    pub(super) fn take_for(
        &mut self,
        own: Option<&FrameKept>,
        input: &Input,
        (edit, turn): (&Edit, u8),
        lenses: Option<&greycard_lens::Database>,
        lent: bool,
    ) -> Option<FrameKept> {
        let facts = input.walked().facts(turn);
        let (steps, plan) = steps_of(edit, &facts, lenses, lent);
        let i = self.furthest(own, &steps, &plan)?;
        let mut taken = self.kept.remove(i);
        taken.stamp = own.map_or(0, |h| h.stamp) + 1;
        Some(taken)
    }

    /// Keep the base a preview made, or made and then stopped, where it
    /// is not the frame's own: in memory alone, without the learned
    /// denoiser's pair, whose answer is kept on disk.
    fn keep(&mut self, own: Option<&FrameKept>, mut made: FrameKept) {
        let Some(base) = made.kept.picture(Keep::Base).cloned() else {
            return;
        };
        let same = |h: &FrameKept| {
            h.kept
                .picture(Keep::Base)
                .is_some_and(|b| Arc::ptr_eq(b, &base))
        };
        if own.is_some_and(same) {
            return;
        }
        made.kept.shelve();
        drop(made.kept.drop_pair());
        made.planes = None;
        made.mask_picture = None;
        made.guide = Arc::new(greycard_render::finish::Guide::NONE);
        made.developed_as = None;
        made.printed = None;
        made.edges = None;
        made.for_edges = None;
        self.kept.retain(|h| !same(h));
        self.kept.push(made);
        if self.kept.len() > Self::MOST {
            self.kept.remove(0);
        }
    }
}

/// The window's list for `edit`, and where each step runs.
fn steps_of(
    edit: &Edit,
    facts: &crate::stages::Facts,
    lenses: Option<&greycard_lens::Database>,
    lent: bool,
) -> (Steps, Vec<Place>) {
    let (steps, plan) = window_steps(edit, facts, lenses, lent);
    let plan = if lent {
        plan
    } else {
        vec![Place::Cpu; plan.len()]
    };
    (steps, plan)
}

/// Develop `edit` of the open frame for a preview, from the furthest of
/// what `own` keeps and the bases of the previews before it. None when
/// `hold` stopped it; the base it had made by then is kept.
#[allow(clippy::too_many_arguments)]
pub(super) fn develop_preview(
    input: &Input,
    (edit, turn, generation): (&Edit, u8, u64),
    own: Option<&FrameKept>,
    previews: &mut Previews,
    ai: &mut Ai,
    stores: Stores<'_>,
    gpu: &mut Option<greycard_gpu::Context>,
    deliver: &Deliver,
    hold: &dyn Hold,
) -> Option<Outcome> {
    let facts = input.walked().facts(turn);
    let (steps, plan) = steps_of(edit, &facts, stores.1, gpu.is_some());
    let mut frame = FrameKept::new(&facts);
    let own = own.filter(|h| h.facts == frame.facts);
    let from = match previews.furthest(own, &steps, &plan) {
        Some(i) => Some(&previews.kept[i]),
        None => own,
    };
    if let Some(h) = from {
        frame.kept = h.kept.clone();
        frame.stamp = h.stamp;
        frame.turn = h.turn;
        frame.edit = h.edit.clone();
        frame.print = h.print;
        frame.image = h.image.clone();
        frame.meta = h.meta.clone();
    }
    let mut round = Round::aside().superseded();
    let mut held = Some(frame);
    // A hover downloads nothing. After a panic the worker restores this.
    let fetch = ai.quiet_fetch.take();
    let (outcome, _) = develop_round(
        input, edit, turn, generation, &mut held, ai, stores, gpu, deliver, &mut round, hold,
    );
    ai.quiet_fetch = fetch;
    if let Some(made) = held {
        previews.keep(own, made);
    }
    (!round.gave_way).then_some(outcome)
}
