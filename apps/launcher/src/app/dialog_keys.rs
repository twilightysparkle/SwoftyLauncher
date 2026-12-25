use std::rc::Rc;

use gpui_kit::component::WindowExt;
use gpui_kit::*;

const DIALOG: &str = "Dialog";

const ARROWS: [(&str, &str); 4] = [
    ("left", "root::TabPrev"),
    ("up", "root::TabPrev"),
    ("right", "root::Tab"),
    ("down", "root::Tab"),
];

pub(crate) fn init(cx: &mut App) {
    bind_arrows(cx);
    cx.intercept_keystrokes(press_focused).detach();
}

/// Enter presses the control that has the focus. With the focus on none, as after a click on the title strip, it
/// does nothing: the dialog's own Enter would run its `on_ok`, which deletes in some questions.
fn press_focused(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let stroke = &event.keystroke;
    if stroke.key != "enter" || stroke.modifiers.modified() {
        return;
    }
    if !event.context_stack.last().is_some_and(|c| c.contains(DIALOG)) {
        return;
    }
    if !window.has_active_dialog(cx) {
        return;
    }
    cx.stop_propagation();
    if !window.focused(cx).is_some_and(|f| f.tab_stop) {
        return;
    }
    window.defer(cx, |window, cx| {
        let keystroke = Keystroke::parse("space").expect("space is a keystroke");
        window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }),
            cx,
        );
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    });
}

fn bind_arrows(cx: &mut App) {
    let Ok(context) = KeyBindingContextPredicate::parse(DIALOG).map(Rc::new) else {
        return;
    };
    let mut bindings = Vec::new();
    for (key, action) in ARROWS {
        match cx
            .build_action(action, None)
            .map_err(|e| e.to_string())
            .and_then(|a| {
                KeyBinding::load(key, a, Some(context.clone()), false, None, cx).map_err(|e| e.to_string())
            }) {
            Ok(binding) => bindings.push(binding),
            Err(e) => crate::app::app_log::note(&format!("ui: no {key} key in dialogs: {e}")),
        }
    }
    cx.bind_keys(bindings);
}

/// Opens a question in a window of its own and presses keys in it, for the tests of the questions that delete.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::component::{Root, TitleBar, WindowExt};
    use gpui_kit::{
        App, AppContext, Context, IntoElement, KeyUpEvent, Keystroke, Modifiers, ParentElement, Render,
        Styled, TestAppContext, VisualTestContext, Window, div, point, px, size,
    };

    const CANCEL: &str = "frame-cancel";
    const OK: &str = "frame-ok";

    struct Page;

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(TitleBar::new())
        }
    }

    /// Counts how often a question did what it asks about.
    #[derive(Clone, Default)]
    pub(crate) struct Deleted(Rc<Cell<usize>>);

    impl Deleted {
        pub(crate) fn add(&self) {
            self.0.set(self.0.get() + 1);
        }
    }

    pub(crate) struct Question<'a> {
        cx: &'a mut VisualTestContext,
        deleted: Deleted,
    }

    impl<'a> Question<'a> {
        pub(crate) fn ask(
            cx: &'a mut TestAppContext,
            open: impl FnOnce(Deleted, &mut Window, &mut App),
        ) -> Self {
            cx.update(|cx| {
                gpui_kit::init(cx);
                crate::ui::theme::init(cx);
                super::init(cx);
                cx.set_reduce_motion(true);
            });
            let (_, cx) = cx.add_window_view(|window, cx| {
                let page = cx.new(|_| Page);
                Root::new(page, window, cx)
            });
            cx.simulate_resize(size(px(1000.), px(800.)));
            let deleted = Deleted::default();
            let count = deleted.clone();
            cx.update(|window, cx| open(count, window, cx));
            let mut question = Self { cx, deleted };
            question.draw();
            question.draw();
            question.still_asks();
            question.cancel_is_marked();
            question
        }

        fn click(&mut self, x: f32, y: f32) {
            self.cx.simulate_click(point(px(x), px(y)), Modifiers::default());
            self.draw();
        }

        fn press(&mut self, keys: &str) {
            self.cx.simulate_keystrokes(keys);
            self.draw();
        }

        fn draw(&mut self) {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        fn is_open(&mut self) -> bool {
            self.cx.update(|window, cx| window.has_active_dialog(cx))
        }

        fn on_a_button(&mut self) -> bool {
            self.cx
                .update(|window, cx| window.focused(cx).is_some_and(|f| f.tab_stop))
        }

        fn framed(&mut self, button: &'static str) -> bool {
            self.cx.debug_bounds(button).is_some()
        }

        /// The focus is on Cancel and shows there, whatever the mouse did.
        #[track_caller]
        fn cancel_is_marked(&mut self) {
            assert!(self.on_a_button());
            assert!(self.framed(CANCEL) && !self.framed(OK));
        }

        #[track_caller]
        fn still_asks(&mut self) {
            assert_eq!(self.deleted.0.get(), 0);
            assert!(self.is_open());
        }

        #[track_caller]
        fn cancelled(&mut self) {
            assert_eq!(self.deleted.0.get(), 0);
            assert!(!self.is_open());
        }

        /// The click takes the focus off the buttons: Enter does nothing, Tab gets back to them and Escape cancels.
        #[track_caller]
        pub(crate) fn title_strip_then_enter_does_nothing(mut self) {
            self.click(500., 10.);
            self.still_asks();
            assert!(!self.on_a_button());
            assert!(!self.framed(CANCEL) && !self.framed(OK));
            self.press("enter");
            self.still_asks();
            self.press("tab");
            self.cancel_is_marked();
            self.press("escape");
            self.cancelled();
        }

        /// Clicks beside the question and on its own edge leave the focus on Cancel, so Enter cancels.
        #[track_caller]
        pub(crate) fn empty_spot_then_enter_cancels(mut self) {
            self.click(60., 700.);
            self.still_asks();
            let surface = self.cx.debug_bounds("dialog-0").expect("the question is drawn");
            let corner = surface.bottom_left();
            self.click(f32::from(corner.x) + 8., f32::from(corner.y) - 8.);
            self.still_asks();
            self.cancel_is_marked();
            self.press("enter");
            self.cancelled();
        }

        #[track_caller]
        pub(crate) fn tab_then_enter_deletes(mut self) {
            self.press("tab");
            assert!(self.framed(OK) && !self.framed(CANCEL));
            self.press("enter");
            assert_eq!(self.deleted.0.get(), 1);
            assert!(!self.is_open());
        }

        #[track_caller]
        pub(crate) fn tab_then_space_deletes(mut self) {
            self.press("tab");
            assert!(self.framed(OK) && !self.framed(CANCEL));
            self.press("space");
            let keystroke = Keystroke::parse("space").unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
            self.draw();
            assert_eq!(self.deleted.0.get(), 1);
            assert!(!self.is_open());
        }

        #[track_caller]
        pub(crate) fn enter_right_away_cancels(mut self) {
            self.press("enter");
            self.cancelled();
        }

        #[track_caller]
        pub(crate) fn escape_cancels(mut self) {
            self.press("escape");
            self.cancelled();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::WindowExt;
    use gpui_kit::{App, TestAppContext, Window};

    use super::testing::{Deleted, Question};
    use crate::ui::Answers;

    fn uninstall(deleted: Deleted, window: &mut Window, cx: &mut App) {
        window.open_alert_dialog(cx, move |alert, _, _| {
            let deleted = deleted.clone();
            alert
                .title("Uninstall this addon?")
                .description("Its files go too.")
                .footer(Answers::new("Uninstall"))
                .on_ok(move |_, _, _| {
                    deleted.add();
                    true
                })
        });
    }

    #[gpui_kit::test]
    fn enter_after_a_click_on_the_title_strip_does_nothing(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).title_strip_then_enter_does_nothing();
    }

    #[gpui_kit::test]
    fn enter_after_a_click_on_an_empty_spot_cancels(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).empty_spot_then_enter_cancels();
    }

    #[gpui_kit::test]
    fn enter_presses_the_button_tab_went_to(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).tab_then_enter_deletes();
    }

    #[gpui_kit::test]
    fn space_presses_the_button_tab_went_to(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).tab_then_space_deletes();
    }

    #[gpui_kit::test]
    fn enter_on_a_question_just_opened_cancels(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).enter_right_away_cancels();
    }

    #[gpui_kit::test]
    fn escape_cancels(cx: &mut TestAppContext) {
        Question::ask(cx, uninstall).escape_cancels();
    }
}
