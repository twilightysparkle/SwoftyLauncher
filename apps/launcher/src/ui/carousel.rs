//! A row of cards dragged sideways with the mouse: it follows the pointer, runs on when let go and comes to rest
//! on a card. A drag never clicks what it started on; a press that stays put still does. The wheel scrolls it
//! sideways, and a vertical wheel over it goes to the page.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// How far the pointer travels from the press, in window pixels, before the press is a drag.
const DRAG_FROM: f32 = 5.;
/// How long the speed of a released row carries it on.
const FLING_SECONDS: f32 = 0.26;
/// The stretch of a drag its release speed is read from.
const SAMPLED: Duration = Duration::from_millis(90);
const TOO_SHORT: Duration = Duration::from_millis(10);

fn drags(travel: f32) -> bool {
    travel.abs() > DRAG_FROM
}

/// The speed of a pointer that moved `travel` in `took`, in pixels a second.
fn speed(travel: f32, took: Duration) -> f32 {
    if took <= TOO_SHORT {
        0.
    } else {
        travel / took.as_secs_f32()
    }
}

/// Where a row asked to scroll `to` comes to rest: on a card `step` apart from the next, or at the end once that
/// is nearer than half a card.
fn rest(to: f32, max: f32, step: f32) -> f32 {
    let max = max.max(0.);
    let to = to.clamp(0., max);
    if step <= 0. {
        to
    } else if to > max - step / 2. {
        max
    } else {
        ((to / step).round() * step).min(max)
    }
}

/// Where an arrow sends a row scrolled to `at`: on by the whole cards that fit in `visible`, at least one.
fn paged(at: f32, visible: f32, step: f32, forward: bool) -> f32 {
    let by = if step <= 0. {
        visible
    } else {
        step * (visible / step).floor().max(1.)
    };
    if forward { at + by } else { at - by }
}

fn glide_time(distance: f32) -> Duration {
    Duration::from_secs_f32((0.26 + distance.abs() * 0.00035).min(0.62))
}

fn eased(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

struct Press {
    x: f32,
    from: f32,
    dragging: bool,
    moves: VecDeque<(Instant, f32)>,
}

#[derive(Default)]
struct State {
    press: Option<Press>,
    /// Bumped to stop the glide under way.
    glide: u64,
    step: f32,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    took: Duration,
    generation: u64,
    view: EntityId,
}

/// Where a row is scrolled to, and the drag or glide moving it. Clones share it.
#[derive(Clone, Default)]
pub(crate) struct Carousel {
    scroll: ScrollHandle,
    state: Rc<RefCell<State>>,
}

impl Carousel {
    /// How far the row is scrolled from its start.
    fn at(&self) -> f32 {
        -self.scroll.offset().x.as_f32()
    }

    fn max(&self) -> f32 {
        self.scroll.max_offset().x.as_f32().max(0.)
    }

    fn set(&self, at: f32) {
        let x = Pixels::from(-at.clamp(0., self.max()));
        self.scroll.set_offset(point(x, self.scroll.offset().y));
    }

    /// Whether there is more of the row before it and after it.
    pub(crate) fn ends(&self) -> (bool, bool) {
        let at = self.at();
        (at > 1., at < self.max() - 1.)
    }

    fn stop(&self) {
        self.state.borrow_mut().glide += 1;
    }

    /// Scrolls on by the cards in view, for the arrow buttons.
    pub(crate) fn page(&self, forward: bool, view: EntityId, window: &mut Window, cx: &mut App) {
        let step = self.state.borrow().step;
        let visible = self.scroll.bounds().size.width.as_f32();
        self.glide_to(paged(self.at(), visible, step, forward), view, window, cx);
    }

    fn glide_to(&self, to: f32, view: EntityId, window: &mut Window, cx: &mut App) {
        self.stop();
        let (step, generation) = {
            let state = self.state.borrow();
            (state.step, state.glide)
        };
        let (from, to) = (self.at(), rest(to, self.max(), step));
        if cx.reduce_motion() || (to - from).abs() < 0.5 {
            self.set(to);
            cx.notify(view);
            return;
        }
        let glide = Glide {
            from,
            to,
            start: Instant::now(),
            took: glide_time(to - from),
            generation,
            view,
        };
        self.animate(glide, window);
        cx.notify(view);
    }

    fn animate(&self, glide: Glide, window: &mut Window) {
        let row = self.clone();
        window.on_next_frame(move |window, cx| {
            if row.state.borrow().glide != glide.generation {
                return;
            }
            let t = glide.start.elapsed().as_secs_f32() / glide.took.as_secs_f32();
            row.set(glide.from + (glide.to - glide.from) * eased(t));
            cx.notify(glide.view);
            if t < 1. {
                row.animate(glide, window);
            }
        });
    }

    fn pressed(&self, x: f32) {
        self.stop();
        let at = self.at();
        self.state.borrow_mut().press = Some(Press {
            x,
            from: at,
            dragging: false,
            moves: VecDeque::from([(Instant::now(), x)]),
        });
    }

    /// Follows the pointer at `x`: true while it drags the row.
    fn moved(&self, x: f32) -> bool {
        let to = {
            let mut state = self.state.borrow_mut();
            let Some(press) = state.press.as_mut() else {
                return false;
            };
            press.dragging |= drags(x - press.x);
            if !press.dragging {
                return false;
            }
            let now = Instant::now();
            press.moves.push_back((now, x));
            while press.moves.len() > 1 && press.moves.front().is_some_and(|m| now - m.0 > SAMPLED) {
                press.moves.pop_front();
            }
            press.from - (x - press.x)
        };
        self.set(to);
        true
    }

    /// Lets go at `x`: where a dragged row is flung to, or `None` for a press that never dragged.
    fn released(&self, x: f32) -> Option<f32> {
        let press = self.state.borrow_mut().press.take()?;
        if !press.dragging {
            return None;
        }
        let speed = press
            .moves
            .front()
            .map_or(0., |&(at, from)| speed(x - from, at.elapsed()));
        Some(self.at() - speed * FLING_SECONDS)
    }

    fn dragging(&self) -> bool {
        self.state.borrow().press.as_ref().is_some_and(|p| p.dragging)
    }

    /// `content`, a row wider than its place, in cards `step` apart.
    pub(crate) fn row<T: 'static>(
        &self,
        id: impl Into<ElementId>,
        content: impl IntoElement,
        step: f32,
        cx: &Context<T>,
    ) -> Div {
        self.state.borrow_mut().step = step;
        let view = cx.entity_id();
        div()
            .relative()
            .w_full()
            .child(self.input(view))
            .child(
                div()
                    .id(id)
                    .w_full()
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .child(div().flex_shrink_0().child(content)),
            )
            // Over the cards while they are dragged, so none of them is hovered or clicked.
            .when(self.dragging(), |d| {
                d.child(div().absolute().top_0().left_0().size_full().occlude())
            })
    }

    /// Listens for the drag. It is painted before the cards, so it hears the pointer before they do.
    fn input(&self, view: EntityId) -> impl IntoElement + use<> {
        let row = self.clone();
        let drawn = self.ends();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                if row.ends() != drawn {
                    cx.defer(move |cx| cx.notify(view));
                }
                let shielded = row.dragging();
                if shielded {
                    window.set_window_cursor_style(CursorStyle::ClosedHand);
                }
                window.on_mouse_event({
                    let (row, hitbox) = (row.clone(), hitbox.clone());
                    move |e: &MouseDownEvent, phase, window, _| {
                        if phase == DispatchPhase::Capture
                            && e.button == MouseButton::Left
                            && hitbox.is_hovered(window)
                        {
                            row.pressed(e.position.x.as_f32());
                        }
                    }
                });
                window.on_mouse_event({
                    let row = row.clone();
                    move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || row.state.borrow().press.is_none() {
                            return;
                        }
                        if e.pressed_button != Some(MouseButton::Left) {
                            // The button came up where the window couldn't hear it.
                            if let Some(to) = row.released(e.position.x.as_f32()) {
                                row.glide_to(to, view, window, cx);
                            }
                        } else if row.moved(e.position.x.as_f32()) {
                            cx.notify(view);
                        }
                    }
                });
                window.on_mouse_event({
                    let row = row.clone();
                    move |e: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || e.button != MouseButton::Left {
                            return;
                        }
                        if let Some(to) = row.released(e.position.x.as_f32()) {
                            row.glide_to(to, view, window, cx);
                            // Let go before the cover over the cards was drawn: keep the click from them.
                            if !shielded {
                                cx.stop_propagation();
                            }
                        }
                    }
                });
                window.on_mouse_event({
                    let (row, hitbox) = (row.clone(), hitbox.clone());
                    move |e: &ScrollEvent, phase, window, _| {
                        if phase == DispatchPhase::Capture
                            && hitbox.should_handle_scroll(window)
                            && !e.delta.pixel_delta(window.line_height()).x.is_zero()
                        {
                            row.stop();
                        }
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, drags, eased, glide_time, paged, rest, speed};

    #[test]
    fn a_press_that_stays_put_is_a_click_and_one_that_travels_is_a_drag() {
        assert!(!drags(0.));
        assert!(!drags(5.));
        assert!(!drags(-5.));
        assert!(drags(6.));
        assert!(drags(-40.));
    }

    #[test]
    fn a_row_let_go_comes_to_rest_on_a_card_or_at_its_end() {
        assert_eq!(rest(-50., 900., 200.), 0.);
        assert_eq!(rest(290., 900., 200.), 200.);
        assert_eq!(rest(310., 900., 200.), 400.);
        assert_eq!(rest(820., 900., 200.), 900.);
        assert_eq!(rest(5000., 900., 200.), 900.);
        assert_eq!(rest(120., 0., 200.), 0.);
    }

    #[test]
    fn an_arrow_moves_by_the_whole_cards_in_view() {
        assert_eq!(paged(0., 700., 200., true), 600.);
        assert_eq!(paged(600., 700., 200., false), 0.);
        assert_eq!(paged(0., 150., 200., true), 200.);
    }

    #[test]
    fn a_flick_is_as_fast_as_it_moved_and_a_tiny_one_is_still() {
        assert!((speed(90., Duration::from_millis(90)) - 1000.).abs() < 0.01);
        assert_eq!(speed(40., Duration::from_millis(4)), 0.);
        assert_eq!(eased(0.), 0.);
        assert_eq!(eased(2.), 1.);
        assert!(glide_time(10_000.) <= Duration::from_millis(621));
    }
}
