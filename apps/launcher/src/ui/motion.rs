//! The launcher's motion: one set of springs and entrances, so everything moves the same way. An entrance plays when
//! its id first shows and again whenever the id changes; `spring_to` follows a value as it changes. Every one is a
//! spring, so reduced motion makes it jump to its end state on its own.

use gpui_kit::*;

use crate::ui::scale::px;

/// A quick spring with a hint of overshoot, for what the player moves: toggles, tabs, the dock.
pub(crate) fn snappy() -> SpringConfig {
    SpringConfig::new(520., 38., 1.)
}

/// A critically damped spring that settles in about a third of a second, for entrances, sizes and colours.
pub(crate) fn gentle() -> SpringConfig {
    SpringConfig::new(400., 40., 1.)
}

/// How far back each item of a run starts, so later items show a beat after earlier ones.
const STAGGER: f32 = 0.3;
/// Items past this many start with the last of them, so a long list doesn't trickle in.
const STAGGERED: usize = 12;

/// How an element arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Enter {
    /// Fades in where it is.
    Fade,
    /// Fades in while rising `px` into place.
    Rise(f32),
    /// Fades in while dropping `px` into place, for menus under what opened them.
    Drop(f32),
    /// Fades in while sliding `px` in from the right.
    FromRight(f32),
}

impl Enter {
    /// The standard rise for a page, a panel or a card.
    pub(crate) const RISE: Enter = Enter::Rise(10.);

    fn offset(self, t: f32) -> (f32, f32) {
        let left = 1. - t;
        match self {
            Self::Fade => (0., 0.),
            Self::Rise(d) => (0., d * left),
            Self::Drop(d) => (0., -d * left),
            Self::FromRight(d) => (d * left, 0.),
        }
    }
}

/// Where the `index`th item of a run starts its spring: below zero, so it stays hidden until the spring crosses it.
fn start_of(index: usize) -> f32 {
    -STAGGER * index.min(STAGGERED) as f32
}

/// The visible progress of an entrance spring at `value`, kept to 0..1.
fn shown(value: f32) -> f32 {
    value.clamp(0., 1.)
}

/// Entrances and springs for any element that can be styled. An entrance offsets the element with relative
/// positioning, so it must not be absolutely positioned itself: animate a wrapper of an absolute element instead.
pub(crate) trait Motion: Styled + IntoElement + Sized + 'static {
    /// Plays `how` when `id` first shows.
    fn enter(self, id: impl Into<ElementId>, how: Enter) -> AnyElement {
        self.enter_nth(id, 0, how)
    }

    /// Plays `how` as the `index`th of a run, each item showing a beat after the one before.
    fn enter_nth(self, id: impl Into<ElementId>, index: usize, how: Enter) -> AnyElement {
        let spring = SpringAnimation::new(gentle()).to(1.).from(start_of(index));
        self.with_spring(id, spring, move |el, v: f32| {
            let t = shown(v);
            let (x, y) = how.offset(t);
            el.relative().left(px(x)).top(px(y)).opacity(t)
        })
        .into_any_element()
    }

    /// Follows `target` with `config` whenever it changes, handing the current value to `paint`. A new id starts at
    /// `from` when given, else at the target.
    fn spring_to(
        self,
        id: impl Into<ElementId>,
        target: f32,
        from: Option<f32>,
        config: SpringConfig,
        paint: impl FnOnce(Self, f32) -> Self + 'static,
    ) -> AnyElement {
        let spring = SpringAnimation::new(config).to(target);
        let spring = match from {
            Some(f) => spring.from(f),
            None => spring,
        };
        self.with_spring(id, spring, paint).into_any_element()
    }
}

impl<E: Styled + IntoElement + 'static> Motion for E {}

/// Grows an absolutely placed underline from its centre to its full width when `id` first shows.
pub(crate) fn grow_from_centre(el: Div, id: impl Into<ElementId>) -> AnyElement {
    let spring = SpringAnimation::new(snappy()).to(1.).from(0.);
    el.with_spring(id, spring, |el, v: f32| {
        let side = relative(((1. - v) / 2.).clamp(-0.04, 0.5));
        el.left(side).right(side)
    })
    .into_any_element()
}

/// Fades an element in where it is when `id` first shows; fine for absolutely placed scrims and tints.
pub(crate) fn fade_in(el: impl Styled + IntoElement + 'static, id: impl Into<ElementId>) -> AnyElement {
    let spring = SpringAnimation::new(gentle()).to(1.).from(0.);
    el.with_spring(id, spring, |el, v: f32| el.opacity(shown(v)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Enter, STAGGERED, gentle, shown, start_of};
    use gpui_kit::SpringState;

    #[test]
    fn later_items_start_further_back_up_to_the_cap() {
        assert_eq!(start_of(0), 0.);
        assert!(start_of(3) < start_of(2));
        assert_eq!(start_of(40), start_of(STAGGERED));
        assert_eq!(shown(start_of(5)), 0.);
        assert_eq!(shown(1.08), 1.);
    }

    #[test]
    fn every_entrance_ends_in_place() {
        for how in [Enter::Fade, Enter::RISE, Enter::Drop(6.), Enter::FromRight(12.)] {
            assert_eq!(how.offset(1.), (0., 0.));
        }
        assert_eq!(Enter::Rise(10.).offset(0.), (0., 10.));
        assert_eq!(Enter::Drop(6.).offset(0.), (0., -6.));
    }

    #[test]
    fn a_run_settles_within_half_a_second() {
        let settle = |from: f32| {
            gentle()
                .settle_time(
                    SpringState {
                        position: from,
                        velocity: 0.,
                    },
                    1.,
                    0.01,
                )
                .as_secs_f32()
        };
        assert!(settle(start_of(0)) < 0.35, "{}", settle(start_of(0)));
        assert!(
            settle(start_of(STAGGERED)) < 0.5,
            "{}",
            settle(start_of(STAGGERED))
        );
    }
}
