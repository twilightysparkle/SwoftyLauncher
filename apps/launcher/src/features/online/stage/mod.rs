//! A car setup on a 3D car: the car stands as the setup sets it, boxes point at each area with its values, and a
//! picked area is lit and flown to.

mod areas;
mod look;
mod motion;
mod place;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;
use swofty_preview::car::{CarScene, PARTS, Pose, View};

use self::areas::{AREAS, WHOLE};
use self::motion::{Job, Worker, advance, nearest};
pub(super) use self::place::Shown;
use super::model::{Setup, setup_value_text};
use crate::ui::format::title_case;
use crate::ui::scale::{self, Hit, font_px, px};
use crate::ui::theme::{Palette, palette};

const FRAME: Duration = Duration::from_millis(16);
/// A stage that was not drawn for this long is on a page that was left: it stops moving.
const LEFT: Duration = Duration::from_millis(600);
/// The widest picture asked for; a larger window stretches it.
const WIDEST: f32 = 2400.;
const SHARP: f32 = 2.;
const SHARPEST: f32 = 3600.;
/// How many pictures in a row may go missing before the page shows the setup as text.
const RETRIES: u8 = 3;
/// The wait before a try, longer after each one that failed.
const PAUSE: Duration = Duration::from_millis(1500);
const BOX_W: f32 = 218.;
const MARGIN: f32 = 28.;
const TITLE_H: f32 = 25.;
const ROW_H: f32 = 19.;
const BOX_PAD: f32 = 18.;
const ELBOW: f32 = 22.;
/// The line under the boxes that names the car's maker.
const FOOT: f32 = 20.;
/// The free width between the boxes, in stage heights, the views are made for.
const ROOM: f32 = 1.32;

/// The narrowest stage its boxes leave the car room on, in the design's pixels.
const NARROWEST: f32 = 860.;
/// The lowest stage all its boxes fit on.
pub(super) const LOWEST: f32 = 540.;

/// What the stage is about, over the car.
#[derive(Clone, PartialEq)]
pub(super) struct Heading {
    pub title: String,
    pub line: String,
}

struct Drag {
    from: Point<Pixels>,
    yaw: f32,
    pitch: f32,
    moved: bool,
}

pub(crate) struct SetupStage {
    key: String,
    setup: Setup,
    mine: Option<Setup>,
    heading: Option<Heading>,
    compare: bool,
    picked: Option<usize>,
    now: CarScene,
    goal: CarScene,
    drag: Option<Drag>,
    turned: bool,
    /// The left and top of each area's box, in window pixels from the stage's corner.
    boxes: [[f32; 2]; AREAS.len()],
    placed: bool,
    /// The boxes go to their places at once, not by moving there.
    snap: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    ratio: f32,
    image: Option<Arc<RenderImage>>,
    drawn: (u32, u32),
    /// The last picture asked for was a still one.
    sharp: bool,
    worker: Option<Worker>,
    busy: bool,
    stale: bool,
    awake: bool,
    failed: bool,
    /// How often in a row the drawing thread ended with a picture still due.
    lost: u8,
    lost_at: Instant,
    stepped: Instant,
    seen: Instant,
}

impl SetupStage {
    fn new() -> Self {
        let scene = CarScene {
            view: WHOLE,
            pose: Pose::default(),
            paint: look::paint(""),
            accent: [0.; 3],
            tyre: [0.5, 0.5, 0.5, 0.],
            reveal: 1.,
            focus: 0.,
            glow: [0.; PARTS],
        };
        let mut now = scene.clone();
        now.reveal = 0.;
        now.view.yaw -= 34.;
        now.view.distance += 1.2;
        Self {
            key: String::new(),
            setup: Setup::default(),
            mine: None,
            heading: None,
            compare: false,
            picked: None,
            now,
            goal: scene,
            drag: None,
            turned: false,
            boxes: [[0.; 2]; AREAS.len()],
            placed: false,
            snap: true,
            bounds: Rc::default(),
            ratio: 1.,
            image: None,
            drawn: (0, 0),
            sharp: false,
            worker: None,
            busy: false,
            stale: true,
            awake: false,
            failed: false,
            lost: 0,
            lost_at: Instant::now(),
            stepped: Instant::now(),
            seen: Instant::now(),
        }
    }

    /// The car could not be drawn on this computer.
    fn failed(&self) -> bool {
        self.failed
    }

    /// Puts a setup on the car. The same one again changes nothing.
    fn show(&mut self, shown: Shown<'_>, accent: Hsla) {
        let accent = look::linear(accent);
        if self.key == shown.lap
            && self.goal.accent == accent
            && self.setup == *shown.setup
            && self.mine.as_ref() == shown.mine
            && self.heading == shown.heading
        {
            return;
        }
        self.key = shown.lap.to_owned();
        self.setup = shown.setup.clone();
        self.mine = shown.mine.cloned();
        self.heading = shown.heading;
        self.goal.pose = look::pose(shown.setup);
        self.goal.paint = look::paint(shown.car);
        self.goal.tyre = look::tyre(shown.setup);
        self.goal.accent = accent;
        self.now.accent = accent;
        self.stale = true;
        self.snap |= self.picked.is_some();
    }

    fn pick(&mut self, area: Option<usize>, cx: &mut Context<Self>) {
        self.picked = area;
        self.turned = false;
        self.goal.glow = [0.; PARTS];
        self.goal.focus = if area.is_some() { 1. } else { 0. };
        let view = area.map_or(WHOLE, |i| AREAS[i].view);
        self.goal.view = view;
        self.goal.view.yaw = nearest(view.yaw, self.now.view.yaw);
        if let Some(i) = area {
            AREAS[i].light(&mut self.goal);
        }
        self.wake(cx);
        cx.notify();
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.awake || self.failed {
            return;
        }
        self.awake = true;
        self.stepped = Instant::now();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                if !this.update(cx, |s, cx| s.step(cx)).unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// One frame. False when everything is still.
    fn step(&mut self, cx: &mut Context<Self>) -> bool {
        self.collect(cx);
        let dt = self.stepped.elapsed().as_secs_f32().min(0.05);
        self.stepped = Instant::now();
        let mut moving = advance(&mut self.now, &self.goal, dt);
        let still = !moving && self.drag.is_none();
        self.stale |= moving || (still && !self.sharp);
        moving |= self.place(dt);
        if self.stale && !self.busy && self.lost_at.elapsed() >= PAUSE * u32::from(self.lost) {
            self.ask(still);
        }
        let on = (moving || self.busy || self.stale) && !self.failed && self.seen.elapsed() < LEFT;
        self.awake = on;
        cx.notify();
        on
    }

    fn collect(&mut self, cx: &mut Context<Self>) {
        let Some(worker) = &self.worker else { return };
        match worker.done.try_recv() {
            Ok(Ok(image)) => {
                self.busy = false;
                self.lost = 0;
                if let Some(old) = self.image.replace(image) {
                    cx.drop_image(old, None);
                }
            }
            Ok(Err(e)) => self.lose(&e),
            Err(TryRecvError::Disconnected) if self.busy => self.lose("its thread stopped"),
            Err(_) => {}
        }
    }

    /// A picture did not come. A new device gets a few tries: a driver restart or a sleep ends the old one.
    fn lose(&mut self, why: &str) {
        self.lost += 1;
        self.lost_at = Instant::now();
        if self.lost > RETRIES {
            return self.fail(why);
        }
        self.worker = None;
        self.busy = false;
        self.stale = true;
    }

    fn fail(&mut self, why: &str) {
        crate::app::app_log::note(&format!("[setups] the car can't be drawn: {why}"));
        self.failed = true;
        self.busy = false;
        self.worker = None;
    }

    fn size(&self) -> (f32, f32) {
        let s = self.bounds.get().size;
        (s.width.as_f32(), s.height.as_f32())
    }

    /// The view from as far away as the car needs to fit between the boxes.
    fn fitted(&self, view: View) -> View {
        let (w, h) = self.size();
        let free = (w - 2. * (BOX_W + MARGIN) * scale::current()) / h.max(1.);
        View {
            distance: view.distance * (ROOM / free.max(0.1)).clamp(1., 2.4),
            ..view
        }
    }

    /// Asks for a picture. A still one is drawn at twice the size, so its thin edges come out smooth.
    fn ask(&mut self, sharp: bool) {
        let (w, h) = self.size();
        if w < 1. || h < 1. {
            return;
        }
        let by = self.ratio.min(WIDEST / w);
        let size = ((w * by).round() as u32, (h * by).round() as u32);
        let fine = if sharp {
            SHARP.min(SHARPEST / size.0 as f32).max(1.)
        } else {
            1.
        };
        let drawn = [size.0, size.1].map(|v| (v as f32 * fine).round() as u32);
        let mut scene = self.now.clone();
        scene.view = self.fitted(scene.view);
        let mut job = Job {
            scene,
            size: (drawn[0], drawn[1]),
        };
        for _ in 0..2 {
            let worker = self.worker.get_or_insert_with(Worker::start);
            match worker.jobs.send(job) {
                Ok(()) => {
                    self.busy = true;
                    self.stale = false;
                    self.drawn = size;
                    self.sharp = sharp;
                    return;
                }
                Err(back) => {
                    job = back.0;
                    self.worker = None;
                }
            }
        }
        self.fail("its thread did not start");
    }

    fn rows(&self, i: usize) -> usize {
        let a = &AREAS[i];
        let rows = a
            .rows
            .iter()
            .filter(|(key, ..)| self.setup.get(key).is_some())
            .count();
        rows + usize::from(a.compound && self.setup.compound.is_some())
    }

    fn box_height(&self, i: usize) -> f32 {
        (TITLE_H + BOX_PAD + self.rows(i) as f32 * ROW_H) * scale::current()
    }

    /// Where each box belongs: the areas on the left of the picture on its left side, both sides from top to bottom,
    /// so that no two arrows cross.
    fn places(&self) -> [[f32; 2]; AREAS.len()] {
        let (w, tall) = self.size();
        let u = scale::current();
        let h = tall - FOOT * u;
        let mut spots: Vec<(usize, [f32; 2])> = AREAS
            .iter()
            .enumerate()
            .map(|(i, a)| {
                (
                    i,
                    self.fitted(self.goal.view)
                        .project(w / tall.max(1.), a.at)
                        .unwrap_or([0.5, 0.5]),
                )
            })
            .collect();
        spots.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        let mut out = [[0.; 2]; AREAS.len()];
        let (left, right) = spots.split_at_mut(AREAS.len() / 2);
        for (group, x) in [(left, MARGIN * u), (right, w - (BOX_W + MARGIN) * u)] {
            group.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
            let boxes: f32 = group.iter().map(|(i, _)| self.box_height(*i)).sum();
            let gap = ((h - boxes) / (group.len() as f32 + 1.)).max(2.);
            let mut top = gap;
            for (i, _) in group.iter() {
                out[*i] = [x, top];
                top += self.box_height(*i) + gap;
            }
        }
        out
    }

    /// Moves the boxes to their places. They stay where they are while the car is turned or an area is picked.
    fn place(&mut self, dt: f32) -> bool {
        if self.size().0 < 1. || self.drag.is_some() || (!self.snap && self.picked.is_some()) {
            return false;
        }
        let goal = self.places();
        if self.snap {
            self.snap = false;
            self.boxes = goal;
            self.placed = true;
            return true;
        }
        let k = 1. - (-dt * 9.).exp();
        let mut moving = false;
        for (at, to) in self.boxes.iter_mut().flatten().zip(goal.iter().flatten()) {
            if (*to - *at).abs() < 0.5 {
                *at = *to;
            } else {
                *at += (*to - *at) * k;
                moving = true;
            }
        }
        moving
    }

    fn turn(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = &mut self.drag else { return };
        let (dx, dy) = ((at.x - d.from.x).as_f32(), (at.y - d.from.y).as_f32());
        d.moved |= dx.abs() + dy.abs() > 4.;
        if !d.moved {
            return;
        }
        self.goal.view.yaw = d.yaw - dx * 0.32;
        self.goal.view.pitch = (d.pitch + dy * 0.22).clamp(3., 80.);
        self.turned = true;
        self.wake(cx);
    }

    fn drop_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        if !d.moved {
            let near = self.area_at(at);
            if near.is_some() || self.picked.is_some() {
                self.pick(near.filter(|i| self.picked != Some(*i)), cx);
            }
        }
        self.wake(cx);
    }

    /// The area whose arrow ends nearest to a click, when one is near.
    fn area_at(&self, at: Point<Pixels>) -> Option<usize> {
        let (w, h) = self.size();
        let o = self.bounds.get().origin;
        let (x, y) = ((at.x - o.x).as_f32(), (at.y - o.y).as_f32());
        AREAS
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let p = self.fitted(self.now.view).project(w / h.max(1.), a.at)?;
                Some((i, (p[0] * w - x).hypot(p[1] * h - y)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, d)| *d < 60. * scale::current())
            .map(|(i, _)| i)
    }

    fn area_box(&self, i: usize, p: Palette, accent: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let area = &AREAS[i];
        let on = self.picked == Some(i);
        let quiet = self.picked.is_some() && !on;
        let line = |label: &'static str, value: String, diff: Option<(f32, String)>| {
            h_flex()
                .h(px(ROW_H))
                .gap(px(6.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(label),
                )
                .children(diff.map(|(d, text)| {
                    div()
                        .text_size(font_px(11.))
                        .text_color(if d > 0. { p.warning } else { p.success })
                        .child(text)
                }))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
        };
        let rows = area.rows.iter().filter_map(|(key, label, unit)| {
            let v = self.setup.get(key)?;
            let diff = self
                .mine
                .as_ref()
                .filter(|_| self.compare)
                .and_then(|m| self.setup.difference(m, key))
                .map(|d| {
                    (
                        d,
                        format!("{}{}", if d > 0. { "+" } else { "" }, setup_value_text(d, *unit)),
                    )
                });
            Some(line(label(), setup_value_text(v, *unit), diff))
        });
        let compound = self
            .setup
            .compound
            .as_ref()
            .filter(|_| area.compound)
            .map(|c| line(tr("Compound"), title_case(c), None));
        let [left, top] = self.boxes[i];
        v_flex()
            .id(("setup-area", i))
            .absolute()
            .left(scale::fixed(left))
            .top(scale::fixed(top))
            .w(px(BOX_W))
            .px(px(12.))
            .py(px(BOX_PAD / 2.))
            .bg(p.chrome.opacity(if on { 0.92 } else { 0.66 }))
            .border_1()
            .border_color(if on { accent } else { p.border })
            .cursor_pointer()
            .when(quiet, |d| d.opacity(0.42))
            .hover(move |s| s.border_color(accent).opacity(1.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                let next = (this.picked != Some(i)).then_some(i);
                this.pick(next, cx);
            }))
            .child(
                div()
                    .h(px(TITLE_H))
                    .text_size(font_px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if on { accent } else { p.text })
                    .child((area.title)()),
            )
            .children(compound)
            .children(rows)
            .into_any_element()
    }

    /// From each box to its area: along, then straight to it, with an arrow head at the end.
    fn arrows(&self, p: Palette, accent: Hsla) -> impl IntoElement {
        let (w, h) = self.size();
        let u = scale::current();
        let shown = self.now.reveal;
        let middle = self.now.view.yaw.to_radians().sin().abs() < 0.3;
        let mut lines: Vec<([Point<Pixels>; 3], Hsla, f32)> = Vec::new();
        for (i, area) in AREAS.iter().enumerate() {
            let on = self.picked == Some(i);
            if self.picked.is_some() && !on {
                continue;
            }
            let Some(at) = self.fitted(self.now.view).project(w / h.max(1.), area.at) else {
                continue;
            };
            let [left, top] = self.boxes[i];
            let on_left = left + BOX_W * u / 2. < w / 2.;
            // A picked pair seen from straight ahead or behind: the arrow goes to the one on its box's side.
            let twin = [-area.at[0], area.at[1], area.at[2]];
            let at = match self.fitted(self.now.view).project(w / h.max(1.), twin) {
                Some(other) if middle && on && (other[0] < at[0]) == on_left => other,
                _ => at,
            };
            let end = [at[0] * w, at[1] * h];
            let from = [
                if on_left { left + BOX_W * u } else { left },
                top + (BOX_PAD + TITLE_H) / 2. * u,
            ];
            let knee = [from[0] + if on_left { ELBOW * u } else { -ELBOW * u }, from[1]];
            let end = [
                knee[0] + (end[0] - knee[0]) * shown,
                knee[1] + (end[1] - knee[1]) * shown,
            ];
            let colour = if on { accent } else { p.text.opacity(0.55) };
            let to = |a: [f32; 2]| point(scale::fixed(a[0]), scale::fixed(a[1]));
            lines.push(([to(from), to(knee), to(end)], colour, if on { 2. } else { 1.2 }));
        }
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for (points, colour, width) in lines {
                    let at = points.map(|q| q + bounds.origin);
                    let mut stroke = PathBuilder::stroke(scale::fixed(width));
                    stroke.move_to(at[0]);
                    stroke.line_to(at[1]);
                    stroke.line_to(at[2]);
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, colour);
                    }
                    let (dx, dy) = ((at[2].x - at[1].x).as_f32(), (at[2].y - at[1].y).as_f32());
                    let long = dx.hypot(dy);
                    if long < 1. {
                        continue;
                    }
                    let (dx, dy) = (dx / long, dy / long);
                    let (back, half) = (10. * u, 4.2 * u);
                    let off = |along: f32, across: f32| {
                        at[2]
                            + point(
                                scale::fixed(-dx * along - dy * across),
                                scale::fixed(-dy * along + dx * across),
                            )
                    };
                    let mut head = PathBuilder::fill();
                    head.move_to(at[2]);
                    head.line_to(off(back, half));
                    head.line_to(off(back, -half));
                    head.close();
                    if let Ok(path) = head.build() {
                        window.paint_path(path, colour);
                    }
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Under the car: what the picked area does, or how to use the stage.
    fn caption(&self, p: Palette, accent: Hsla) -> AnyElement {
        let text = v_flex().items_center().text_center().max_w(px(520.));
        let text = match self.picked {
            Some(i) => text
                .gap(px(4.))
                .child(
                    div()
                        .text_size(font_px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(accent)
                        .child((AREAS[i].title)()),
                )
                .child(div().text_size(font_px(14.)).child((AREAS[i].about)())),
            None => text
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(if self.setup.changed {
                    tr("The setup changed during this lap; these are the values it started with.")
                } else {
                    tr("Drag to turn the car. Pick a part to see what it does.")
                }),
        };
        h_flex()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.))
            .justify_center()
            .child(text)
            .into_any_element()
    }

    fn head(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .absolute()
            .left_0()
            .right_0()
            .top(px(14.))
            .items_center()
            .gap(px(2.))
            .children(self.heading.as_ref().map(|h| {
                div()
                    .text_size(font_px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(h.title.clone())
            }))
            .children(self.heading.as_ref().map(|h| {
                div()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(h.line.clone())
            }))
            .child(self.actions(cx))
            .into_any_element()
    }

    fn actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = self.setup.text();
        let whole = self.picked.is_some() || self.turned;
        let compare = self.compare;
        h_flex()
            .gap(px(4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(whole, |d| {
                d.child(
                    Button::new("setup-whole-car")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::RotateCcw)
                        .label(tr("Whole car"))
                        .on_click(cx.listener(|this, _, _, cx| this.pick(None, cx))),
                )
            })
            .when(self.mine.is_some(), |d| {
                d.child(
                    Button::new("setup-stage-compare")
                        .ghost()
                        .tap_sm()
                        .label(if compare {
                            tr("Hide the difference")
                        } else {
                            tr("Compare with mine")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.compare = !this.compare;
                            cx.notify();
                        })),
                )
            })
            .when(!self.setup.is_empty(), |d| {
                d.child(
                    Button::new("setup-stage-copy")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::Copy)
                        .label(tr("Copy"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                        }),
                )
            })
            .into_any_element()
    }
}

impl Render for SetupStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let accent = p.accent_hi;
        self.seen = Instant::now();
        self.ratio = window.scale_factor();
        let (w, h) = self.size();
        let by = self.ratio.min(WIDEST / w.max(1.));
        if ((w * by).round() as u32, (h * by).round() as u32) != self.drawn {
            self.stale = true;
            self.snap = true;
        }
        if self.stale || self.busy || self.now != self.goal {
            self.wake(cx);
        }
        let bounds = self.bounds.clone();
        let stage = cx.entity().downgrade();
        let mut view = div()
            .id("setup-stage")
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, _| {
                    let v = this.goal.view;
                    this.drag = Some(Drag {
                        from: e.position,
                        yaw: v.yaw,
                        pitch: v.pitch,
                        moved: false,
                    });
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    this.turn(e.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.drop_drag(e.position, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.drop_drag(e.position, cx)),
            )
            .child(
                canvas(
                    move |b, _, cx| {
                        if bounds.replace(b).size != b.size {
                            cx.defer(move |cx| {
                                stage.update(cx, |_, cx| cx.notify()).ok();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(
                self.image
                    .clone()
                    .map(|i| img(i).absolute().left_0().top_0().size_full()),
            );
        if self.placed && self.image.is_some() {
            view = view.child(self.arrows(p, accent));
            for i in 0..AREAS.len() {
                view = view.child(self.area_box(i, p, accent, cx));
            }
        }
        view.child(self.head(p, cx)).child(self.caption(p, accent)).child(
            div()
                .absolute()
                .right(px(MARGIN))
                .bottom(px(4.))
                .text_size(font_px(10.))
                .text_color(p.text_placeholder)
                .child(tr("Car model: Dave Love, CC BY 4.0")),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, Hsla, Point, size};

    use super::{AREAS, LOWEST, RETRIES, Setup, SetupStage, Shown, scale};

    fn standing(w: f32, h: f32) -> SetupStage {
        let mut s = SetupStage::new();
        s.bounds.set(Bounds {
            origin: Point::default(),
            size: size(scale::fixed(w), scale::fixed(h)),
        });
        let setup = Setup {
            values: AREAS
                .iter()
                .flat_map(|a| a.rows)
                .map(|(key, ..)| (*key, 5.))
                .collect(),
            compound: Some("soft".into()),
            changed: false,
        };
        let shown = Shown {
            lap: "1",
            setup: &setup,
            mine: None,
            car: "ferrari",
            heading: None,
        };
        s.show(shown, Hsla::default());
        s.place(0.016);
        s
    }

    #[test]
    fn a_setup_just_shown_has_its_boxes_and_none_overlap() {
        let (w, h) = (1100., LOWEST);
        let s = standing(w, h);
        assert!(s.placed);
        for i in 0..AREAS.len() {
            let [x, y] = s.boxes[i];
            assert!(x >= 0. && x < w && y >= 0. && y + s.box_height(i) <= h, "{i} {y}");
            for j in (0..i).filter(|j| s.boxes[*j][0] == x) {
                let other = s.boxes[j][1];
                assert!(
                    y >= other + s.box_height(j) || other >= y + s.box_height(i),
                    "{i} {j}"
                );
            }
        }
    }

    #[test]
    fn a_picture_that_does_not_come_is_tried_again_before_the_car_is_given_up() {
        let mut s = standing(1100., 600.);
        for _ in 0..RETRIES {
            s.lose("lost");
            assert!(!s.failed() && s.stale);
        }
        s.lose("lost");
        assert!(s.failed());
    }
}
