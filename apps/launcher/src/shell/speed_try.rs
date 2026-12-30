//! For a measurement only, not for main: with `SWOFTY_SPEED_OUT=<file>` the launcher opens Library and Discover,
//! scrolls them with wheel events and writes how long each frame took to that file, then closes.

use super::Shell;
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const FRAMES: usize = 600;
/// Wheel frames before the direction turns.
const TURN: usize = 150;

pub(crate) fn wanted() -> Option<std::path::PathBuf> {
    std::env::var_os("SWOFTY_SPEED_OUT").map(Into::into)
}

#[derive(Default)]
struct Run {
    draws: Vec<u32>,
    inputs: Vec<u32>,
    gaps: Vec<u32>,
    last: Option<Instant>,
    done: bool,
    items: usize,
    furthest: usize,
}

/// Milliseconds since the program was started, as the script that started it noted in `SWOFTY_SPEED_T0`.
fn since_start() -> f64 {
    let began: f64 = std::env::var("SWOFTY_SPEED_T0")
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or_default();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    now.as_secs_f64() * 1000. - began
}

fn frame(run: Rc<RefCell<Run>>, list: ListState, window: &mut Window, cx: &mut App) {
    let n = run.borrow().draws.len();
    if n == FRAMES {
        run.borrow_mut().done = true;
        return;
    }
    let size = window.viewport_size();
    let at = point(size.width * 0.5, size.height * 0.6);
    let dir = if (n / TURN).is_multiple_of(2) { -1. } else { 1. };
    let began = Instant::now();
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(60. * dir))),
            ..Default::default()
        }),
        cx,
    );
    let fed = Instant::now();
    window.refresh();
    window.draw(cx).clear(cx);
    let drawn = Instant::now();
    {
        let mut r = run.borrow_mut();
        r.items = list.item_count();
        r.furthest = r.furthest.max(list.logical_scroll_top().item_ix);
        r.inputs.push((fed - began).as_micros() as u32);
        r.draws.push((drawn - fed).as_micros() as u32);
        if let Some(last) = r.last.replace(began) {
            r.gaps.push((began - last).as_micros() as u32);
        }
    }
    window.on_next_frame(move |window, cx| frame(run, list, window, cx));
    window.request_animation_frame();
}

impl Shell {
    fn speed_list(&self, page: &str) -> ListState {
        match page {
            "addons" => self.addons.speed_list(),
            _ => self.browser.speed_list(),
        }
    }
}

pub(crate) fn start(shell: Entity<Shell>, window: &mut Window, cx: &mut App) {
    let Some(out) = wanted() else { return };
    let built = since_start();
    let drawn = Rc::new(std::cell::Cell::new(0.));
    let first = drawn.clone();
    // The first callback runs before the frame with the shell in it, the second after.
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, _| first.set(since_start()));
        window.request_animation_frame();
    });
    window
        .spawn(cx, async move |cx| {
            let timers = cx.background_executor().clone();
            let wait = |s: f32| timers.timer(Duration::from_secs_f32(s));
            wait(8.).await;
            let mut lines =
                serde_json::json!({ "shell_built_ms": built, "shell_drawn_ms": drawn.get() }).to_string();
            lines.push('\n');
            for page in ["addons", "browser"] {
                shell
                    .update_in(cx, |s, window, cx| s.open_asked(page, window, cx))
                    .ok();
                wait(4.).await;
                let list = shell.read_with(cx, |s, _| s.speed_list(page));
                for pass in 0..4 {
                    let run = Rc::new(RefCell::new(Run::default()));
                    let (first, list) = (run.clone(), list.clone());
                    cx.update(|window, _| {
                        window.on_next_frame(move |window, cx| frame(first, list, window, cx));
                        window.refresh();
                    })
                    .ok();
                    while !run.borrow().done {
                        wait(0.1).await;
                    }
                    let r = run.borrow();
                    lines += &serde_json::json!({
                        "page": page, "pass": pass, "items": r.items, "furthest": r.furthest,
                        "draw_us": r.draws, "input_us": r.inputs, "gap_us": r.gaps,
                    })
                    .to_string();
                    lines.push('\n');
                }
            }
            std::fs::write(&out, lines).ok();
            cx.update(|_, cx| cx.quit()).ok();
        })
        .detach();
}
