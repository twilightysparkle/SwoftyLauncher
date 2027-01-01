use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis, ScrollbarHandle};
use gpui_kit::*;

const WHEEL_LINE_HEIGHT: f32 = 20.;
const DECAY_SECONDS: f32 = 0.04;
const SETTLE_DISTANCE: f32 = 0.25;
/// How much of what shows a click beside the thumb scrolls by. The rest stays in view to read on from.
const PAGE: f32 = 0.875;
const HOLD_DELAY: Duration = Duration::from_millis(300);
/// How often a held button scrolls a page when motion is reduced. It glides otherwise.
const HOLD_REPEAT: Duration = Duration::from_millis(120);
/// How fast a glide gets, and how soon, in what shows per second.
const GLIDE_SPEED: f32 = 10.;
const GLIDE_GAIN: f32 = 12.;
/// The seconds a glide takes to slow down before the thumb is under the pointer.
const GLIDE_EASE: f32 = 0.12;
/// The longest a frame counts for in a glide, so one that came late does not show as a leap.
const LATE_FRAME: f32 = 0.05;
/// Slower than one press, so the repeats of a held key run into each other.
const REPEAT_DECAY_SECONDS: f32 = 0.1;
/// What an arrow key scrolls, the same as a notch of the wheel.
const KEY_LINES: f32 = 3.;

/// A press beside the thumb: the way it scrolls, and the offset that puts the thumb under the pointer.
#[derive(Clone, Copy)]
struct Held {
    way: f32,
    to: f32,
    /// The pixels a second it glides at, once it was held for a while.
    speed: Option<f32>,
}

#[derive(Default)]
struct Motion {
    pending: f32,
    /// Whether it moves sideways.
    across: bool,
    /// What the last press left unscrolled, so quick clicks add up.
    carry: f32,
    held: Option<Held>,
    /// Whether it goes to the very end. A list guesses the height of what it has not drawn yet, so the end can move
    /// away once the last rows are drawn.
    to_end: bool,
    /// Whether a key repeats while the last one still moves.
    repeats: bool,
    dragging: bool,
    last: Option<Instant>,
    scheduled: bool,
    generation: u64,
}

impl Motion {
    fn cancel(&mut self) {
        self.pending = 0.;
        self.held = None;
        self.to_end = false;
        self.repeats = false;
        self.last = None;
        self.scheduled = false;
        self.generation = self.generation.wrapping_add(1);
    }

    fn elapsed(&mut self, now: Instant) -> f32 {
        self.last
            .replace(now)
            .map_or(0., |last| now.duration_since(last).as_secs_f32())
    }

    fn step(&mut self, now: Instant, reduced: bool) -> f32 {
        let elapsed = self.elapsed(now);
        let decay = if self.repeats {
            REPEAT_DECAY_SECONDS
        } else {
            DECAY_SECONDS
        };
        let step = if reduced || self.pending.abs() < SETTLE_DISTANCE {
            self.pending
        } else {
            self.pending * (1. - (-elapsed / decay).exp())
        };
        self.pending -= step;
        step
    }

    fn press(&mut self) {
        let left = self.pending;
        self.cancel();
        self.carry = left;
    }

    /// Scrolls a page towards `to`, the offset that would bring the thumb to a click beside it.
    fn page(&mut self, handle: &impl ScrollbarHandle, to: Point<Pixels>) {
        let from = handle.offset();
        let across = to.x != from.x;
        let (at, to) = (along(from, across), along(to, across));
        if at == to {
            return;
        }
        let way = (at - to).signum();
        if across != self.across || self.carry * way < 0. {
            self.carry = 0.;
        }
        self.across = across;
        self.pending = std::mem::take(&mut self.carry);
        self.held = Some(Held { way, to, speed: None });
        self.add_page(handle, way);
    }

    /// Scrolls one page more while the button stays down, until the thumb is under the pointer.
    fn page_again(&mut self, handle: &impl ScrollbarHandle) -> bool {
        let Some(held) = self.held else { return false };
        let lands = along(handle.offset(), self.across) - self.pending;
        if (lands - held.to) * held.way <= viewport(handle, self.across) / 2. {
            self.held = None;
            return false;
        }
        self.add_page(handle, held.way);
        true
    }

    /// Turns a press that is still held into a glide.
    fn glide(&mut self) -> bool {
        let Some(held) = &mut self.held else { return false };
        held.speed = Some(0.);
        self.pending = 0.;
        self.to_end = false;
        true
    }

    /// The next piece of a glide at `speed`: faster at first, and slower as the thumb nears the pointer.
    fn glide_on(&mut self, handle: &impl ScrollbarHandle, held: Held, speed: f32, now: Instant) -> bool {
        let elapsed = self.elapsed(now).min(LATE_FRAME);
        let view = viewport(handle, self.across);
        let rest = (along(handle.offset(), self.across) - held.to) * held.way;
        let speed = (speed + GLIDE_GAIN * view * elapsed)
            .min(GLIDE_SPEED * view)
            .min(rest / GLIDE_EASE);
        if rest < SETTLE_DISTANCE {
            self.held = None;
            // Under the very end the list may still grow, as it does for the End key.
            self.to_end = held.way > 0. && self.left(handle) < 1.;
            self.land(handle);
            return self.to_end;
        }
        self.held = Some(Held {
            speed: Some(speed),
            ..held
        });
        scroll_by(handle, self.across, held.way * speed * elapsed);
        true
    }

    /// The button is up: a glide comes to rest instead of stopping short.
    fn release(&mut self) {
        if let Some(Held {
            way,
            speed: Some(speed),
            ..
        }) = self.held.take()
        {
            self.pending = way * speed * DECAY_SECONDS;
        }
    }

    /// Takes over from a click on the bar, for something that scrolls down.
    fn turn_down(&mut self) {
        self.held = None;
        self.repeats = false;
        if std::mem::take(&mut self.across) {
            self.pending = 0.;
        }
    }

    fn add_page(&mut self, handle: &impl ScrollbarHandle, way: f32) {
        let distance = way * PAGE * viewport(handle, self.across);
        self.pending = self.bounded(handle, self.pending + distance);
    }

    /// `distance` cut off at the edges, so repeated events cannot queue motion past them.
    fn bounded(&mut self, handle: &impl ScrollbarHandle, distance: f32) -> f32 {
        let at = along(handle.offset(), self.across);
        let left = self.left(handle);
        self.to_end = distance > 0. && distance >= left;
        distance.clamp(at.min(0.), left)
    }

    /// How far it is to the end. Rounding can leave a page just short of it for good, so that counts as there.
    fn left(&self, handle: &impl ScrollbarHandle) -> f32 {
        let left = along(handle.offset(), self.across) + max_offset(handle, self.across);
        if left < SETTLE_DISTANCE { 0. } else { left }
    }

    /// Puts a scroll to the end that is as good as there right on it, where the last rows are drawn.
    fn land(&mut self, handle: &impl ScrollbarHandle) {
        if self.to_end && self.left(handle) == 0. {
            self.pending = 0.;
            scroll_by(handle, self.across, SETTLE_DISTANCE);
        }
    }

    /// Scrolls what is due at `now` and says whether to go on in the next frame.
    fn advance(&mut self, handle: &impl ScrollbarHandle, now: Instant, reduced: bool) -> bool {
        if let Some((held, speed)) = self.held.and_then(|h| Some((h, h.speed?))) {
            return self.glide_on(handle, held, speed, now);
        }
        if self.to_end {
            self.pending = self.left(handle);
        }
        if self.pending == 0. {
            self.to_end = false;
            return false;
        }
        let step = self.step(now, reduced);
        if step != 0. && !scroll_by(handle, self.across, step) {
            self.pending = 0.;
        }
        self.land(handle);
        // At the end it looks once more, when the rows there have been drawn.
        self.pending != 0. || self.to_end
    }
}

/// A scroll handle for the scroll bar only. The bar asks for the spot under a click beside its thumb; this
/// scrolls a page that way instead. Dragging the thumb still goes where the pointer is.
#[derive(Clone)]
struct Paged<H> {
    handle: H,
    motion: Rc<RefCell<Motion>>,
}

impl<H: ScrollbarHandle + Clone> Paged<H> {
    fn go(&self, go: Go, view: EntityId, window: &mut Window, cx: &mut App) -> bool {
        {
            let mut state = self.motion.borrow_mut();
            state.turn_down();
            let distance = match go {
                Go::Lines(lines) => lines * WHEEL_LINE_HEIGHT,
                Go::Pages(pages) => pages * PAGE * viewport(&self.handle, false),
                Go::Top => f32::MIN,
                Go::Bottom => f32::MAX,
            };
            let on_the_way = if state.pending * distance < 0. {
                0.
            } else {
                state.pending
            };
            state.repeats = on_the_way != 0.;
            state.pending = state.bounded(&self.handle, on_the_way + distance);
            if state.pending == 0. {
                return false;
            }
        }
        start(&self.handle, &self.motion, view, window, cx);
        true
    }
}

impl<H: ScrollbarHandle> ScrollbarHandle for Paged<H> {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.handle.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        self.handle.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let mut motion = self.motion.borrow_mut();
        if motion.dragging {
            self.handle.set_offset(offset);
        } else {
            motion.page(&self.handle, offset);
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        self.handle.content_size()
    }

    fn start_drag(&self) {
        self.motion.borrow_mut().dragging = true;
        self.handle.start_drag();
    }

    fn end_drag(&self) {
        self.motion.borrow_mut().dragging = false;
        self.handle.end_drag();
    }
}

/// Clones share one motion, so a handle kept in a map can be used where the page is drawn.
#[derive(Default, Clone)]
pub(crate) struct SmoothScroll(Rc<RefCell<Motion>>);

impl SmoothScroll {
    pub(crate) fn cancel(&self) {
        self.0.borrow_mut().cancel();
    }

    pub(crate) fn wrap<H: ScrollbarHandle + Clone, T: 'static>(
        &self,
        content: impl IntoElement,
        handle: &H,
        cx: &Context<T>,
    ) -> Div {
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(content)
            .child(self.overlay(handle, cx))
    }

    /// `body` in a column that fills the space left and scrolls along `handle` with this motion.
    pub(crate) fn area<T: 'static>(
        &self,
        id: impl Into<ElementId>,
        body: Stateful<Div>,
        handle: &ScrollHandle,
        cx: &Context<T>,
    ) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(handle)
                    .child(body.flex_none()),
            )
            .child(self.overlay(handle, cx))
    }

    pub(crate) fn overlay<H: ScrollbarHandle + Clone, T: 'static>(&self, handle: &H, cx: &Context<T>) -> Div {
        let view = cx.entity_id();
        let wheel_handle = handle.clone();
        let motion = self.0.clone();
        // A helper call site can create multiple independent scrollbars in one view.
        let id = ElementId::NamedInteger("smooth-scroll".into(), Rc::as_ptr(&self.0) as u64);
        let bar = ScrollBar {
            motion: Some(self.clone()),
            ..ScrollBar::new(id, handle, ScrollbarAxis::Vertical)
        };
        div()
            .absolute()
            .inset_0()
            .child(bar)
            .on_scroll(move |event, window, cx| {
                gpui_kit::base::apply_system_reduce_motion(cx);
                let mut state = motion.borrow_mut();
                let ScrollDelta::Lines(delta) = event.delta else {
                    // Preserve the trackpad's pixel precision and native momentum.
                    state.cancel();
                    return;
                };
                if delta.y == 0. || !delta.y.is_finite() {
                    return;
                }
                let distance = -delta.y * WHEEL_LINE_HEIGHT;
                let at = wheel_handle.offset().y;
                let max = max_offset(&wheel_handle, false);
                if (distance < 0. && at >= px(0.)) || (distance > 0. && f32::from(at) <= -max) {
                    state.cancel();
                    return;
                }
                cx.stop_propagation();
                state.turn_down();
                if state.pending * distance < 0. {
                    state.pending = 0.;
                }
                let distance = state.pending + distance;
                state.pending = state.bounded(&wheel_handle, distance);
                drop(state);
                start(&wheel_handle, &motion, view, window, cx);
            })
    }
}

/// A scroll bar for an area that scrolls along `handle` itself. It lies over its parent, which has to be positioned.
/// A click beside the thumb scrolls a page towards the pointer, and holding it goes on until the thumb is there.
#[derive(IntoElement)]
pub(crate) struct ScrollBar<H: ScrollbarHandle + Clone> {
    id: ElementId,
    handle: H,
    axis: ScrollbarAxis,
    motion: Option<SmoothScroll>,
}

impl<H: ScrollbarHandle + Clone> ScrollBar<H> {
    pub(crate) fn new(id: impl Into<ElementId>, handle: &H, axis: ScrollbarAxis) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            axis,
            motion: None,
        }
    }
}

impl<H: ScrollbarHandle + Clone> RenderOnce for ScrollBar<H> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let view = window.current_view();
        let motion = self.motion.unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "motion"), cx, |_, _| SmoothScroll::default())
                .read(cx)
                .clone()
        });
        let paged = Paged {
            handle: self.handle,
            motion: motion.0,
        };
        let area = window.use_keyed_state((self.id.clone(), "area"), cx, |window, cx| {
            let area = cx.weak_entity();
            let areas = &mut cx.default_global::<Areas>().0;
            areas.retain(|(_, a)| a.upgrade().is_some());
            areas.push((window.window_handle().window_id(), area));
            Area::default()
        });
        area.update(cx, |area, _| {
            // A table's bar for its columns leaves the keys to the one for its rows.
            area.scroll = (self.axis != ScrollbarAxis::Horizontal).then(|| {
                let paged = paged.clone();
                Rc::new(move |go, window: &mut Window, cx: &mut App| paged.go(go, view, window, cx))
                    as Rc<Scroll>
            });
        });
        let pressed = paged.clone();
        let (up, up_out) = (paged.motion.clone(), paged.motion.clone());
        div()
            .absolute()
            .inset_0()
            .capture_any_mouse_down(move |_, window, cx| {
                pressed.motion.borrow_mut().press();
                // The scroll bar gets the press after this, so what it asked for is known once the event is over.
                let Paged { handle, motion } = pressed.clone();
                window.defer(cx, move |window, cx| {
                    start(&handle, &motion, view, window, cx);
                    if motion.borrow().held.is_some() {
                        hold(handle, motion, view, window, cx);
                    }
                });
            })
            .capture_any_mouse_up(move |_, _, _| up.borrow_mut().release())
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| up_out.borrow_mut().release())
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                        area.update(cx, |area, _| area.hitbox = Some(hitbox));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                Scrollbar::new(&paged)
                    .id(self.id)
                    .axis(self.axis)
                    .viewport_from_layout(),
            )
    }
}

/// Where a key scrolls to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    Lines(f32),
    Pages(f32),
    Top,
    Bottom,
}

impl Go {
    fn of(keystroke: &Keystroke) -> Option<Self> {
        if keystroke.modifiers.modified() {
            return None;
        }
        Some(match keystroke.key.as_str() {
            "up" => Self::Lines(-KEY_LINES),
            "down" => Self::Lines(KEY_LINES),
            "pageup" => Self::Pages(-1.),
            "pagedown" => Self::Pages(1.),
            "home" => Self::Top,
            "end" => Self::Bottom,
            _ => return None,
        })
    }
}

/// Scrolls and says whether there was anything left to scroll that way.
type Scroll = dyn Fn(Go, &mut Window, &mut App) -> bool;

/// An area that keys can scroll, for as long as its scroll bar is drawn.
#[derive(Default)]
struct Area {
    scroll: Option<Rc<Scroll>>,
    hitbox: Option<Hitbox>,
}

#[derive(Default)]
struct Areas(Vec<(WindowId, WeakEntity<Area>)>);

impl Global for Areas {}

/// Lets the keys that nothing else uses scroll the window they are pressed in.
pub(crate) fn init(cx: &mut App) {
    cx.observe_keystrokes(|event, window, cx| {
        // An action is what a control made of the key.
        if event.action.is_some() {
            return;
        }
        let Some(go) = Go::of(&event.keystroke) else {
            return;
        };
        let typing = event.context_stack.iter().any(|c| c.contains("Input"));
        if !typing || matches!(go, Go::Pages(_)) {
            scroll_window(go, window, cx);
        }
    })
    .detach();
}

/// Scrolls the area under the pointer, from the innermost out, or else the largest one that nothing covers.
fn scroll_window(go: Go, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let mut areas: Vec<(Hitbox, Rc<Scroll>)> = cx
        .default_global::<Areas>()
        .0
        .iter()
        .filter(|(at, _)| *at == id)
        .filter_map(|(_, area)| area.upgrade())
        .collect::<Vec<_>>()
        .iter()
        .filter_map(|area| {
            let area = area.read(cx);
            Some((area.hitbox.clone()?, area.scroll.clone()?))
        })
        .collect();
    let size = |hitbox: &Hitbox| f32::from(hitbox.size.width) * f32::from(hitbox.size.height);
    areas.sort_by(|a, b| size(&a.0).total_cmp(&size(&b.0)));
    let under: Vec<_> = areas
        .iter()
        .filter(|(hitbox, _)| hitbox.id.should_handle_scroll(window))
        .collect();
    if !under.is_empty() {
        let _ = under.iter().any(|(_, scroll)| scroll(go, window, cx));
        return;
    }
    let _ = areas
        .iter()
        .rev()
        .filter(|(hitbox, _)| hitbox.is_hovered_at(hitbox.center(), window))
        .collect::<Vec<_>>()
        .iter()
        .any(|(_, scroll)| scroll(go, window, cx));
}

/// Whether `keystroke` scrolls when nothing else uses it.
pub(crate) fn is_scroll_key(keystroke: &Keystroke) -> bool {
    Go::of(keystroke).is_some()
}

/// How a [`Scrolled`] element takes part in the scrolling.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// It moves, with its padding and borders.
    Content,
    /// It is the frame the content moves in, so its borders stay put.
    Frame,
}

/// An element that scrolls down, with the launcher's scroll bar over its right edge.
#[derive(IntoElement)]
pub struct Scrolled<E: InteractiveElement + Styled + ParentElement + Element> {
    id: ElementId,
    element: E,
    part: Part,
    handle: Option<ScrollHandle>,
}

impl<E: InteractiveElement + Styled + ParentElement + Element> Scrolled<E> {
    pub(super) fn content(id: impl Into<ElementId>, element: E) -> Self {
        Self {
            id: id.into(),
            element,
            part: Part::Content,
            handle: None,
        }
    }

    pub(super) fn frame(id: impl Into<ElementId>, element: E) -> Self {
        Self {
            part: Part::Frame,
            ..Self::content(id, element)
        }
    }

    /// Scrolls along `handle`, for a view that moves or reads the position itself.
    pub fn along(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

impl<E: InteractiveElement + Styled + ParentElement + Element> Styled for Scrolled<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E: InteractiveElement + Styled + ParentElement + Element> InteractiveElement for Scrolled<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element.interactivity()
    }
}

impl<E: InteractiveElement + Styled + ParentElement + Element> ParentElement for Scrolled<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements)
    }
}

impl<E: InteractiveElement + Styled + ParentElement + Element + 'static> RenderOnce for Scrolled<E> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let handle = self.handle.unwrap_or_else(|| {
            window
                .use_keyed_state(id.clone(), cx, |_, _| ScrollHandle::default())
                .read(cx)
                .clone()
        });
        let outer = take_outer_style(self.element.style());
        let area = (id.clone(), "area");
        let area = match self.part {
            Part::Frame => {
                let style = self.element.style();
                (style.min_size, style.max_size) = Default::default();
                (style.flex_grow, style.flex_shrink, style.flex_basis) = Default::default();
                style.align_self = None;
                self.element
                    .id(area)
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .into_any_element()
            }
            Part::Content => {
                // Left on the content, the maximum height would keep it from ever being taller than the area.
                self.element.style().max_size.height = None;
                let content = self.element.id((id.clone(), "content"));
                div()
                    .id(area)
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&handle)
                    .child(content.flex_none().h_auto().min_h_full())
                    .into_any_element()
            }
        };
        // The area is a flex item in here, so a maximum height on the outside holds it too.
        let around = div().id(id.clone()).relative().flex().flex_col();
        match self.part {
            Part::Frame => around,
            Part::Content => around.size_full(),
        }
        .refine_style(&outer)
        .child(base::ScrollBounce::new((id.clone(), "bounce"), &handle, area))
        .child(ScrollBar::new((id, "bar"), &handle, ScrollbarAxis::Vertical))
    }
}

/// The part of `style` that places an element in its parent, for the element drawn around it. What would place
/// it a second time in there is taken out.
fn take_outer_style(style: &mut StyleRefinement) -> StyleRefinement {
    StyleRefinement {
        size: style.size.clone(),
        min_size: style.min_size.clone(),
        max_size: style.max_size.clone(),
        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: style.flex_basis,
        align_self: style.align_self,
        margin: std::mem::take(&mut style.margin),
        position: style.position.take(),
        inset: std::mem::take(&mut style.inset),
        overflow: PointRefinement {
            x: None,
            y: Some(Overflow::Hidden),
        },
        ..Default::default()
    }
}

fn along(offset: Point<Pixels>, across: bool) -> f32 {
    f32::from(if across { offset.x } else { offset.y })
}

fn viewport(handle: &impl ScrollbarHandle, across: bool) -> f32 {
    let size = handle.viewport_bounds().size;
    f32::from(if across { size.width } else { size.height })
}

fn max_offset(handle: &impl ScrollbarHandle, across: bool) -> f32 {
    let size = handle.content_size();
    let content = f32::from(if across { size.width } else { size.height });
    (content - viewport(handle, across)).max(0.)
}

fn scroll_by(handle: &impl ScrollbarHandle, across: bool, distance: f32) -> bool {
    let at = handle.offset();
    let next = (along(at, across) - distance).clamp(-max_offset(handle, across), 0.);
    handle.set_offset(if across {
        point(px(next), at.y)
    } else {
        point(at.x, px(next))
    });
    next != along(at, across)
}

/// Sets what `motion` still has to scroll in motion, unless it moves already.
fn start<H: ScrollbarHandle + Clone>(
    handle: &H,
    motion: &Rc<RefCell<Motion>>,
    view: EntityId,
    window: &mut Window,
    cx: &mut App,
) {
    let mut state = motion.borrow_mut();
    let glides = state.held.is_some_and(|h| h.speed.is_some());
    if state.pending == 0. && !glides {
        return;
    }
    if cx.reduce_motion() {
        let more = state.advance(handle, Instant::now(), true);
        cx.notify(view);
        if !more {
            return;
        }
    }
    if state.scheduled {
        return;
    }
    state.last = Some(Instant::now());
    state.scheduled = true;
    schedule(handle.clone(), motion.clone(), view, state.generation, window);
}

fn hold<H: ScrollbarHandle + Clone>(
    handle: H,
    motion: Rc<RefCell<Motion>>,
    view: EntityId,
    window: &mut Window,
    cx: &mut App,
) {
    let generation = motion.borrow().generation;
    window
        .spawn(cx, async move |cx| {
            let mut wait = HOLD_DELAY;
            loop {
                cx.background_executor().timer(wait).await;
                wait = HOLD_REPEAT;
                let more = cx.update(|window, cx| {
                    let pages = cx.reduce_motion();
                    let held = {
                        let mut state = motion.borrow_mut();
                        state.generation == generation
                            && if pages {
                                state.page_again(&handle)
                            } else {
                                state.glide()
                            }
                    };
                    if held {
                        start(&handle, &motion, view, window, cx);
                    }
                    held && pages
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
}

fn schedule<H: ScrollbarHandle + Clone>(
    handle: H,
    motion: Rc<RefCell<Motion>>,
    view: EntityId,
    generation: u64,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        let mut state = motion.borrow_mut();
        if state.generation != generation {
            return;
        }
        state.scheduled = false;
        let more = state.advance(&handle, Instant::now(), cx.reduce_motion());
        cx.notify(view);
        if more {
            state.scheduled = true;
            drop(state);
            schedule(handle, motion, view, generation, window);
        }
    });
}

#[cfg(test)]
mod tests;
