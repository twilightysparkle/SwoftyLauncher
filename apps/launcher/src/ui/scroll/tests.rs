use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollbarHandle;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement, Modifiers,
    MouseButton, ParentElement, Pixels, Point, Render, ScrollHandle, Size, Styled, TestAppContext,
    VisualTestContext, Window, div, point, px, size,
};

use super::{Motion, PAGE, SETTLE_DISTANCE};
use crate::ui::theme::ScrollArea;

const VIEW: f32 = 200.;
const LONG: f32 = 2000.;
const END: f32 = LONG - VIEW;
const A_PAGE: f32 = VIEW * PAGE;

/// A long page beside a shorter list, with a text box and, once `covered`, a sheet over all of it.
struct Page {
    page: ScrollHandle,
    list: ScrollHandle,
    input: Entity<InputState>,
    focus: FocusHandle,
    covered: bool,
    /// Whether something in front keeps the scroll keys, as the guided tour does.
    guided: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let long = |height: f32| div().flex_none().w_full().h(px(height));
        div()
            .size_full()
            .relative()
            .flex()
            .items_start()
            .track_focus(&self.focus)
            .when(self.guided, |d| {
                d.on_key_down(|ev, _, cx| {
                    if super::is_scroll_key(&ev.keystroke) {
                        cx.stop_propagation();
                    }
                })
            })
            .child(
                div()
                    .w(px(400.))
                    .h(px(VIEW))
                    .scroll_in_frame("page")
                    .along(&self.page)
                    .child(long(LONG)),
            )
            .child(
                div()
                    .w(px(100.))
                    .max_h(px(VIEW))
                    .scroll_y("list")
                    .along(&self.list)
                    .child(long(LONG)),
            )
            .child(div().w(px(200.)).child(Input::new(&self.input)))
            .when(self.covered, |d| d.child(div().absolute().inset_0().occlude()))
    }
}

struct Screen<'a> {
    cx: &'a mut VisualTestContext,
    view: Entity<Page>,
}

impl<'a> Screen<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::theme::init(cx);
            gpui_kit::component::Theme::sync_base(cx);
            super::init(cx);
            cx.set_reduce_motion(true);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Page {
            page: ScrollHandle::new(),
            list: ScrollHandle::new(),
            input: cx.new(|cx| InputState::new(window, cx)),
            focus: cx.focus_handle(),
            covered: false,
            guided: false,
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        let mut screen = Self { cx, view };
        screen.focus_page();
        screen.draw();
        screen
    }

    fn focus_page(&mut self) {
        let focus = self.view.read_with(self.cx, |v, _| v.focus.clone());
        self.cx.update(|window, cx| window.focus(&focus, cx));
        self.draw();
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn down(&mut self, x: f32, y: f32) {
        self.point_at(x, y);
        self.cx
            .simulate_mouse_down(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        self.draw();
    }

    fn up(&mut self, x: f32, y: f32) {
        self.cx
            .simulate_mouse_up(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        self.draw();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.up(x, y);
    }

    fn point_at(&mut self, x: f32, y: f32) {
        self.cx
            .simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
        self.draw();
    }

    fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.draw();
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.draw();
    }

    #[track_caller]
    fn at(&mut self, page: f32, list: f32) {
        let at = self.view.read_with(self.cx, |v, _| {
            [&v.page, &v.list].map(|h| -f32::from(h.offset().y))
        });
        assert!(
            (at[0] - page).abs() < 1. && (at[1] - list).abs() < 1.,
            "the page and the list are at {at:?}, not {:?}",
            [page, list]
        );
    }
}

const BAR: f32 = 394.;

#[gpui_kit::test]
fn a_click_beside_the_thumb_scrolls_a_page_towards_it(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    s.at(0., 0.);
    s.click(BAR, 190.);
    s.at(A_PAGE, 0.);
    s.click(BAR, 190.);
    s.at(2. * A_PAGE, 0.);
    s.click(BAR, 3.);
    s.at(A_PAGE, 0.);
    s.click(BAR, 3.);
    s.click(BAR, 3.);
    s.at(0., 0.);
}

#[gpui_kit::test]
fn holding_the_button_goes_on_until_the_thumb_is_there(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    s.down(BAR, 100.);
    s.at(A_PAGE, 0.);
    for _ in 0..30 {
        s.wait(400);
    }
    let held = s.view.read_with(s.cx, |v, _| -f32::from(v.page.offset().y));
    assert!((END * 0.3..END * 0.7).contains(&held), "{held}");
    s.up(BAR, 100.);
    s.down(BAR, 190.);
    s.up(BAR, 190.);
    s.wait(2000);
    s.at(held + A_PAGE, 0.);
}

#[gpui_kit::test]
fn dragging_the_thumb_follows_the_pointer(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    s.down(BAR, 20.);
    s.at(0., 0.);
    s.cx.simulate_mouse_move(
        point(px(BAR), px(400.)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    s.draw();
    s.at(END, 0.);
    s.up(BAR, 400.);
    s.click(BAR, 3.);
    s.at(END - A_PAGE, 0.);
}

#[gpui_kit::test]
fn keys_scroll_what_the_pointer_is_over_or_else_the_largest_area(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    s.point_at(450., 50.);
    s.press("down");
    s.at(0., 60.);
    s.press("pagedown");
    s.at(0., 60. + A_PAGE);
    s.press("end");
    s.at(0., END);
    s.point_at(600., 500.);
    s.press("pagedown");
    s.at(A_PAGE, END);
    s.press("up");
    s.at(A_PAGE - 60., END);
    s.press("home");
    s.at(0., END);
    s.press("ctrl-end");
    s.at(0., END);
}

#[gpui_kit::test]
fn keys_leave_a_text_box_and_what_is_covered_alone(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    let input = s.view.read_with(s.cx, |v, _| v.input.clone());
    s.cx.update(|window, cx| input.update(cx, |i, cx| i.focus(window, cx)));
    s.draw();
    s.point_at(100., 100.);
    s.press("down");
    s.press("end");
    s.at(0., 0.);
    s.press("pagedown");
    s.at(A_PAGE, 0.);
    s.focus_page();
    s.view.update(s.cx, |v, cx| {
        v.covered = true;
        cx.notify();
    });
    s.draw();
    s.press("pagedown");
    s.at(A_PAGE, 0.);
}

#[gpui_kit::test]
fn a_guide_in_front_keeps_the_scroll_keys_to_itself(cx: &mut TestAppContext) {
    let mut s = Screen::new(cx);
    s.point_at(100., 100.);
    for (guided, to) in [(true, 0.), (false, A_PAGE)] {
        s.view.update(s.cx, |v, cx| {
            v.guided = guided;
            cx.notify();
        });
        s.draw();
        s.press("pagedown");
        s.at(to, 0.);
    }
}

/// A list that turns out longer than it guessed whenever its end is drawn.
struct Growing {
    at: Cell<f32>,
    long: Cell<f32>,
    grows: Cell<u32>,
    /// How far before the end the page stops it, as rounding can.
    short: f32,
}

impl ScrollbarHandle for Growing {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(100.), px(VIEW)))
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), px(self.at.get()))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let end = self.long.get() - VIEW - self.short;
        self.at.set(f32::from(offset.y).max(-end));
    }

    fn content_size(&self) -> Size<Pixels> {
        size(px(100.), px(self.long.get()))
    }
}

impl Growing {
    fn draw(&self) {
        if self.grows.get() > 0 && -self.at.get() >= self.long.get() - VIEW {
            self.grows.set(self.grows.get() - 1);
            self.long.set(self.long.get() + 45.);
        }
    }
}

#[test]
fn going_to_the_end_follows_it_when_the_last_rows_make_the_list_longer() {
    for (distance, end) in [(f32::MAX, true), (LONG, true), (300., false)] {
        let list = Growing {
            at: Cell::new(0.),
            long: Cell::new(LONG),
            grows: Cell::new(3),
            short: 0.,
        };
        let mut motion = Motion::default();
        let mut now = Instant::now();
        motion.last = Some(now);
        motion.pending = motion.bounded(&list, distance);
        let mut frames = 0;
        loop {
            now += Duration::from_millis(16);
            let more = motion.advance(&list, now, false);
            list.draw();
            frames += 1;
            assert!(frames < 200, "it never stops");
            if !more {
                break;
            }
        }
        let to = if end { END + 3. * 45. } else { 300. };
        assert!((-list.at.get() - to).abs() < 1., "{} is not {to}", -list.at.get());
    }
}

/// Runs `motion` at 60 frames a second and returns how far each frame scrolled.
fn frames(motion: &mut Motion, list: &Growing, now: &mut Instant, count: usize) -> Vec<f32> {
    let mut steps = Vec::new();
    for _ in 0..count {
        let from = list.at.get();
        *now += Duration::from_millis(16);
        let more = motion.advance(list, *now, false);
        steps.push(from - list.at.get());
        if !more {
            break;
        }
    }
    steps
}

fn long_list() -> Growing {
    Growing {
        at: Cell::new(0.),
        long: Cell::new(20. * LONG),
        grows: Cell::new(0),
        short: 0.,
    }
}

/// The most the speed changes from one frame to the next.
fn jolt(steps: &[f32]) -> f32 {
    steps.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max)
}

#[test]
fn a_held_button_glides_evenly_and_ends_with_the_thumb_under_the_pointer() {
    let list = long_list();
    let to = -10. * LONG;
    let mut motion = Motion::default();
    let mut now = Instant::now();
    motion.last = Some(now);
    motion.page(&list, point(px(0.), px(to)));
    frames(&mut motion, &list, &mut now, 100);
    assert!((-list.at.get() - A_PAGE).abs() < 1., "one page first");
    assert!(motion.glide());
    let steps = frames(&mut motion, &list, &mut now, 2000);
    assert!(steps.len() < 1000, "it never gets there");
    assert!(steps.iter().all(|s| *s >= 0.));
    assert!(jolt(&steps) < VIEW * 0.03, "{}", jolt(&steps));
    assert!((list.at.get() - to).abs() < 1.);
    assert!(motion.held.is_none());
}

#[test]
fn letting_go_brings_a_glide_to_rest() {
    let list = long_list();
    let mut motion = Motion::default();
    let mut now = Instant::now();
    motion.last = Some(now);
    motion.page(&list, point(px(0.), px(-10. * LONG)));
    motion.glide();
    let glide = frames(&mut motion, &list, &mut now, 90);
    motion.release();
    let rest = frames(&mut motion, &list, &mut now, 200);
    assert!(rest.len() < 60 && rest[0] <= glide[89] && rest[0] > glide[89] / 2.);
    assert!(rest.windows(2).all(|w| w[1] <= w[0] + SETTLE_DISTANCE));
}

#[test]
fn a_held_key_scrolls_evenly() {
    let list = long_list();
    let mut motion = Motion::default();
    let mut now = Instant::now();
    motion.last = Some(now);
    motion.repeats = true;
    let mut steps = Vec::new();
    // Windows repeats a key about 30 times a second, every other frame.
    for _ in 0..60 {
        motion.pending = motion.bounded(&list, motion.pending + 60.);
        steps.extend(frames(&mut motion, &list, &mut now, 2));
    }
    let steady = &steps[60..];
    let (low, high) = steady
        .iter()
        .fold((f32::MAX, 0f32), |(l, h), s| (l.min(*s), h.max(*s)));
    assert!(high / low < 1.25, "{low} to {high}");
}

#[test]
fn a_list_that_stops_just_short_of_its_end_comes_to_rest_there() {
    for short in [0.00012, 0.001, 0.1] {
        let list = Growing { short, ..long_list() };
        let mut motion = Motion::default();
        let mut now = Instant::now();
        motion.last = Some(now);
        motion.pending = motion.bounded(&list, f32::MAX);
        let steps = frames(&mut motion, &list, &mut now, 300);
        assert!(steps.len() < 300, "{short} before the end it never stops");
        assert!((-list.at.get() - (20. * LONG - VIEW)).abs() <= 2. * short);
        // Another notch of the wheel there has nowhere to go, so an area around it may take it.
        motion.pending = motion.bounded(&list, 60.);
        assert_eq!(motion.pending, 0.);
    }
}

/// Lists placed by a margin and by a position of their own.
struct Placed(ScrollHandle, ScrollHandle);

impl Render for Placed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let long = || div().flex_none().w_full().h(px(LONG));
        div()
            .size_full()
            .relative()
            .flex()
            .items_start()
            .child(
                div()
                    .w(px(100.))
                    .h(px(VIEW))
                    .mt(px(30.))
                    .ml(px(20.))
                    .scroll_y("margin")
                    .along(&self.0)
                    .child(long()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(40.))
                    .left(px(300.))
                    .w(px(100.))
                    .h(px(VIEW))
                    .scroll_in_frame("position")
                    .along(&self.1)
                    .child(long()),
            )
    }
}

#[gpui_kit::test]
fn margins_and_a_position_place_the_whole_area(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::ui::theme::init(cx);
        gpui_kit::component::Theme::sync_base(cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| Placed(ScrollHandle::new(), ScrollHandle::new()));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let (margin, position) = view.read_with(cx, |v, _| (v.0.bounds(), v.1.bounds()));
    let at = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(100.), px(VIEW)));
    assert_eq!(margin, at(20., 30.));
    assert_eq!(position, at(300., 40.));
}
