//! Shared callback-wiring context for `greycard-ui` panel installers.
//!
//! Replaces the repeated `let (state, worker, weak) = (state.clone(), worker.clone(), app.as_weak());`
//! and `let Some(app) = weak.upgrade() else { return; };` preambles across `app.on_*` callbacks.

use std::rc::Rc;

use slint::{ComponentHandle, Weak};

use crate::worker::Worker;
use crate::{App, Shared};

/// Cheaply cloneable handle to the window's shared state, optional worker, and weak `App`.
#[derive(Clone)]
pub(crate) struct UiCtx {
    state: Rc<Shared>,
    worker: Option<Rc<Worker>>,
    app: Weak<App>,
}

impl UiCtx {
    /// Context for installers that have both `State` and `Worker`.
    pub(crate) fn new(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) -> Self {
        Self {
            state: state.clone(),
            worker: Some(worker.clone()),
            app: app.as_weak(),
        }
    }

    /// Context for state-only installers (no worker handle needed).
    pub(crate) fn state_only(app: &App, state: &Rc<Shared>) -> Self {
        Self {
            state: state.clone(),
            worker: None,
            app: app.as_weak(),
        }
    }

    /// Build a 0-arg callback closure that upgrades `App` and invokes `f(app, &state)`.
    pub(crate) fn on(
        &self,
        mut f: impl FnMut(App, &Rc<Shared>) + 'static,
    ) -> impl FnMut() + 'static {
        let ctx = self.clone();
        move || {
            if let Some(app) = ctx.app.upgrade() {
                f(app, &ctx.state);
            }
        }
    }

    /// Build a 1-arg callback closure that upgrades `App` and invokes `f(app, &state, arg)`.
    pub(crate) fn on1<A>(
        &self,
        mut f: impl FnMut(App, &Rc<Shared>, A) + 'static,
    ) -> impl FnMut(A) + 'static {
        let ctx = self.clone();
        move |a| {
            if let Some(app) = ctx.app.upgrade() {
                f(app, &ctx.state, a);
            }
        }
    }

    /// Build a 2-arg callback closure that upgrades `App` and invokes `f(app, &state, a, b)`.
    pub(crate) fn on2<A, B>(
        &self,
        mut f: impl FnMut(App, &Rc<Shared>, A, B) + 'static,
    ) -> impl FnMut(A, B) + 'static {
        let ctx = self.clone();
        move |a, b| {
            if let Some(app) = ctx.app.upgrade() {
                f(app, &ctx.state, a, b);
            }
        }
    }

    /// Build a 0-arg callback closure with worker access.
    pub(crate) fn on_w(
        &self,
        mut f: impl FnMut(App, &Rc<Shared>, &Rc<Worker>) + 'static,
    ) -> impl FnMut() + 'static {
        let ctx = self.clone();
        move || {
            if let Some(app) = ctx.app.upgrade() {
                let worker = ctx.worker.as_ref().expect("UiCtx built with worker");
                f(app, &ctx.state, worker);
            }
        }
    }

    /// Build a 1-arg callback closure with worker access.
    pub(crate) fn on1_w<A>(
        &self,
        mut f: impl FnMut(App, &Rc<Shared>, &Rc<Worker>, A) + 'static,
    ) -> impl FnMut(A) + 'static {
        let ctx = self.clone();
        move |a| {
            if let Some(app) = ctx.app.upgrade() {
                let worker = ctx.worker.as_ref().expect("UiCtx built with worker");
                f(app, &ctx.state, worker, a);
            }
        }
    }
}
