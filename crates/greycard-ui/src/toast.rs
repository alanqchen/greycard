//! Transient bottom-center toast notifications for status changes and errors.
//!
//! Toasts appear at the bottom center of the active module's content window
//! (above the filmstrip, centered between the left and right sidebars) and
//! automatically disappear after [`TOAST_TTL`] (4 seconds).
//!
//! - Up to [`MAX_TOASTS`] (3) toasts stack vertically, newest at the bottom.
//! - Rapid updates in the same logical `slot` (e.g. `"rating"`, `"flag"`,
//!   `"label"`) replace the existing toast in place and reset its 4-second
//!   timer rather than piling up stale pills.
//! - Distinct notifications (e.g. a rating followed by an AI model error)
//!   stack cleanly and expire independently.

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{App, Shared, State, ToastItem, ToastState};

/// How long each toast stays on screen before expiring automatically.
pub(crate) const TOAST_TTL: Duration = Duration::from_secs(4);

/// Maximum number of simultaneous stacked toasts.
pub(crate) const MAX_TOASTS: usize = 3;

/// Maximum character length so a toast is comfortably readable within 4 s.
const MAX_CHARS: usize = 96;

/// Visual tone for a toast pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Info,
    Warning,
    Error,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Info => "info",
            Kind::Warning => "warning",
            Kind::Error => "error",
        }
    }
}

struct Entry {
    id: i32,
    slot: Option<&'static str>,
    kind: Kind,
    text: String,
    expires_at: Instant,
}

/// Per-window toast queue and auto-dismiss timer.
#[derive(Default)]
pub(crate) struct ToastQueue {
    next_id: i32,
    entries: Vec<Entry>,
    timer: slint::Timer,
}

impl ToastQueue {
    fn prune(&mut self, now: Instant) {
        self.entries.retain(|e| e.expires_at > now);
    }

    fn push_at(
        &mut self,
        now: Instant,
        slot: Option<&'static str>,
        kind: Kind,
        text: String,
    ) -> i32 {
        self.prune(now);
        let text = shorten(&text);
        let expires_at = now + TOAST_TTL;
        if let Some(slot_name) = slot
            && let Some(pos) = self.entries.iter().position(|e| e.slot == Some(slot_name))
        {
            let mut existing = self.entries.remove(pos);
            existing.kind = kind;
            existing.text = text;
            existing.expires_at = expires_at;
            let id = existing.id;
            self.entries.push(existing);
            return id;
        }
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        if self.entries.len() >= MAX_TOASTS {
            self.entries.remove(0);
        }
        self.entries.push(Entry {
            id,
            slot,
            kind,
            text,
            expires_at,
        });
        id
    }

    fn dismiss(&mut self, id: i32) {
        self.entries.retain(|e| e.id != id);
    }

    fn next_expiry(&self, now: Instant) -> Option<Duration> {
        self.entries
            .iter()
            .map(|e| e.expires_at.saturating_duration_since(now))
            .min()
    }

    fn sync(&self, app: &App) {
        let rows: Vec<ToastItem> = self
            .entries
            .iter()
            .map(|e| ToastItem {
                id: e.id,
                text: e.text.as_str().into(),
                kind: e.kind.as_str().into(),
            })
            .collect();
        app.global::<ToastState>()
            .set_items(ModelRc::new(VecModel::from(rows)));
    }
}

/// Shorten a message to one concise line readable within 4 seconds.
fn shorten(raw: &str) -> String {
    let line = raw.lines().next().unwrap_or("").trim();
    if line.chars().count() <= MAX_CHARS {
        return line.to_string();
    }
    let mut out: String = line.chars().take(MAX_CHARS - 1).collect();
    out.push('…');
    out
}

fn schedule(st: &mut State, app: &App) {
    let now = Instant::now();
    let Some(delay) = st.window.toasts.next_expiry(now) else {
        st.window.toasts.timer.stop();
        return;
    };
    let app_weak = app.as_weak();
    st.window.toasts.timer.start(
        slint::TimerMode::SingleShot,
        delay.max(Duration::from_millis(16)),
        move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            crate::STATE.with(|cell| {
                let Some(state) = cell.borrow().clone() else {
                    return;
                };
                if let Ok(mut st) = state.try_borrow_mut() {
                    st.window.toasts.prune(Instant::now());
                    st.window.toasts.sync(&app);
                    schedule(&mut st, &app);
                }
            });
        },
    );
}

/// Show a toast notification in the bottom center of the active content window.
pub(crate) fn push(
    st: &mut State,
    app: &App,
    slot: Option<&'static str>,
    kind: Kind,
    text: impl Into<String>,
) {
    let text = text.into();
    if text.trim().is_empty() {
        return;
    }
    st.window.toasts.push_at(Instant::now(), slot, kind, text);
    st.window.toasts.sync(app);
    schedule(st, app);
}

/// A model's word for the masks: an answer that is no mask (none
/// found), a model missing, or a failure. Said on the status line, as
/// before, and as a toast in the one `"ai"` slot, so a second word
/// replaces the first rather than piling up. Progress is not said
/// here: the plate over the picture has it.
pub(crate) fn said(st: &mut State, app: &App, kind: Kind, text: impl Into<String>) {
    let text = text.into();
    app.set_status(text.as_str().into());
    push(st, app, Some("ai"), kind, text);
}

/// Dismiss a toast by its id.
pub(crate) fn dismiss(st: &mut State, app: &App, id: i32) {
    st.window.toasts.dismiss(id);
    st.window.toasts.sync(app);
    schedule(st, app);
}

/// Wire the Slint `ToastState.dismissed` callback.
pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    let ctx = crate::ui_ctx::UiCtx::state_only(app, state);
    app.global::<ToastState>()
        .on_dismissed(ctx.on1(|app, state, id: i32| {
            dismiss(&mut state.borrow_mut(), &app, id);
        }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_slot_replaces_and_distinct_slots_stack_up_to_max() {
        let mut q = ToastQueue::default();
        let t0 = Instant::now();
        let r1 = q.push_at(t0, Some("rating"), Kind::Info, "Rated 3".into());
        let r2 = q.push_at(
            t0 + Duration::from_secs(1),
            Some("rating"),
            Kind::Info,
            "Rated 5".into(),
        );
        assert_eq!(r1, r2, "same slot replaces in place");
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].text, "Rated 5");

        q.push_at(
            t0 + Duration::from_secs(1),
            Some("flag"),
            Kind::Info,
            "Picked".into(),
        );
        q.push_at(
            t0 + Duration::from_secs(2),
            Some("ai"),
            Kind::Error,
            "Failed to load AI model".into(),
        );
        assert_eq!(q.entries.len(), MAX_TOASTS);

        // Pushing a fourth evicts the oldest ("Rated 5").
        q.push_at(
            t0 + Duration::from_secs(2),
            Some("label"),
            Kind::Info,
            "Red label".into(),
        );
        assert_eq!(q.entries.len(), MAX_TOASTS);
        assert_eq!(q.entries[0].text, "Picked");
        assert_eq!(q.entries[2].text, "Red label");

        // After 4 s from t0+1s, "Picked" expires while newer ones stay.
        q.prune(t0 + Duration::from_secs(5));
        assert_eq!(q.entries.len(), 2);
        assert_eq!(q.entries[0].text, "Failed to load AI model");
    }

    #[test]
    fn long_text_is_shortened_to_one_line() {
        let long = format!("{}\nsecond line", "a".repeat(140));
        let got = shorten(&long);
        assert!(got.ends_with('…'));
        assert_eq!(got.chars().count(), MAX_CHARS);
        assert!(!got.contains('\n'));
    }
}
