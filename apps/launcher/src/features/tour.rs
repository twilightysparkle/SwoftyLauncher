//! Tours: a coach mark that dims the window except one element and points a callout at it. A [`Tour`] names its
//! target, its text and where the callout sits; the element marks itself with [`Tours::target`]. Each tour shows
//! once per data folder, at a moment nothing else is up, and its id goes into `config.tours_seen` when it is done.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::session::Config;
use swofty_core::updates::updater::Phase;
use swofty_i18n::tr;

use crate::shell::games::SideState;
use crate::shell::notices::{Notices, Notification, Notify};
use crate::shell::{PlayState, Shell};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// Where the callout sits beside its target. Every side works; the tours so far only use some.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Placement {
    Above,
    Below,
    Left,
    Right,
}

pub(crate) struct Tour {
    pub(crate) id: &'static str,
    /// The id the target element passes to [`Tours::target`].
    pub(crate) target: &'static str,
    pub(crate) placement: Placement,
    /// The title and the body, translated when shown.
    pub(crate) text: fn() -> (&'static str, &'static str),
}

pub(crate) const GAME_PICKER: Tour = Tour {
    id: "game-picker",
    target: "game-picker",
    placement: Placement::Below,
    text: || {
        (
            tr("Switch games here"),
            tr("Click to change which game you're playing. Each game has its own library, addons and Play."),
        )
    },
};

/// Every tour, in the order they show.
pub(crate) const ALL: [&Tour; 1] = [&GAME_PICKER];

/// How long the window has to stay clear before a tour shows.
const SETTLE: Duration = Duration::from_millis(1200);
const TICK: Duration = Duration::from_millis(250);
const CALLOUT_WIDTH: f32 = 320.;
const CARET: f32 = 9.;
const GAP: f32 = 12.;
const PAD: f32 = 6.;

/// Which tour shows: the plain part of [`Tours`].
#[derive(Default)]
struct Due {
    seen: BTreeSet<String>,
    showing: Option<&'static Tour>,
    clear_since: Option<Instant>,
}

impl Due {
    fn next(&self) -> Option<&'static Tour> {
        ALL.into_iter().find(|t| !self.seen.contains(t.id))
    }

    fn pending(&self) -> bool {
        self.showing.is_some() || self.next().is_some()
    }

    /// Follows whether the window is clear: the next tour shows once it has been clear for [`SETTLE`] and its
    /// target has been laid out, and one showing hides (still due) when something comes up. True when that changed.
    fn step(&mut self, clear: bool, now: Instant, laid_out: impl Fn(&str) -> bool) -> bool {
        let before = self.showing.map(|t| t.id);
        if !clear {
            self.clear_since = None;
            self.showing = None;
        } else if self.showing.is_none() {
            let since = *self.clear_since.get_or_insert(now);
            if now.duration_since(since) >= SETTLE {
                self.showing = self.next().filter(|t| laid_out(t.target));
            }
        }
        before != self.showing.map(|t| t.id)
    }

    /// Ends the tour showing; its id, to save.
    fn finish(&mut self) -> Option<&'static str> {
        let tour = self.showing.take()?;
        self.seen.insert(tour.id.to_owned());
        self.clear_since = None;
        Some(tour.id)
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(crate) struct Tours {
    due: Due,
    targets: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    watching: bool,
    focus: FocusHandle,
}

impl Tours {
    pub(crate) fn new(config: &Config, cx: &mut App) -> Self {
        Self {
            due: Due {
                seen: config.tours_seen.clone(),
                ..Due::default()
            },
            targets: Rc::default(),
            watching: false,
            focus: cx.focus_handle(),
        }
    }

    /// Whether a tour is still to show or is showing.
    /// Whether a tour is on the screen now.
    pub(crate) fn showing(&self) -> bool {
        self.due.showing.is_some()
    }

    pub(crate) fn pending(&self) -> bool {
        self.due.pending()
    }

    /// Marks the element it is a child of as the target `id`: it records where the element is laid out.
    pub(crate) fn target(&self, id: &'static str) -> impl IntoElement {
        let targets = self.targets.clone();
        canvas(
            move |bounds, _, _| {
                targets.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Where `id` was laid out last, for anything that points at it.
    pub(crate) fn bounds(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.targets.borrow().get(id).copied()
    }
}

impl Shell {
    /// Shows the tours still due, one at a time, each at a clear moment.
    pub(crate) fn watch_tours(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tours.watching || !self.tours.pending() {
            return;
        }
        self.tours.watching = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this
                    .update_in(cx, |s, window, cx| s.tour_tick(window, cx))
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
    }

    fn tour_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let clear = self.tour_moment(window, cx);
        let targets = self.tours.targets.clone();
        let changed = self
            .tours
            .due
            .step(clear, Instant::now(), |id| targets.borrow().contains_key(id));
        if changed {
            if let Some(tour) = self.tours.due.showing {
                crate::app::app_log::note(&format!("tour: showing {}", tour.id));
                window.focus(&self.tours.focus, cx);
            }
            cx.notify();
        }
        self.tours.watching = self.tours.pending();
        self.tours.watching
    }

    /// Nothing is over the window and no game is starting: no onboarding, dialog, notice, update or launch.
    pub(crate) fn tour_moment(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let launching = match self.games.side() {
            Some(side) => matches!(side.state(), SideState::Starting | SideState::Stopping),
            None => matches!(
                self.play_state(),
                PlayState::Preparing
                    | PlayState::Checking
                    | PlayState::Building
                    | PlayState::Launching
                    | PlayState::Restoring
            ),
        };
        self.overlays.onboarding.is_none()
            && !self.design.showing
            && !self.consent_check
            && self.overlays.progress.is_none()
            && !matches!(self.updates.phase, Phase::Installing | Phase::Restarting)
            && !launching
            && !cx.global::<Notices>().any_up(Instant::now())
            && !self.ads_covered(window, cx)
    }

    pub(crate) fn finish_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tours.due.finish() else {
            return;
        };
        crate::app::app_log::note(&format!("tour: {id} finished"));
        let mut config = self.store.config();
        config.tours_seen.insert(id.to_owned());
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save the tour seen").failed(&e);
        }
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    /// A press on the target `id` ends its tour.
    pub(crate) fn tour_target_pressed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.tours.due.showing.is_some_and(|t| t.target == id) {
            self.finish_tour(window, cx);
        }
    }

    /// Developer settings: every tour shows again.
    pub(crate) fn show_tours_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.tours_seen.clear();
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
            return;
        }
        self.tours.due.reset();
        self.watch_tours(window, cx);
        window.notify(Notification::info(tr("The tours show again in a moment.")), cx);
    }

    pub(crate) fn tour_layer(
        &self,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tour = self.tours.due.showing?;
        let target = self.tours.bounds(tour.target)?;
        Some(coach(
            tour,
            target,
            window.viewport_size(),
            &self.tours.focus,
            p,
            cx,
        ))
    }
}

/// The dimmed window with a hole over `target`, a ring around it and the callout pointing at it.
fn coach(
    tour: &'static Tour,
    target: Bounds<Pixels>,
    viewport: Size<Pixels>,
    focus: &FocusHandle,
    p: Palette,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
    let pad = f32::from(px(PAD));
    let left = (f32::from(target.origin.x) - pad).max(0.);
    let top = (f32::from(target.origin.y) - pad).max(0.);
    let right = (f32::from(target.origin.x + target.size.width) + pad).min(w);
    let bottom = (f32::from(target.origin.y + target.size.height) + pad).min(h);
    let scrim = hsla(0., 0., 0., 0.62);
    let shade = |x: f32, y: f32, sw: f32, sh: f32| {
        div()
            .absolute()
            .left(gpui_kit::px(x))
            .top(gpui_kit::px(y))
            .w(gpui_kit::px(sw.max(0.)))
            .h(gpui_kit::px(sh.max(0.)))
            .bg(scrim)
            .occlude()
    };
    let ring = div()
        .absolute()
        .left(gpui_kit::px(left))
        .top(gpui_kit::px(top))
        .w(gpui_kit::px(right - left))
        .h(gpui_kit::px(bottom - top))
        .rounded(px(16.))
        .border_2()
        .border_color(p.accent)
        .with_animation(
            "tour-ring",
            Animation::new(Duration::from_millis(1600))
                .repeat()
                .with_easing(pulsating_between(0.45, 1.)),
            |el, t| el.opacity(t),
        );
    let hole = Bounds::from_corners(
        point(gpui_kit::px(left), gpui_kit::px(top)),
        point(gpui_kit::px(right), gpui_kit::px(bottom)),
    );
    div()
        .id("tour")
        .absolute()
        .inset_0()
        .track_focus(focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            if matches!(ev.keystroke.key.as_str(), "escape" | "enter") {
                this.finish_tour(window, cx);
                cx.stop_propagation();
            } else if crate::ui::scroll::is_scroll_key(&ev.keystroke) {
                // The page behind stays where the callout points.
                cx.stop_propagation();
            }
        }))
        .child(shade(0., 0., w, top))
        .child(shade(0., bottom, w, h - bottom))
        .child(shade(0., top, left, bottom - top))
        .child(shade(right, top, w - right, bottom - top))
        .child(ring)
        .child(callout(tour, hole, (w, h), p, cx))
        .into_any_element()
}

/// Where the callout's box goes for a hole in a window of `size`, and how far along its edge the caret points.
fn place(placement: Placement, hole: Bounds<Pixels>, size: (f32, f32), width: f32) -> (f32, f32, f32) {
    let (w, h) = size;
    let margin = f32::from(px(16.));
    let gap = f32::from(px(GAP + CARET));
    let caret_room = f32::from(px(22.));
    let (left, top) = (f32::from(hole.origin.x), f32::from(hole.origin.y));
    let (right, bottom) = (
        left + f32::from(hole.size.width),
        top + f32::from(hole.size.height),
    );
    let (cx, cy) = ((left + right) / 2., (top + bottom) / 2.);
    let clamp_x = |x: f32| x.min(w - margin - width).max(margin);
    match placement {
        Placement::Above | Placement::Below => {
            let x = clamp_x(left);
            let y = if placement == Placement::Above {
                h - top + gap
            } else {
                bottom + gap
            };
            (x, y, (cx - x).clamp(caret_room, width - caret_room))
        }
        Placement::Left | Placement::Right => {
            let x = if placement == Placement::Right {
                right + gap
            } else {
                (left - gap - width).max(margin)
            };
            let y = (top - f32::from(px(8.))).max(margin);
            (x, y, (cy - y).max(caret_room))
        }
    }
}

fn caret(placement: Placement, fill: Hsla, edge: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (x0, y0) = (b.origin.x, b.origin.y);
            let (x1, y1) = (x0 + b.size.width, y0 + b.size.height);
            let (xm, ym) = ((x0 + x1) / 2., (y0 + y1) / 2.);
            let (a, tip, c) = match placement {
                Placement::Above => (point(x0, y0), point(xm, y1), point(x1, y0)),
                Placement::Below => (point(x0, y1), point(xm, y0), point(x1, y1)),
                Placement::Right => (point(x1, y0), point(x0, ym), point(x1, y1)),
                Placement::Left => (point(x0, y0), point(x1, ym), point(x0, y1)),
            };
            let mut body = PathBuilder::fill();
            body.move_to(a);
            body.line_to(tip);
            body.line_to(c);
            body.close();
            if let Ok(path) = body.build() {
                window.paint_path(path, fill);
            }
            let mut line = PathBuilder::stroke(gpui_kit::px(1.));
            line.move_to(a);
            line.line_to(tip);
            line.line_to(c);
            if let Ok(path) = line.build() {
                window.paint_path(path, edge);
            }
        },
    )
}

fn callout(
    tour: &'static Tour,
    hole: Bounds<Pixels>,
    size: (f32, f32),
    p: Palette,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let width = f32::from(px(CALLOUT_WIDTH));
    let (x, y, along) = place(tour.placement, hole, size, width);
    let (title, body) = (tour.text)();
    let (caret_long, caret_short) = (f32::from(px(CARET * 2.)), f32::from(px(CARET)));
    let pointer = match tour.placement {
        Placement::Above | Placement::Below => div()
            .absolute()
            .left(gpui_kit::px(along - caret_long / 2.))
            .w(gpui_kit::px(caret_long))
            .h(gpui_kit::px(caret_short + 1.)),
        Placement::Left | Placement::Right => div()
            .absolute()
            .top(gpui_kit::px(along - caret_long / 2.))
            .w(gpui_kit::px(caret_short + 1.))
            .h(gpui_kit::px(caret_long)),
    };
    let pointer = match tour.placement {
        Placement::Above => pointer.bottom(gpui_kit::px(-caret_short)),
        Placement::Below => pointer.top(gpui_kit::px(-caret_short)),
        Placement::Right => pointer.left(gpui_kit::px(-caret_short)),
        Placement::Left => pointer.right(gpui_kit::px(-caret_short)),
    }
    .child(caret(tour.placement, p.elevated, p.border).size_full());
    let card = v_flex()
        .id("tour-callout")
        .occlude()
        .relative()
        .w(gpui_kit::px(width))
        .p(px(16.))
        .gap(px(6.))
        .rounded(px(12.))
        .bg(p.elevated)
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .child(
            div()
                .text_size(font_px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title),
        )
        .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(body))
        .child(
            h_flex().pt(px(8.)).justify_end().child(
                Button::new("tour-done")
                    .primary()
                    .small()
                    .label(tr("Got it"))
                    .on_click(cx.listener(|this, _, window, cx| this.finish_tour(window, cx))),
            ),
        )
        .child(pointer);
    let shift = match tour.placement {
        Placement::Above => (0., 8.),
        Placement::Below => (0., -8.),
        Placement::Left => (8., 0.),
        Placement::Right => (-8., 0.),
    };
    let placed = div().absolute().left(gpui_kit::px(x)).child(card);
    let placed = match tour.placement {
        Placement::Above => placed.bottom(gpui_kit::px(y)),
        _ => placed.top(gpui_kit::px(y)),
    };
    placed.with_animation(
        ElementId::Name(SharedString::from(tour.id)),
        Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()),
        move |el, t| {
            el.opacity(t)
                .ml(px(shift.0 * (1. - t)))
                .mt(px(shift.1 * (1. - t)))
        },
    )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gpui_kit::{Bounds, Pixels, point, size};

    use super::{CALLOUT_WIDTH, CARET, Due, GAME_PICKER, GAP, Placement, SETTLE, place};
    use crate::ui::scale::px;

    fn due(seen: &[&str]) -> Due {
        Due {
            seen: seen.iter().map(|s| (*s).to_owned()).collect(),
            ..Due::default()
        }
    }

    fn at(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(
            point(gpui_kit::px(x), gpui_kit::px(y)),
            size(gpui_kit::px(w), gpui_kit::px(h)),
        )
    }

    const LAID_OUT: fn(&str) -> bool = |id| id == GAME_PICKER.target;
    const NOT_YET: fn(&str) -> bool = |_| false;

    #[test]
    fn a_tour_waits_for_its_target_and_a_settled_clear_window() {
        let mut t = due(&[]);
        let start = Instant::now();
        assert!(!t.step(true, start, NOT_YET));
        assert!(!t.step(true, start + SETTLE, NOT_YET));
        assert!(t.showing.is_none());
        assert!(!t.step(false, start + SETTLE, LAID_OUT));
        assert!(!t.step(true, start + SETTLE * 2, LAID_OUT));
        assert!(t.step(true, start + SETTLE * 3, LAID_OUT));
        assert_eq!(t.showing.map(|t| t.id), Some("game-picker"));
    }

    #[test]
    fn something_coming_up_hides_it_and_it_shows_again_after() {
        let mut t = due(&[]);
        let start = Instant::now();
        t.step(true, start, LAID_OUT);
        t.step(true, start + SETTLE, LAID_OUT);
        assert!(t.showing.is_some());
        assert!(t.step(false, start + SETTLE, LAID_OUT));
        assert!(t.showing.is_none() && t.pending());
        t.step(true, start + SETTLE * 2, LAID_OUT);
        assert!(t.step(true, start + SETTLE * 3, LAID_OUT));
    }

    #[test]
    fn a_finished_tour_is_seen_once_and_reset_brings_it_back() {
        let mut t = due(&[]);
        let start = Instant::now();
        t.step(true, start, LAID_OUT);
        t.step(true, start + SETTLE, LAID_OUT);
        assert_eq!(t.finish(), Some("game-picker"));
        assert_eq!(t.finish(), None);
        assert!(!t.pending());
        assert!(!t.step(true, start + SETTLE * 4, LAID_OUT));
        assert!(!due(&["game-picker"]).pending());
        t.reset();
        assert!(t.pending());
    }

    #[test]
    fn the_callout_stays_in_the_window_and_points_at_the_target() {
        let width = f32::from(px(CALLOUT_WIDTH));
        let margin = f32::from(px(16.));
        let (x, from_bottom, along) = place(Placement::Above, at(-2., 930., 76., 76.), (1600., 1000.), width);
        assert_eq!(x, margin);
        assert!(from_bottom > 1000. - 930.);
        assert_eq!(along, (36. - margin).max(f32::from(px(22.))));
        let (x, top, along) = place(Placement::Below, at(1500., 100., 60., 40.), (1600., 1000.), width);
        assert_eq!(x, 1600. - margin - width);
        assert_eq!(top, 140. + f32::from(px(GAP + CARET)));
        assert_eq!(along, 1530. - x);
    }

    #[test]
    fn a_callout_to_the_side_sits_level_with_the_target() {
        let width = f32::from(px(CALLOUT_WIDTH));
        let gap = f32::from(px(GAP + CARET));
        let target = at(1000., 300., 60., 40.);
        let (x, top, along) = place(Placement::Right, target, (1600., 1000.), width);
        assert_eq!(x, 1060. + gap);
        assert_eq!(top, 300. - f32::from(px(8.)));
        assert_eq!(along, 320. - top);
        let (x, top, _) = place(Placement::Left, target, (1600., 1000.), width);
        assert_eq!(x, 1000. - gap - width);
        assert_eq!(top, 300. - f32::from(px(8.)));
    }
}
