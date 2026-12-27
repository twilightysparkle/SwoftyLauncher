//! Closes the slots once the game has run for [`RELEASE_AFTER`]. The check for the game starts the wait, since GPUI
//! draws no frames for a minimised window. With `SWOFTY_ADS_BACKGROUND=0` drawing the window starts it, and the slots
//! aren't told that the window is minimised.

use super::{Ads, RELEASE_AFTER};
use gpui_kit::Context;

/// Whether the slots follow the game and the window while nothing is drawn.
pub(super) fn in_background() -> bool {
    std::env::var_os("SWOFTY_ADS_BACKGROUND").is_none_or(|v| v != "0")
}

/// The view that owns the slots.
pub(crate) trait Slots: Sized + 'static {
    fn slots(&self) -> &Ads;

    /// Whether the game runs, or `None` while a screen that waits for the player covers the pages.
    fn game_runs(&self) -> Option<bool>;
}

/// From the view's render.
pub(crate) fn from_draw<V: Slots>(view: &V, cx: &mut Context<V>) {
    if !view.slots().background {
        follow(view, cx);
    }
}

/// From the check for the game, which goes on while the window isn't drawn.
pub(crate) fn from_probe<V: Slots>(view: &V, cx: &mut Context<V>) {
    if !view.slots().background {
        return;
    }
    let on = view.slots().on();
    follow(view, cx);
    if view.slots().on() != on {
        cx.notify();
    }
}

fn follow<V: Slots>(view: &V, cx: &mut Context<V>) {
    let Some(running) = view.game_runs() else { return };
    if !view.slots().game(running, cx.background_executor().now()) {
        return;
    }
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(RELEASE_AFTER).await;
        let released = this
            .update(cx, |this, cx| {
                let released = this.slots().release_for_game(cx.background_executor().now());
                if released.is_some() {
                    cx.notify();
                }
                released
            })
            .ok()
            .flatten();
        if let Some(released) = released {
            let (before, left) = released.finish();
            if let Some(closed) = Closed::new(before, left) {
                crate::app::app_log::note(&closed.to_string());
            }
        }
    })
    .detach();
}

/// The log line for slots that closed.
struct Closed {
    before: usize,
    left: usize,
}

impl Closed {
    /// `None` when no slot closed.
    fn new(before: usize, left: usize) -> Option<Self> {
        (left < before).then_some(Self { before, left })
    }
}

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { before, left } = self;
        write!(
            f,
            "ads closed after {} s of the game: {before} web views before, {left} after",
            RELEASE_AFTER.as_secs()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::Backend;
    use super::super::{Ads, Host, Unit};
    use super::{Closed, Slots, from_draw, from_probe};
    use gpui_kit::{
        Bounds, Context, IntoElement, Render, TestAppContext, Window, WindowHandle, div, point, px, size,
    };
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::Duration;

    struct Page {
        ads: Ads,
        game: Option<bool>,
        draws: usize,
    }

    impl Slots for Page {
        fn slots(&self) -> &Ads {
            &self.ads
        }

        fn game_runs(&self) -> Option<bool> {
            self.game
        }
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.draws += 1;
            from_draw(self, cx);
            div()
        }
    }

    impl Page {
        fn views(&self) -> usize {
            self.ads
                .host
                .as_ref()
                .map_or(0, |h| h.borrow().backend.views.len())
        }
    }

    /// Two slots without a webview, which no address is loaded into.
    fn two_slots(background: bool) -> Ads {
        let mut host = Host {
            base: String::new(),
            backend: Backend::default(),
            slots: HashMap::new(),
            frame: 0,
            covered: false,
            paused: false,
            game_since: None,
            consent: None,
        };
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(250.)));
        for unit in [Unit::Home, Unit::Discover] {
            assert!(host.place(unit, String::new(), bounds, bounds, 1.).is_none());
        }
        Ads {
            host: Some(Rc::new(RefCell::new(host))),
            video: None,
            notice: None,
            background,
        }
    }

    fn open(background: bool, cx: &mut TestAppContext) -> WindowHandle<Page> {
        let window = cx.add_window(|_, _| Page {
            ads: two_slots(background),
            game: Some(false),
            draws: 0,
        });
        cx.run_until_parked();
        window
    }

    /// One check for the game, which changes nothing the page draws.
    fn probe(window: WindowHandle<Page>, game: Option<bool>, cx: &mut TestAppContext) {
        window
            .update(cx, |page, _, cx| {
                page.game = game;
                from_probe(page, cx);
            })
            .unwrap();
    }

    fn pass(seconds: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_game_closes_the_slots_of_a_window_that_is_never_drawn(cx: &mut TestAppContext) {
        let window = open(true, cx);
        let draws = window.update(cx, |page, _, _| page.draws).unwrap();
        probe(window, Some(true), cx);
        pass(29, cx);
        probe(window, Some(true), cx);
        let before = window
            .update(cx, |page, _, _| (page.views(), page.draws))
            .unwrap();
        assert_eq!(before, (2, draws), "too early, and nothing drew the window");
        pass(1, cx);
        assert_eq!(window.update(cx, |page, _, _| page.views()).unwrap(), 0);
        assert!(!window.update(cx, |page, _, _| page.ads.on()).unwrap());
    }

    #[gpui_kit::test]
    fn a_game_that_stops_sooner_leaves_the_slots(cx: &mut TestAppContext) {
        let window = open(true, cx);
        probe(window, Some(true), cx);
        pass(20, cx);
        probe(window, Some(false), cx);
        pass(5, cx);
        probe(window, Some(true), cx);
        pass(10, cx);
        assert_eq!(window.update(cx, |page, _, _| page.views()).unwrap(), 2);
    }

    #[gpui_kit::test]
    fn the_slots_come_back_once_the_game_has_stopped(cx: &mut TestAppContext) {
        let window = open(true, cx);
        probe(window, Some(true), cx);
        pass(30, cx);
        assert!(!window.update(cx, |page, _, _| page.ads.on()).unwrap());
        let draws = window.update(cx, |page, _, _| page.draws).unwrap();
        probe(window, Some(false), cx);
        assert!(window.update(cx, |page, _, _| page.ads.on()).unwrap());
        cx.run_until_parked();
        assert!(window.update(cx, |page, _, _| page.draws).unwrap() > draws);
    }

    #[gpui_kit::test]
    fn a_screen_over_the_pages_leaves_the_slots(cx: &mut TestAppContext) {
        let window = open(true, cx);
        probe(window, None, cx);
        pass(60, cx);
        assert_eq!(window.update(cx, |page, _, _| page.views()).unwrap(), 2);
    }

    #[gpui_kit::test]
    fn switched_off_only_drawing_the_window_starts_the_wait(cx: &mut TestAppContext) {
        let window = open(false, cx);
        probe(window, Some(true), cx);
        pass(60, cx);
        assert_eq!(window.update(cx, |page, _, _| page.views()).unwrap(), 2);
        window.update(cx, |_, _, cx| cx.notify()).unwrap();
        cx.run_until_parked();
        pass(30, cx);
        assert_eq!(window.update(cx, |page, _, _| page.views()).unwrap(), 0);
    }

    #[test]
    fn a_minimised_window_is_told_to_the_slots_unless_switched_off() {
        for background in [true, false] {
            let ads = two_slots(background);
            let told = || ads.host.as_ref().unwrap().borrow().backend.minimised;
            ads.window_visible(false);
            assert_eq!(told(), background);
            ads.window_visible(true);
            assert!(!told());
        }
    }

    #[test]
    fn the_log_line_counts_only_slots_that_closed() {
        assert_eq!(
            Closed::new(2, 0).map(|line| line.to_string()).as_deref(),
            Some("ads closed after 30 s of the game: 2 web views before, 0 after")
        );
        assert!(Closed::new(0, 0).is_none());
        assert!(Closed::new(1, 1).is_none());
    }
}
