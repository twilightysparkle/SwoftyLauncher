mod art;
mod games;
mod steps;
mod terms;
mod welcome;

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex};
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::session::{ONBOARDING_VERSION, UiMode};
use swofty_i18n::tr;

use crate::features::ads::Unit;
use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use swofty_ads::Consent;

const BUTTON_HEIGHT: f32 = 48.;

/// How long the consent form may take to load before the player can move on without it.
const CONSENT_WAIT: Duration = Duration::from_secs(25);

/// How long the form may stay open with no answer, from the ads step showing, before the player can
/// move on without one. Moving on that way gives no consent.
const ASKING_WAIT: Duration = Duration::from_secs(30);

/// How long the check at start waits for the consent page to say whether it needs an answer.
const CONSENT_CHECK: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Welcome,
    Language,
    Display,
    Games,
    Terms,
    Ads,
    Done,
}

impl Step {
    const ALL: [Step; 7] = [
        Step::Welcome,
        Step::Language,
        Step::Display,
        Step::Games,
        Step::Terms,
        Step::Ads,
        Step::Done,
    ];

    fn order(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

pub(crate) struct Onboarding {
    step: Step,
    mode: UiMode,
    /// Only the ad privacy choices: from Settings, or at start when no answer is saved.
    privacy_only: bool,
    /// Opens the form over a saved answer, so it can be changed.
    reopen: bool,
    consent_since: Instant,
    ads_since: Instant,
    timeout_logged: bool,
    /// The game picked on the games step; the first one installed when none is.
    game: Option<GameId>,
    library: games::Library,
    pub(crate) focus: FocusHandle,
}

impl Onboarding {
    pub(crate) fn new(mode: UiMode, cx: &mut App) -> Self {
        Self {
            step: Step::Welcome,
            mode,
            privacy_only: false,
            reopen: false,
            consent_since: Instant::now(),
            ads_since: Instant::now(),
            timeout_logged: false,
            game: None,
            library: games::Library::Reading,
            focus: cx.focus_handle(),
        }
    }
}

impl Shell {
    /// Opens onboarding when this version of it hasn't been seen.
    pub(crate) fn start_onboarding(&mut self, mode: UiMode, window: &mut Window, cx: &mut Context<Self>) {
        let wizard = Onboarding::new(mode, cx);
        window.focus(&wizard.focus, cx);
        self.overlays.onboarding = Some(wizard);
        self.watch_consent(cx);
        self.read_steam_library(cx);
    }

    /// Reads which apps the Steam libraries here hold, off the UI thread, for the games step.
    fn read_steam_library(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let library = cx
                .background_executor()
                .spawn(async { games::Library::read() })
                .await;
            this.update(cx, |s, cx| {
                let apps = match &library {
                    games::Library::Apps(apps) => apps.len().to_string(),
                    _ => "no".to_owned(),
                };
                crate::app::app_log::note(&format!("onboarding: Steam's package cache lists {apps} apps"));
                if let Some(wizard) = &mut s.overlays.onboarding {
                    wizard.library = library;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The ad privacy choices on their own, from Settings.
    pub(crate) fn open_ad_privacy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ads.restart_consent();
        let mut wizard = Onboarding::new(self.scaling.mode.unwrap_or_default(), cx);
        wizard.step = Step::Ads;
        wizard.privacy_only = true;
        wizard.reopen = true;
        window.focus(&wizard.focus, cx);
        self.overlays.onboarding = Some(wizard);
        self.watch_consent(cx);
        cx.notify();
    }

    /// Loads the consent page out of sight at start and opens the ad privacy
    /// choices when it still needs an answer, whoever the player is.
    pub(crate) fn check_ad_consent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ads.on() {
            return;
        }
        self.consent_check = true;
        let started = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let checking = this
                    .update_in(cx, |s, window, cx| s.consent_check_step(started, window, cx))
                    .unwrap_or(false);
                if !checking {
                    break;
                }
            }
        })
        .detach();
    }

    fn consent_check_step(&mut self, started: Instant, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.overlays.onboarding.is_some() {
            self.consent_check = false;
            return false;
        }
        self.ads.poll_consent();
        match self.ads.consent() {
            Some(Consent::Asking) => {
                self.consent_check = false;
                let mut wizard = Onboarding::new(self.scaling.mode.unwrap_or_default(), cx);
                wizard.step = Step::Ads;
                wizard.privacy_only = true;
                window.focus(&wizard.focus, cx);
                self.overlays.onboarding = Some(wizard);
                self.watch_consent(cx);
            }
            None if started.elapsed() < CONSENT_CHECK => return true,
            _ => {
                self.consent_check = false;
                self.ads.close(Unit::Consent);
            }
        }
        cx.notify();
        false
    }

    /// The consent page the check at start loads, out of sight.
    pub(crate) fn consent_probe(&self, p: Palette) -> Option<impl IntoElement> {
        if !self.consent_check || self.overlays.onboarding.is_some() {
            return None;
        }
        terms::preload(&self.ads, p)
    }

    /// Reads the consent page's reports while onboarding is open.
    fn watch_consent(&self, cx: &mut Context<Self>) {
        if !self.ads.on() {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let open = this
                    .update(cx, |s, cx| {
                        let waiting = s
                            .overlays
                            .onboarding
                            .as_ref()
                            .is_some_and(|w| w.step == Step::Ads)
                            && s.ads.consent().is_none();
                        s.log_consent_timeout();
                        if s.ads.poll_consent() || waiting {
                            cx.notify();
                        }
                        s.overlays.onboarding.is_some()
                    })
                    .unwrap_or(false);
                if !open {
                    break;
                }
            }
        })
        .detach();
    }

    fn log_consent_timeout(&mut self) {
        let consent = self.ads.consent();
        let Some(wizard) = &self.overlays.onboarding else {
            return;
        };
        if wizard.step != Step::Ads
            || wizard.timeout_logged
            || consent.is_some_and(|c| c.settled())
            || !consent_settled_by(
                consent,
                wizard.consent_since.elapsed(),
                wizard.ads_since.elapsed(),
            )
        {
            return;
        }
        crate::app::app_log::note(&format!(
            "the ad consent form gave no answer (reported {consent:?}): moving on without consent"
        ));
        if let Some(wizard) = &mut self.overlays.onboarding {
            wizard.timeout_logged = true;
        }
    }

    /// Whether the ads step is part of onboarding: for everyone while ads are on.
    fn asks_ad_consent(&self) -> bool {
        self.ads.on()
    }

    fn onboarding_steps(&self) -> Vec<Step> {
        match &self.overlays.onboarding {
            Some(w) if w.privacy_only => vec![Step::Ads],
            Some(_) => Step::ALL
                .into_iter()
                .filter(|s| *s != Step::Ads || self.asks_ad_consent())
                .collect(),
            None => Vec::new(),
        }
    }

    fn onboarding_next(&self, step: Step) -> Option<Step> {
        self.onboarding_steps()
            .into_iter()
            .find(|s| s.order() > step.order())
    }

    fn onboarding_previous(&self, step: Step) -> Option<Step> {
        self.onboarding_steps()
            .into_iter()
            .rev()
            .find(|s| s.order() < step.order())
    }

    /// The consent form answered, nothing to ask, or given up on after [`CONSENT_WAIT`] or [`ASKING_WAIT`].
    fn consent_settled(&self) -> bool {
        self.overlays.onboarding.as_ref().is_some_and(|w| {
            consent_settled_by(
                self.ads.consent(),
                w.consent_since.elapsed(),
                w.ads_since.elapsed(),
            )
        })
    }

    fn onboarding_can_forward(&self, step: Step) -> bool {
        step != Step::Ads || self.consent_settled()
    }

    fn forward_label(&self, step: Step) -> &'static str {
        match step {
            _ if self.overlays.onboarding.as_ref().is_some_and(|w| w.privacy_only) => tr("Done"),
            Step::Welcome => tr("Get started"),
            Step::Terms | Step::Ads => tr("Accept"),
            Step::Done => tr("Start"),
            Step::Language | Step::Display | Step::Games => tr("Next"),
        }
    }

    fn onboarding_go(&mut self, step: Step, cx: &mut Context<Self>) {
        if let Some(wizard) = &mut self.overlays.onboarding {
            if step == Step::Ads && wizard.step != Step::Ads {
                wizard.ads_since = Instant::now();
            }
            wizard.step = step;
        }
        cx.notify();
    }

    fn onboarding_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.overlays.onboarding.as_ref().map(|w| w.step) else {
            return;
        };
        if !self.onboarding_can_forward(step) {
            return;
        }
        if step == Step::Terms && !self.accept_terms(window, cx) {
            return;
        }
        match self.onboarding_next(step) {
            Some(next) => self.onboarding_go(next, cx),
            None => self.onboarding_finish(window, cx),
        }
    }

    fn accept_terms(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match swofty_core::offline::record_accept(&self.store.root) {
            Ok(_) => true,
            Err(e) => {
                crate::app::app_log::action("accept the terms").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
                false
            }
        }
    }

    fn onboarding_back(&mut self, cx: &mut Context<Self>) {
        let previous = self
            .overlays
            .onboarding
            .as_ref()
            .and_then(|w| self.onboarding_previous(w.step));
        if let Some(previous) = previous {
            self.onboarding_go(previous, cx);
        }
    }

    /// Skipping goes straight to the terms, which can't be skipped.
    fn onboarding_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wizard) = &self.overlays.onboarding else {
            return;
        };
        if wizard.privacy_only || wizard.step == Step::Done {
            self.onboarding_finish(window, cx);
        } else if wizard.step.order() < Step::Terms.order() {
            self.onboarding_go(Step::Terms, cx);
        }
    }

    fn onboarding_pick_mode(&mut self, mode: UiMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(wizard) = &mut self.overlays.onboarding {
            wizard.mode = mode;
        }
        self.set_ui_mode(mode, window, cx);
    }

    fn onboarding_pick_language(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let languages = swofty_i18n::languages();
        let current = languages
            .iter()
            .position(|l| l.code == swofty_i18n::language())
            .unwrap_or(0);
        let target = current.saturating_add_signed(offset).min(languages.len() - 1);
        self.set_language(languages[target].code, window, cx);
    }

    pub(crate) fn onboarding_finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wizard) = self.overlays.onboarding.take() else {
            return;
        };
        self.ads.close(Unit::Consent);
        window.focus(&self.root_focus, cx);
        if wizard.privacy_only {
            cx.notify();
            return;
        }
        let game = wizard
            .game
            .or_else(|| games::default_game(&self.game_statuses(&wizard.library)));
        let mut config = self.store.config();
        config.onboarding = Some(ONBOARDING_VERSION);
        config.ui_mode = Some(wizard.mode);
        self.save_config_toast(&config, window, cx);
        self.scaling.mode = config.ui_mode;
        if let Some(game) = game {
            crate::app::app_log::note(&format!("onboarding: starting on {}", game.info().name));
            self.pick_game(game, window, cx);
        }
        cx.notify();
    }

    fn onboarding_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((step, root_focused)) = self
            .overlays
            .onboarding
            .as_ref()
            .map(|w| (w.step, w.focus.is_focused(window)))
        else {
            return;
        };
        match (key, step) {
            ("escape", _) => self.onboarding_skip(window, cx),
            ("enter", _) if root_focused => self.onboarding_forward(window, cx),
            ("down", Step::Language) => self.onboarding_pick_language(1, window, cx),
            ("up", Step::Language) => self.onboarding_pick_language(-1, window, cx),
            ("left", Step::Display) => self.onboarding_pick_mode(UiMode::Pc, window, cx),
            ("right", Step::Display) => self.onboarding_pick_mode(UiMode::Tv, window, cx),
            ("left", _) => self.onboarding_back(cx),
            ("right", _) => self.onboarding_forward(window, cx),
            _ => {}
        }
    }

    pub(crate) fn onboarding_view(&self, p: Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let wizard = self.overlays.onboarding.as_ref()?;
        let step = wizard.step;
        let body = match step {
            Step::Welcome => welcome::view(p),
            Step::Language => self.language_step(p, cx),
            Step::Display => self.display_step(wizard.mode, p, cx),
            Step::Games => self.games_step(p, cx),
            Step::Terms => terms::eula(p),
            Step::Ads => self.ads_step(wizard.privacy_only, wizard.reopen, p),
            Step::Done => steps::done(p),
        };
        let stage = steps::stage(if cx.reduce_motion() {
            body.into_any_element()
        } else {
            steps::enter(step, body).into_any_element()
        });
        let early = step.order() < Step::Ads.order() && self.asks_ad_consent();
        Some(
            crate::ui::takeover("onboarding", p)
                .track_focus(&wizard.focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    this.onboarding_key(ev.keystroke.key.as_str(), window, cx);
                }))
                .child(welcome::backdrop(step, p))
                .child(crate::ui::title_bar(p))
                .child(stage)
                .child(self.footer(step, p, cx))
                .children(early.then(|| terms::preload(&self.ads, p)).flatten()),
        )
    }

    fn footer(&self, step: Step, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let privacy_only = self.overlays.onboarding.as_ref().is_some_and(|w| w.privacy_only);
        let back = match self.onboarding_previous(step) {
            Some(_) => Button::new("onboarding-back")
                .outline()
                .large()
                .h(px(BUTTON_HEIGHT))
                .px(px(24.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(Icon::new(IconName::ArrowLeft).size(px(18.)))
                        .child(div().text_size(font_px(16.)).child(tr("Back"))),
                )
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_back(cx)))
                .into_any_element(),
            None if step.order() < Step::Terms.order() || privacy_only => Button::new("onboarding-skip")
                .ghost()
                .large()
                .h(px(BUTTON_HEIGHT))
                .px(px(20.))
                .child(
                    div()
                        .text_size(font_px(15.))
                        .text_color(p.text_muted)
                        .child(if privacy_only { tr("Close") } else { tr("Skip") }),
                )
                .on_click(cx.listener(|this, _, window, cx| this.onboarding_skip(window, cx)))
                .into_any_element(),
            None => div().into_any_element(),
        };
        let forward = Button::new("onboarding-next")
            .primary()
            .large()
            .h(px(BUTTON_HEIGHT))
            .px(px(28.))
            .disabled(!self.onboarding_can_forward(step))
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .text_size(font_px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.forward_label(step)),
                    )
                    .child(Icon::new(IconName::ArrowRight).size(px(18.))),
            )
            .on_click(cx.listener(|this, _, window, cx| this.onboarding_forward(window, cx)));
        let steps = self.onboarding_steps();
        h_flex()
            .w_full()
            .px(px(40.))
            .pb(px(32.))
            .items_center()
            .child(div().flex_1().flex().justify_start().child(back))
            .children((steps.len() > 1).then(|| steps::dots(step, &steps, p)))
            .child(div().flex_1().flex().justify_end().child(forward))
    }
}

/// Whether the player may move on from the ads step. A form that never answered settles after its
/// wait, and moving on then records no consent.
fn consent_settled_by(consent: Option<Consent>, since_open: Duration, since_ads: Duration) -> bool {
    match consent {
        None => since_open >= CONSENT_WAIT,
        Some(Consent::Asking) => since_ads >= ASKING_WAIT,
        Some(answered) => answered.settled(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ASKING_WAIT, CONSENT_WAIT, Consent, Duration, consent_settled_by};

    const NONE: Duration = Duration::ZERO;

    #[test]
    fn a_form_that_never_draws_settles_after_the_wait() {
        let late = ASKING_WAIT;
        assert!(!consent_settled_by(
            Some(Consent::Asking),
            late * 10,
            ASKING_WAIT - Duration::from_secs(1)
        ));
        assert!(consent_settled_by(Some(Consent::Asking), NONE, late));
    }

    #[test]
    fn a_page_that_never_reports_settles_after_the_wait() {
        assert!(!consent_settled_by(
            None,
            CONSENT_WAIT - Duration::from_secs(1),
            NONE
        ));
        assert!(consent_settled_by(None, CONSENT_WAIT, NONE));
    }

    #[test]
    fn a_real_answer_settles_at_once() {
        for answer in [Consent::Given, Consent::NotNeeded, Consent::Unavailable] {
            assert!(consent_settled_by(Some(answer), NONE, NONE));
        }
    }
}
