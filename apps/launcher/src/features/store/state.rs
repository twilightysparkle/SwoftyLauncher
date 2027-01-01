use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use swofty_core::online::server::api::{Api, ApiError};
use swofty_core::online::server::sign_in::Session;
use swofty_core::online::server::support::{
    BIO_MAX, Claimed, Kind, Me, Preview, Subscription as Plan, Supporter, dollars_to_cents, tier_name,
};
use swofty_i18n::{tr, trf};

use crate::features::time_trial::Load;
use crate::shell::Shell;
use crate::shell::account_checks::Payment;
use crate::shell::host::{Host, Hosted};
use crate::shell::notices::Notification;

/// How old the previews may be before opening Discover fetches them again.
const PREVIEWS_FRESH: Duration = Duration::from_secs(600);

pub(super) struct Inputs {
    pub bio: Entity<InputState>,
    pub amount: Entity<InputState>,
    pub email: Entity<InputState>,
    pub payment: Entity<InputState>,
    _subs: Vec<Subscription>,
}

pub(crate) struct StorePage {
    pub supporters: Load<Vec<Supporter>>,
    pub previews: Vec<Preview>,
    /// When the previews were last fetched or asked for; none after a failure.
    previews_at: Option<Instant>,
    pub me: Load<Me>,
    /// Whether the user was a Supporter+ before the status that is loading now.
    was_plus: bool,
    /// The session `me` belongs to, so a switch to another account fetches it again.
    me_for: Option<String>,
    pub(super) inputs: Option<Inputs>,
    pub bio_synced: bool,
    pub mode: String,
    pub busy: bool,
    pub notice: Option<(bool, String)>,
    pub claimed: Option<Claimed>,
    pub claim_open: bool,
    pub listing_open: bool,
    /// A Stripe page was opened, so the page loads again the next time it opens.
    pub stale: bool,
}

impl Default for StorePage {
    fn default() -> Self {
        Self {
            supporters: Load::Idle,
            previews: Vec::new(),
            previews_at: None,
            me: Load::Idle,
            was_plus: false,
            me_for: None,
            inputs: None,
            bio_synced: false,
            mode: "discord".to_owned(),
            busy: false,
            notice: None,
            claimed: None,
            claim_open: false,
            listing_open: false,
            stale: false,
        }
    }
}

/// What the store page borrows from the shell: who is signed in.
pub(crate) struct StoreNeeds<'a> {
    pub(crate) session: Option<&'a Session>,
}

impl StoreNeeds<'_> {
    fn api(&self) -> Api {
        Api::new(self.session.map(|s| s.token.as_str()).unwrap_or_default())
    }

    fn signed_in(&self) -> bool {
        self.session.is_some()
    }

    fn who(&self) -> Option<&str> {
        self.session.map(|s| s.token.as_str())
    }
}

/// What the shell follows when the store page loads.
pub(crate) enum StoreChange {
    /// The supporters' avatars and the previews' pictures to fetch.
    Images(Vec<String>),
    /// An email account paid for this tier, which waits for a Discord sign-in.
    Waiting(String),
    /// The player opened a payment page or claimed a payment, so their role may come soon.
    Payment(Payment),
}

impl Hosted for StorePage {
    type Needs<'a> = StoreNeeds<'a>;
    type Change = StoreChange;
}

impl StorePage {
    pub(super) fn inputs<H: Host<Self>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> (
        Entity<InputState>,
        Entity<InputState>,
        Entity<InputState>,
        Entity<InputState>,
    ) {
        if host.split().0.inputs.is_none() {
            let make = |hint: &'static str, window: &mut Window, cx: &mut Context<H>| {
                cx.new(|cx| InputState::new(window, cx).placeholder(tr(hint)))
            };
            let bio = make("One sentence about you (shown next to your name)", window, cx);
            let amount = make("20", window, cx);
            let email = make("Email used on Stripe", window, cx);
            let payment = make("Invoice or payment ID", window, cx);
            let subs = [&bio, &amount, &email, &payment]
                .into_iter()
                .map(|state| {
                    cx.subscribe(state, |_, _, ev: &InputEvent, cx| {
                        if matches!(ev, InputEvent::Change) {
                            cx.notify();
                        }
                    })
                })
                .collect();
            host.split().0.inputs = Some(Inputs {
                bio,
                amount,
                email,
                payment,
                _subs: subs,
            });
        }
        let i = host.split().0.inputs.as_ref().expect("made above");
        (
            i.bio.clone(),
            i.amount.clone(),
            i.email.clone(),
            i.payment.clone(),
        )
    }

    /// Fetches the previews for Discover, unless they are fresh. A failure keeps what there is and is tried again
    /// the next time.
    pub(crate) fn fetch_previews<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if !page.ask_previews(Instant::now()) {
            return;
        }
        let api = needs.api();
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move { api.support_previews() })
                .await;
            this.update(cx, |host, cx| {
                let images = host.split().0.take_previews(got);
                host.changed(StoreChange::Images(images), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the user is a Supporter+. A status that is loading again keeps the last answer.
    pub(crate) fn plus(&self) -> bool {
        match &self.me {
            Load::Ready(me) => me.active && me.tier.as_deref() == Some("supporter_plus"),
            Load::Loading => self.was_plus,
            _ => false,
        }
    }

    fn ask_previews(&mut self, now: Instant) -> bool {
        let due = self
            .previews_at
            .is_none_or(|at| now.saturating_duration_since(at) >= PREVIEWS_FRESH);
        if due {
            self.previews_at = Some(now);
        }
        due
    }

    /// Takes the fetched previews, and gives back their pictures.
    fn take_previews(&mut self, got: Result<Vec<Preview>, ApiError>) -> Vec<String> {
        match got {
            Ok(previews) => self.previews = previews,
            Err(_) => self.previews_at = None,
        }
        self.previews.iter().filter_map(|p| p.icon.clone()).collect()
    }

    /// Loads the page when it opens, unless what it shows is already loaded or loading.
    pub(crate) fn open<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if page.needs_load(needs.signed_in()) {
            Self::reload(host, cx);
        }
    }

    /// Fetches the signed-in user's support once per sign-in, which decides their ads.
    pub(crate) fn sync<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if page.follow_sign_in(needs.who()) {
            Self::fetch_me(host, cx);
        }
    }

    fn fetch_me<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        let api = needs.api();
        page.was_plus = page.plus();
        page.me = Load::Loading;
        cx.spawn(async move |this, cx| {
            let me = cx
                .background_executor()
                .spawn(async move { api.support_me() })
                .await;
            this.update(cx, |host, cx| {
                let (page, needs) = host.split();
                if needs.signed_in() {
                    page.me = load(me);
                }
                let waiting = match &page.me {
                    Load::Ready(me) if me.discord_needed => me.waiting.clone(),
                    _ => None,
                };
                if let Some(tier) = waiting {
                    host.changed(StoreChange::Waiting(tier), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn reload<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        let api = needs.api();
        let signed_in = needs.signed_in();
        page.reloading(signed_in);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (supporters, previews, me) = cx
                .background_executor()
                .spawn(async move {
                    (
                        api.support_supporters(),
                        api.support_previews(),
                        signed_in.then(|| api.support_me()),
                    )
                })
                .await;
            this.update(cx, |host, cx| {
                let images = host.split().0.take_reload(supporters, previews, me);
                host.changed(StoreChange::Images(images), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn checkout<H: Host<Self>>(
        host: &mut H,
        kind: Kind,
        amount: Option<String>,
        cx: &mut Context<H>,
    ) {
        let (page, needs) = host.split();
        let Ok(cents) = checkout_cents(kind, amount.as_deref()) else {
            page.notice = Some((false, tr("Enter an amount in dollars, like 20.").to_owned()));
            cx.notify();
            return;
        };
        if page.busy || (kind != Kind::OneTime && !needs.signed_in()) {
            return;
        }
        let api = needs.api();
        page.busy = true;
        page.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let url = cx
                .background_executor()
                .spawn(async move { api.support_checkout(kind, cents) })
                .await;
            this.update(cx, |host, cx| {
                if let Some((url, payment)) = host.split().0.take_link(url) {
                    cx.open_url(&url);
                    host.changed(StoreChange::Payment(payment), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens Stripe's page for managing the user's subscription, or for switching it to `switch_to`.
    pub(super) fn portal<H: Host<Self>>(host: &mut H, switch_to: Option<Kind>, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if !page.begin(needs.signed_in()) {
            return;
        }
        let api = needs.api();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let url = cx
                .background_executor()
                .spawn(async move { api.support_portal(switch_to) })
                .await;
            this.update(cx, |host, cx| {
                if let Some((url, payment)) = host.split().0.take_link(url) {
                    cx.open_url(&url);
                    host.changed(StoreChange::Payment(payment), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The signed-in user's subscription, once their status is loaded.
    pub(super) fn subscription(&self) -> Option<&Plan> {
        match &self.me {
            Load::Ready(me) => me.subscription.as_ref(),
            _ => None,
        }
    }

    pub(super) fn claim<H: Host<Self>>(host: &mut H, email: String, payment: String, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if !page.begin(needs.signed_in()) {
            return;
        }
        let api = needs.api();
        page.claimed = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move { api.support_claim(email.trim(), payment.trim()) })
                .await;
            this.update(cx, |host, cx| {
                if let Some(payment) = host.split().0.take_claim(got) {
                    host.changed(StoreChange::Payment(payment), cx);
                    Self::reload(host, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn save<H: Host<Self>>(host: &mut H, bio: String, cx: &mut Context<H>) {
        let (page, needs) = host.split();
        if !page.begin(needs.signed_in()) {
            return;
        }
        let api = needs.api();
        let bio: String = bio.trim().chars().take(BIO_MAX).collect();
        let mode = page.mode.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move { api.support_update(Some(&bio), Some(&mode)) })
                .await;
            this.update(cx, |host, cx| {
                if host.split().0.take_saved(got) {
                    Self::reload(host, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn needs_load(&self, signed_in: bool) -> bool {
        self.stale
            || matches!(self.supporters, Load::Idle | Load::Failed(_))
            || (signed_in && matches!(self.me, Load::Idle | Load::Failed(_)))
    }

    /// Forgets the support status of someone who signed out or switched accounts. True when the
    /// signed-in user's status still has to be fetched.
    fn follow_sign_in(&mut self, who: Option<&str>) -> bool {
        let Some(who) = who else {
            self.me = Load::Idle;
            self.me_for = None;
            self.was_plus = false;
            return false;
        };
        if self.me_for.as_deref() != Some(who) {
            self.me_for = Some(who.to_owned());
            self.me = Load::Idle;
            self.was_plus = false;
        }
        matches!(self.me, Load::Idle | Load::Failed(_))
    }

    fn reloading(&mut self, signed_in: bool) {
        self.stale = false;
        self.supporters = Load::Loading;
        self.was_plus = signed_in && self.plus();
        self.me = if signed_in { Load::Loading } else { Load::Idle };
    }

    /// Takes a reload's results, and gives back the supporters' avatar links and the previews' pictures.
    /// Previews that fail to load keep the ones loaded before.
    fn take_reload(
        &mut self,
        supporters: Result<Vec<Supporter>, ApiError>,
        previews: Result<Vec<Preview>, ApiError>,
        me: Option<Result<Me, ApiError>>,
    ) -> Vec<String> {
        if let Ok(previews) = previews {
            self.previews = previews;
            self.previews_at = Some(Instant::now());
        }
        let supporters = supporters.map(|mut all| {
            all.sort_by_key(|x| !x.plus());
            all
        });
        let images = supporters
            .iter()
            .flatten()
            .filter_map(|x| x.display.avatar_url.clone())
            .chain(self.previews.iter().filter_map(|p| p.icon.clone()))
            .collect();
        self.supporters = load(supporters);
        self.me = me.map(load).unwrap_or(Load::Idle);
        if let Load::Ready(me) = &self.me {
            self.mode = me.display_mode.clone().unwrap_or_else(|| "discord".into());
        }
        self.bio_synced = false;
        images
    }

    /// Starts a change that needs a signed-in user, unless one is already running.
    fn begin(&mut self, signed_in: bool) -> bool {
        if !signed_in || self.busy {
            return false;
        }
        self.busy = true;
        self.notice = None;
        true
    }

    /// Takes the Stripe link to open, or says why there is none.
    fn take_link(&mut self, url: Result<String, ApiError>) -> Option<(String, Payment)> {
        self.busy = false;
        let url = url.map_err(|e| self.notice = Some((false, e.message))).ok();
        self.stale |= url.is_some();
        url.map(|url| (url, Payment::PageOpened))
    }

    /// Takes a claim's result. Gives the payment when the page has to load again to show it.
    fn take_claim(&mut self, got: Result<Claimed, ApiError>) -> Option<Payment> {
        self.busy = false;
        match got {
            Ok(claimed) => {
                self.claimed = Some(claimed);
                Some(Payment::Claimed)
            }
            Err(e) => {
                self.notice = Some((false, e.message));
                None
            }
        }
    }

    /// Takes a save's result. True when the page has to load again to show it.
    fn take_saved(&mut self, got: Result<(), ApiError>) -> bool {
        self.busy = false;
        self.notice = Some(match got {
            Ok(()) => (true, tr("Saved.").to_owned()),
            Err(e) => (false, e.message),
        });
        self.notice.as_ref().is_some_and(|(ok, _)| *ok)
    }
}

impl Host<StorePage> for Shell {
    fn split(&mut self) -> (&mut StorePage, StoreNeeds<'_>) {
        (
            &mut self.store_page,
            StoreNeeds {
                session: self.account.session.as_ref(),
            },
        )
    }

    fn changed(&mut self, change: StoreChange, cx: &mut Context<Self>) {
        match change {
            StoreChange::Images(images) => {
                crate::features::multiplayer::Multiplayer::load_faces(self, images, cx)
            }
            StoreChange::Payment(payment) => self.account.checks.after(payment, std::time::Instant::now()),
            StoreChange::Waiting(tier) => {
                let shell = cx.entity().downgrade();
                let note = Notification::warning(trf!(
                    "You paid for {tier} with this email account. Supporter perks are Discord roles: log in with Discord on the Donate page and your payment moves there.",
                    tier = tier_name(&tier)
                ))
                .title(tr("Your Supporter perks are waiting"))
                .autohide(false)
                .action(tr("Open Donate"), move |_, cx| {
                    shell
                        .update(cx, |s, cx| s.open_page(crate::shell::Page::Store, cx))
                        .ok();
                });
                self.account.toasts.push(note);
            }
        }
    }
}

/// The cents a checkout asks for: a one-time gift needs an amount in dollars, a subscription none.
fn checkout_cents(kind: Kind, amount: Option<&str>) -> Result<Option<u64>, ()> {
    match kind {
        Kind::OneTime => amount.and_then(dollars_to_cents).map(Some).ok_or(()),
        _ => Ok(None),
    }
}

fn load<T>(got: Result<T, ApiError>) -> Load<T> {
    match got {
        Ok(v) => Load::Ready(v),
        Err(e) => Load::Failed(e.message),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};
    use swofty_core::online::server::api::ApiError;
    use swofty_core::online::server::support::{Claimed, Kind, Preview, Supporter};

    use super::{Load, StorePage, checkout_cents};
    use crate::shell::account_checks::{Checks, Payment};

    fn error(message: &str) -> ApiError {
        ApiError {
            status: 500,
            message: message.to_owned(),
            retry_after: None,
            offline: false,
        }
    }

    fn supporter(avatar: Option<&str>) -> Supporter {
        serde_json::from_value(serde_json::json!({
            "tier": "plus",
            "display": { "avatar_url": avatar },
        }))
        .unwrap()
    }

    fn member(tier: &str, name: &str) -> Supporter {
        serde_json::from_value(serde_json::json!({
            "tier": tier,
            "display": { "name": name },
        }))
        .unwrap()
    }

    fn preview(id: &str, image: Option<&str>) -> Preview {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "title": "F1 2011",
            "summary": "Early beta testing",
            "highlights": ["KERS"],
            "image": image,
            "icon": image.map(|x| x.replace(".png", "-icon.png")),
            "addons": [],
            "posted": 1_763_480_000u64,
            "link": null,
        }))
        .unwrap()
    }

    /// The seconds in the next `end` at which the account is checked after `payment`.
    fn checks_after(payment: Payment, end: u64) -> Vec<u64> {
        let (mut checks, now) = (Checks::default(), Instant::now());
        assert!(!checks.due(now, false, false));
        checks.after(payment, now);
        (0..end)
            .filter(|s| checks.due(now + Duration::from_secs(*s), false, false))
            .collect()
    }

    #[test]
    fn a_payment_page_or_a_claim_has_the_account_checked_quickly_and_a_failed_one_does_not() {
        let mut page = StorePage::default();
        let (_, payment) = page.take_link(Ok("https://pay".to_owned())).unwrap();
        assert_eq!(checks_after(payment, 35), [10, 20, 30]);
        let claimed: Claimed = serde_json::from_value(serde_json::json!({ "tier": "plus" })).unwrap();
        let payment = page.take_claim(Ok(claimed)).unwrap();
        assert_eq!(checks_after(payment, 35), [0, 10, 20, 30]);
        assert_eq!(page.take_link(Err(error("stripe down"))), None);
        assert_eq!(page.take_claim(Err(error("no such payment"))), None);
    }

    #[test]
    fn a_one_time_gift_needs_an_amount_and_a_subscription_none() {
        assert!(checkout_cents(Kind::OneTime, None).is_err());
        assert!(checkout_cents(Kind::OneTime, Some("lots")).is_err());
        assert_eq!(checkout_cents(Kind::OneTime, Some("20")), Ok(Some(2000)));
        assert_eq!(checkout_cents(Kind::Supporter, Some("lots")), Ok(None));
    }

    #[test]
    fn the_page_loads_until_its_supporters_and_the_users_status_are_in() {
        let mut page = StorePage::default();
        assert!(page.needs_load(false));
        page.reloading(false);
        assert!(!page.needs_load(false));
        assert!(matches!(page.me, Load::Idle));
        assert!(page.needs_load(true));
        page.reloading(true);
        assert!(!page.needs_load(true));
    }

    #[test]
    fn signing_out_forgets_the_status_and_signing_in_fetches_it_once() {
        let mut page = StorePage::default();
        assert!(page.follow_sign_in(Some("a")));
        page.me = Load::Loading;
        assert!(!page.follow_sign_in(Some("a")));
        assert!(!page.follow_sign_in(None));
        assert!(matches!(page.me, Load::Idle));
        page.me = Load::Failed("down".to_owned());
        assert!(page.follow_sign_in(Some("a")));
    }

    #[test]
    fn switching_accounts_fetches_the_new_accounts_status() {
        let mut page = StorePage::default();
        assert!(page.follow_sign_in(Some("mail")));
        page.me = Load::Loading;
        assert!(page.follow_sign_in(Some("discord")));
        assert!(matches!(page.me, Load::Idle));
        page.me = Load::Loading;
        assert!(!page.follow_sign_in(Some("discord")));
    }

    #[test]
    fn a_reload_shows_its_results_and_hands_back_the_pictures_to_fetch() {
        let mut page = StorePage {
            bio_synced: true,
            ..Default::default()
        };
        let images = page.take_reload(
            Ok(vec![supporter(Some("https://a/1.png")), supporter(None)]),
            Ok(vec![
                preview("swofty-2011", Some("https://a/2011.png")),
                preview("bare", None),
            ]),
            None,
        );
        assert_eq!(images, ["https://a/1.png", "https://a/2011-icon.png"]);
        assert!(matches!(&page.supporters, Load::Ready(s) if s.len() == 2));
        assert_eq!(page.previews.len(), 2);
        assert!(matches!(page.me, Load::Idle));
        assert!(!page.bio_synced);
        page.take_reload(Err(error("supporters down")), Ok(Vec::new()), None);
        assert!(matches!(&page.supporters, Load::Failed(m) if m == "supporters down"));
    }

    #[test]
    fn supporter_plus_members_are_listed_first_in_the_order_the_server_sent() {
        let mut page = StorePage::default();
        page.take_reload(
            Ok(vec![
                member("supporter", "Ann"),
                member("supporter_plus", "Bo"),
                member("supporter", "Cy"),
                member("supporter_plus", "Di"),
            ]),
            Ok(Vec::new()),
            None,
        );
        let Load::Ready(all) = &page.supporters else {
            panic!("the supporters did not load");
        };
        let names: Vec<_> = all.iter().filter_map(|x| x.display.name.as_deref()).collect();
        assert_eq!(names, ["Bo", "Di", "Ann", "Cy"]);
    }

    #[test]
    fn previews_show_what_the_server_sent_and_stay_when_a_reload_fails() {
        let mut page = StorePage::default();
        page.take_reload(Ok(Vec::new()), Err(error("down")), None);
        assert!(page.previews.is_empty());
        page.take_reload(Ok(Vec::new()), Ok(vec![preview("swofty-2011", None)]), None);
        assert_eq!(page.previews[0].id, "swofty-2011");
        page.take_reload(Ok(Vec::new()), Err(error("down")), None);
        assert_eq!(page.previews.len(), 1);
        page.take_reload(Ok(Vec::new()), Ok(Vec::new()), None);
        assert!(page.previews.is_empty());
    }

    #[test]
    fn discover_asks_for_the_previews_again_after_ten_minutes_or_a_failure() {
        let mut page = StorePage::default();
        let now = Instant::now();
        let later = |seconds: u64| now + Duration::from_secs(seconds);
        assert!(page.ask_previews(now));
        assert!(!page.ask_previews(later(599)));
        assert!(page.take_previews(Err(error("down"))).is_empty());
        assert!(page.previews.is_empty());
        assert!(page.ask_previews(later(599)));
        let images = page.take_previews(Ok(vec![preview("a", Some("https://a/a.png"))]));
        assert_eq!(images, ["https://a/a-icon.png"]);
        assert_eq!(page.previews.len(), 1);
        assert!(!page.ask_previews(later(1198)));
        assert!(page.ask_previews(later(1199)));
        page.take_previews(Err(error("down")));
        assert_eq!(page.previews.len(), 1);
    }

    #[test]
    fn a_supporter_plus_stays_one_while_the_status_loads_again_and_no_one_else_is() {
        let me = |tier: &str, active: bool| {
            Load::Ready(
                serde_json::from_value(serde_json::json!({ "active": active, "tier": tier })).unwrap(),
            )
        };
        let mut page = StorePage::default();
        assert!(!page.plus());
        page.follow_sign_in(Some("a"));
        page.me = Load::Loading;
        assert!(!page.plus());
        page.me = me("supporter", true);
        assert!(!page.plus());
        page.me = me("supporter_plus", false);
        assert!(!page.plus());
        page.me = me("supporter_plus", true);
        assert!(page.plus());
        page.reloading(true);
        assert!(page.plus());
        page.me = Load::Failed("down".to_owned());
        assert!(!page.plus());
        page.me = me("supporter_plus", true);
        page.reloading(true);
        page.follow_sign_in(Some("b"));
        page.me = Load::Loading;
        assert!(!page.plus());
    }

    #[test]
    fn a_change_waits_for_sign_in_and_for_the_last_one_to_finish() {
        let mut page = StorePage::default();
        assert!(!page.begin(false));
        page.notice = Some((false, "old".to_owned()));
        assert!(page.begin(true));
        assert!(page.busy && page.notice.is_none());
        assert!(!page.begin(true));
    }

    #[test]
    fn a_saved_bio_reloads_and_a_failed_one_says_why() {
        let mut page = StorePage {
            busy: true,
            ..Default::default()
        };
        assert!(page.take_saved(Ok(())));
        assert!(!page.busy);
        page.busy = true;
        assert!(!page.take_saved(Err(error("too long"))));
        assert_eq!(page.notice, Some((false, "too long".to_owned())));
        page.busy = true;
        assert_eq!(page.take_link(Err(error("stripe down"))), None);
        assert!(!page.busy && !page.stale);
        assert_eq!(
            page.take_link(Ok("https://pay".to_owned())),
            Some(("https://pay".to_owned(), Payment::PageOpened))
        );
    }

    #[test]
    fn opening_a_stripe_page_loads_the_page_again_the_next_time_it_opens() {
        let mut page = StorePage::default();
        page.reloading(true);
        assert!(!page.needs_load(true));
        assert!(page.take_link(Ok("https://billing".to_owned())).is_some());
        assert!(page.needs_load(true) && page.needs_load(false));
        page.reloading(true);
        assert!(!page.stale && !page.needs_load(true));
    }

    #[test]
    fn the_subscription_shows_once_the_status_is_loaded() {
        let mut page = StorePage::default();
        assert_eq!(page.subscription(), None);
        page.me = Load::Ready(
            serde_json::from_value(serde_json::json!({
                "active": true,
                "tier": "supporter",
                "subscription": { "tier": "supporter", "ending": false },
            }))
            .unwrap(),
        );
        assert_eq!(page.subscription().map(|s| s.tier.as_str()), Some("supporter"));
        page.me = Load::Ready(serde_json::from_value(serde_json::json!({ "active": true })).unwrap());
        assert_eq!(page.subscription(), None);
    }
}
