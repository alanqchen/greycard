//! A mouse's back and forward side buttons over the whole window.
//!
//! Slint hands a press to the topmost TouchArea under the pointer,
//! whatever the button, and nothing beneath it hears it, so no element
//! of ours sees a side button everywhere: over the picture the viewport
//! has it, over the strip a cell, over a pane a slider. We read the
//! window's own events instead, before Slint routes them, and ask the
//! window (`side-button`) whether the press is its. Which it is, is
//! Settings' to say (`side-buttons`). "Photo", the default: in the
//! Loupe a step to the frame before or after, as the arrows step, and
//! elsewhere not taken, so the grid's side buttons go back and forward
//! by the press Slint gives it. "Back and forward": through the
//! screens shown (`panel::visited`), the same in every module and
//! view. A press taken goes no further, nor does its release; one not
//! taken (a sheet, a menu or a field on top too) goes on to Slint as
//! before.
//!
//! We act on the press, as the keys for the same do. A button does not
//! repeat, and a second press without a release between is not taken
//! again.
//!
//! The same hook keeps the window's `menu-up` with Slint's own popups
//! before each event goes on (`menu_up`), so a menu opened while a text
//! box had the focus holds the step here and every surface's press.
//! It also tells the stall watch (`stall`) what it hears, and ends a
//! develop slider's hold at the left button's release or as the window
//! loses the focus (`edit::hold_ends`), whichever slider is left to
//! hear it. The hook is
//! installed by `window_events`, which holds the window's frames while
//! it is minimized as well.

use slint::ComponentHandle;
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};

use crate::App;

/// What the side buttons have heard: each button held, and whether its
/// press was taken; Shift as the keyboard last reported it.
#[derive(Debug, Default)]
pub(crate) struct SideButtons {
    held: [bool; 2],
    taken: [bool; 2],
    shift: bool,
}

impl SideButtons {
    /// One of the window's events: a side button's press or release,
    /// or a change of the modifiers. PreventDefault for a press the
    /// window took and for that press's release.
    pub(crate) fn event(&mut self, app: &App, event: &WindowEvent) -> EventResult {
        menu_up(app);
        heard(event);
        match event {
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
            }
            // A button held as the window lost the keyboard may never
            // report its release here. What its press was is kept: a
            // release that does come still goes with its press.
            WindowEvent::Focused(false) => {
                self.held = [false; 2];
                crate::panel::edit::hold_ends(app);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // Not ours, but the section drags': a left release ends
                // any that no header in hand will end (app.slint,
                // `section-release-seen`). It goes on to Slint as ever.
                // So does a develop slider's hold, whose slider may have
                // gone with a sheet or a tab before it heard the release.
                if *button == MouseButton::Left && *state == ElementState::Released {
                    app.invoke_section_release_seen();
                    crate::panel::edit::hold_ends(app);
                }
                let i = match button {
                    MouseButton::Back => 0,
                    MouseButton::Forward => 1,
                    _ => return EventResult::Propagate,
                };
                let taken = match state {
                    ElementState::Pressed if !self.held[i] => {
                        self.held[i] = true;
                        self.taken[i] = app.invoke_side_button(i == 0, self.shift);
                        self.taken[i]
                    }
                    ElementState::Pressed => self.taken[i],
                    ElementState::Released => {
                        self.held[i] = false;
                        std::mem::take(&mut self.taken[i])
                    }
                };
                if taken {
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        EventResult::Propagate
    }
}

/// The window's `menu-up` set from Slint's own list of its popups: a
/// context menu, a sub-menu, or a combo box's list up, tooltips not
/// counting. The keys' focus says so only when they had it as the
/// menu opened; a menu opened from a text box or a slider took the
/// focus from that instead. Called before each of the window's events
/// is dispatched, so every surface asking `menu-shown` on that event
/// has the answer as it stands; it lags a close only until the next
/// event, and nothing reads it between.
pub(crate) fn menu_up(app: &App) {
    let up = popups(app) > 0;
    if app.get_menu_up() != up {
        app.set_menu_up(up);
    }
}

/// How many of Slint's popups are up on `app`'s window, tooltips not
/// counting.
pub(crate) fn popups(app: &App) -> usize {
    use slint::private_unstable_api::re_exports::{WindowInner, WindowKind};
    WindowInner::from_pub(app.window())
        .active_popups()
        .iter()
        .filter(|p| !matches!(p.window_kind, WindowKind::ToolTip))
        .count()
}

/// What the stall watch (`stall`) hears of the window's events: the
/// presses, the redraws winit delivers, and the focus and occlusion.
fn heard(event: &WindowEvent) {
    use crate::panel::stall;
    let now = std::time::Instant::now;
    match event {
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            ..
        } => stall::pressed(now()),
        WindowEvent::RedrawRequested => stall::redraw_delivered(now()),
        WindowEvent::Focused(on) => stall::focused(*on, now()),
        WindowEvent::Occluded(on) => stall::occluded(*on, now()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use slint::platform::{Key, PointerEventButton};
    use slint::winit_030::winit::event::{DeviceId, Modifiers};
    use slint::winit_030::winit::keyboard::ModifiersState;

    use super::*;
    use crate::testing::{click_with, folder, press, state_for, window};

    fn button(state: ElementState, back: bool) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: if back {
                MouseButton::Back
            } else {
                MouseButton::Forward
            },
        }
    }

    /// A click of a side button as winit reports it: what the window's
    /// events did with the press and with the release.
    fn side(b: &mut SideButtons, app: &App, back: bool) -> (bool, bool) {
        let prevented = |r| matches!(r, EventResult::PreventDefault);
        let down = prevented(b.event(app, &button(ElementState::Pressed, back)));
        let up = prevented(b.event(app, &button(ElementState::Released, back)));
        (down, up)
    }

    /// A window set to go back and forward by the side buttons, whose
    /// way back and forward is counted, not taken, and whose frame
    /// steps are counted too.
    fn visits_of(app: &App) -> (Rc<RefCell<Vec<bool>>>, Rc<RefCell<usize>>) {
        app.set_side_buttons("Back and forward".into());
        let visits = Rc::new(RefCell::new(Vec::new()));
        let seen = visits.clone();
        app.on_visit(move |back| seen.borrow_mut().push(back));
        let steps = Rc::new(RefCell::new(0));
        let seen = steps.clone();
        app.on_step(move |_, _| *seen.borrow_mut() += 1);
        (visits, steps)
    }

    fn steps_of(app: &App) -> Rc<RefCell<Vec<(i32, bool)>>> {
        let steps = Rc::new(RefCell::new(Vec::new()));
        let seen = steps.clone();
        app.on_step(move |by, extend| seen.borrow_mut().push((by, extend)));
        steps
    }

    /// As the window starts, the buttons are the photo's: in the Loupe,
    /// back and forward are the arrows' step, taken with their release,
    /// and Shift adds, as Shift with an arrow does. A held button steps
    /// once, even should its press come twice.
    #[test]
    fn back_and_forward_step_in_the_loupe_as_the_window_starts() {
        let app = window(5);
        assert_eq!(app.get_side_buttons(), "Photo");
        let steps = steps_of(&app);
        let mut b = SideButtons::default();
        app.set_culling(true);
        assert_eq!(side(&mut b, &app, true), (true, true));
        assert_eq!(side(&mut b, &app, false), (true, true));
        // The arrows, for the record of what the buttons match.
        press(&app, Key::LeftArrow);
        press(&app, Key::RightArrow);
        assert_eq!(
            *steps.borrow(),
            [(-1, false), (1, false), (-1, false), (1, false)]
        );
        steps.borrow_mut().clear();
        b.event(
            &app,
            &WindowEvent::ModifiersChanged(Modifiers::from(ModifiersState::SHIFT)),
        );
        side(&mut b, &app, false);
        b.event(
            &app,
            &WindowEvent::ModifiersChanged(Modifiers::from(ModifiersState::empty())),
        );
        side(&mut b, &app, true);
        assert_eq!(*steps.borrow(), [(1, true), (-1, false)]);
        steps.borrow_mut().clear();
        let prevented = |r| matches!(r, EventResult::PreventDefault);
        assert!(prevented(
            b.event(&app, &button(ElementState::Pressed, true))
        ));
        assert!(prevented(
            b.event(&app, &button(ElementState::Pressed, true))
        ));
        assert!(prevented(
            b.event(&app, &button(ElementState::Released, true))
        ));
        assert_eq!(*steps.borrow(), [(-1, false)]);
        // The Cull of a developed frame too.
        app.set_culling(false);
        app.set_cull_developed(true);
        side(&mut b, &app, false);
        assert_eq!(*steps.borrow(), [(-1, false), (1, false)]);
        // Not under a sheet, nor a slider holding the keys.
        app.set_keys_open(true);
        assert_eq!(side(&mut b, &app, true), (false, false), "a sheet");
        app.set_keys_open(false);
        let sliders = app.global::<crate::SliderKeys>();
        sliders.set_holder(1);
        assert_eq!(side(&mut b, &app, true), (false, false), "a slider");
        sliders.set_holder(0);
        assert_eq!(steps.borrow().len(), 2);
    }

    /// The photo's buttons step nothing in Develop, the Library grid or
    /// the lightbox, and the press goes on to Slint: the grid's own
    /// side buttons go back and forward.
    #[test]
    fn the_photo_s_buttons_step_nothing_out_of_the_loupe() {
        use i_slint_backend_testing::ElementHandle;
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = state_for(&app, folder(3));
        let steps = steps_of(&app);
        let visits = Rc::new(RefCell::new(Vec::new()));
        let seen = visits.clone();
        app.on_visit(move |back| seen.borrow_mut().push(back));
        let mut b = SideButtons::default();
        assert_eq!(side(&mut b, &app, true), (false, false), "Develop");
        press(&app, "g");
        assert!(app.get_grid_open());
        assert_eq!(side(&mut b, &app, false), (false, false), "the grid");
        press(&app, "l");
        assert!(app.get_lightbox());
        assert_eq!(side(&mut b, &app, true), (false, false), "the lightbox");
        press(&app, "l");
        // Cull with the grid over it is the grid.
        app.set_culling(true);
        assert!(app.get_grid_open());
        assert_eq!(side(&mut b, &app, true), (false, false), "Cull's grid");
        assert!(steps.borrow().is_empty());
        assert!(visits.borrow().is_empty());
        // What Slint does with the press it is passed on: the grid's.
        app.invoke_grid_range(0.0, 773.0, 8, 0.0);
        let cell = ElementHandle::find_by_element_id(&app, "GridSheet::ct")
            .next()
            .expect("a grid cell");
        let (at, size) = (cell.absolute_position(), cell.size());
        click_with(
            &app,
            PointerEventButton::Back,
            at.x + size.width / 2.0,
            at.y + size.height / 2.0,
        );
        assert_eq!(*visits.borrow(), [true]);
        assert!(steps.borrow().is_empty());
    }

    /// The ends as the arrows have them: back on the first frame and
    /// forward on the last stay where they are, and each step lands
    /// where the arrow's would, through the browser's own step.
    #[test]
    fn the_ends_hold_as_the_arrows_do() {
        let app = window(3);
        let (_state, _worker) = state_for(&app, folder(3));
        let mut b = SideButtons::default();
        app.set_culling(true);
        app.set_selected(0);
        side(&mut b, &app, true);
        assert_eq!(app.get_selected(), 0, "back on the first");
        side(&mut b, &app, false);
        assert_eq!(app.get_selected(), 1);
        side(&mut b, &app, false);
        side(&mut b, &app, false);
        assert_eq!(app.get_selected(), 2, "forward on the last");
        // The arrows from the same place land the same.
        press(&app, Key::RightArrow);
        assert_eq!(app.get_selected(), 2);
        side(&mut b, &app, true);
        press(&app, Key::LeftArrow);
        assert_eq!(app.get_selected(), 0);
        press(&app, Key::LeftArrow);
        assert_eq!(app.get_selected(), 0);
    }

    /// Set to go back and forward, the buttons are the same in every
    /// module and view: Develop,
    /// Library's grid, its Loupe and its lightbox each ask for the
    /// screen before or after, taken with the release, and step no
    /// photo. A held button asks once, even should its press come twice.
    #[test]
    fn back_and_forward_are_the_same_in_every_view() {
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = state_for(&app, folder(3));
        let (visits, steps) = visits_of(&app);
        let mut b = SideButtons::default();
        assert_eq!(side(&mut b, &app, true), (true, true), "Develop");
        press(&app, "g");
        assert!(app.get_grid_open());
        assert_eq!(side(&mut b, &app, false), (true, true), "the grid");
        press(&app, "l");
        assert!(app.get_lightbox());
        assert_eq!(side(&mut b, &app, true), (true, true), "the lightbox");
        press(&app, "l");
        app.set_culling(true);
        app.set_grid_open(false);
        assert_eq!(app.get_library_view(), "loupe");
        assert_eq!(side(&mut b, &app, false), (true, true), "the Loupe");
        assert_eq!(*visits.borrow(), [true, false, true, false]);
        assert_eq!(*steps.borrow(), 0, "no photo stepped");
        visits.borrow_mut().clear();
        let prevented = |r| matches!(r, EventResult::PreventDefault);
        assert!(prevented(
            b.event(&app, &button(ElementState::Pressed, true))
        ));
        assert!(prevented(
            b.event(&app, &button(ElementState::Pressed, true))
        ));
        assert!(prevented(
            b.event(&app, &button(ElementState::Released, true))
        ));
        assert_eq!(*visits.borrow(), [true]);
        // Other buttons are Slint's as ever.
        let other = WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        };
        assert!(matches!(b.event(&app, &other), EventResult::Propagate));
    }

    /// A backend with no window events to read (the tests' own) still
    /// has the grid's side buttons, by the press Slint gives its cell.
    #[test]
    fn the_grid_s_own_press_asks_too() {
        use i_slint_backend_testing::ElementHandle;
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = state_for(&app, folder(3));
        let (visits, steps) = visits_of(&app);
        press(&app, "g");
        app.invoke_grid_range(0.0, 773.0, 8, 0.0);
        let cell = ElementHandle::find_by_element_id(&app, "GridSheet::ct")
            .next()
            .expect("a cell on the sheet");
        let (at, size) = (cell.absolute_position(), cell.size());
        click_with(
            &app,
            PointerEventButton::Back,
            at.x + size.width / 2.0,
            at.y + size.height / 2.0,
        );
        assert_eq!(*visits.borrow(), [true]);
        assert_eq!(*steps.borrow(), 0);
    }

    /// A sheet, a menu, or a text field on top: nothing is asked under
    /// it, and the press is left to what is on top.
    #[test]
    fn a_sheet_menu_or_field_on_top_keeps_the_screen() {
        let app = window(5);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (_state, _worker) = state_for(&app, folder(5));
        let (visits, _steps) = visits_of(&app);
        let mut b = SideButtons::default();
        app.set_culling(true);
        app.set_keys_open(true);
        assert_eq!(side(&mut b, &app, true), (false, false), "the keys sheet");
        app.set_keys_open(false);
        app.set_export_open(true);
        assert_eq!(side(&mut b, &app, false), (false, false), "export");
        app.set_export_open(false);
        app.global::<crate::Typing>().set_boxes(1);
        assert_eq!(side(&mut b, &app, true), (false, false), "a text box");
        app.global::<crate::Typing>().set_boxes(0);
        app.global::<crate::Typing>().set_editing(true);
        assert_eq!(side(&mut b, &app, true), (false, false), "a typed value");
        app.global::<crate::Typing>().set_editing(false);
        let sliders = app.global::<crate::SliderKeys>();
        sliders.set_holder(1);
        assert_eq!(side(&mut b, &app, true), (false, false), "a slider");
        sliders.set_holder(0);
        assert!(visits.borrow().is_empty());
        // The frame menu up over the strip.
        let (x, y) = crate::testing::strip_cell(&app, 1);
        click_with(&app, PointerEventButton::Right, x, y);
        assert!(app.get_menu_up());
        assert_eq!(side(&mut b, &app, true), (false, false), "a menu");
        press(&app, Key::Escape);
        assert!(!app.get_menu_up());
        assert!(visits.borrow().is_empty());
        // With all of them gone, back.
        assert_eq!(side(&mut b, &app, true), (true, true));
        assert_eq!(*visits.borrow(), [true]);
    }

    /// A menu opened while a text box has the focus: the box loses it,
    /// not the keys, so `menu-up` is had from Slint's popups as the
    /// next event comes in, and the press waits for the menu to close.
    /// The help menu is opened as its key opens it, which moves no
    /// focus. The grid's side buttons under a tile's menu are
    /// `tree`'s test.
    #[test]
    fn a_menu_opened_from_a_text_box_holds_the_press() {
        use slint::platform::update_timers_and_animations as settle;
        let app = window(5);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        // Library's right sidebar out, METADATA in it over the loupe.
        app.set_library_right_away(false);
        let (_state, _worker) = state_for(&app, folder(5));
        let (visits, _steps) = visits_of(&app);
        let typing = app.global::<crate::Typing>();
        let popups = || {
            slint::private_unstable_api::re_exports::WindowInner::from_pub(app.window())
                .active_popups()
                .len()
        };
        let mut b = SideButtons::default();
        app.set_culling(true);
        app.set_panel_tab(crate::panel::cull::CULL_TAB.into());
        app.invoke_select(1);
        settle();
        let (at, size) = crate::testing::by_id(&app, "MetaSection::title-field");
        crate::testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        settle();
        assert_eq!(typing.get_boxes(), 1, "the box has the focus");
        app.set_help_menu_shown(true);
        settle();
        assert_eq!(popups(), 1, "the help menu");
        assert_eq!(typing.get_boxes(), 0, "the menu took the box's focus");
        assert!(!app.get_menu_up(), "the keys never had it to lose");
        assert_eq!(side(&mut b, &app, true), (false, false));
        assert!(app.get_menu_up(), "had from the popups");
        assert!(visits.borrow().is_empty());
        // Closed, the box has its focus back and holds the press as a
        // box does; let go, back.
        press(&app, Key::Escape);
        settle();
        assert_eq!(popups(), 0);
        assert_eq!(typing.get_boxes(), 1, "back to the box");
        assert_eq!(side(&mut b, &app, true), (false, false), "the box");
        assert!(!app.get_menu_up(), "the menu is gone");
        typing.invoke_close_all();
        settle();
        assert_eq!(side(&mut b, &app, true), (true, true));
        assert_eq!(*visits.borrow(), [true]);
    }

    /// A press taken, the window losing the keyboard before its
    /// release (Alt-Tab), and the release coming after all: it goes
    /// with its press, not on to Slint alone.
    #[test]
    fn a_release_after_focus_lost_goes_with_its_press() {
        let app = window(5);
        let (visits, _steps) = visits_of(&app);
        let mut b = SideButtons::default();
        let prevented = |r| matches!(r, EventResult::PreventDefault);
        assert!(prevented(
            b.event(&app, &button(ElementState::Pressed, false))
        ));
        b.event(&app, &WindowEvent::Focused(false));
        assert!(prevented(
            b.event(&app, &button(ElementState::Released, false))
        ));
        // A press after it is a press of its own.
        assert_eq!(side(&mut b, &app, false), (true, true));
        assert_eq!(*visits.borrow(), [false, false]);
    }
}
