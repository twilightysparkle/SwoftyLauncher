//! The Profile page: a player's banner, who they are, what they show off, and what you can do with them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::overcooked_2::levels::api::Level;
use swofty_core::online::multiplayer::types::CareerKind;
use swofty_core::social::client::{Client, Requested, SocialError, Target};
use swofty_core::social::{
    Badge, CoopCareer, FriendRequest, Friendship, Presence, Profile, SharedCareers, Status, UserCard, clock,
    mock,
};
use swofty_i18n::{tr, trf, trn};

use super::profile_edit::{country_name, flag};
use super::report::ReportTarget;
use crate::features::browser::publishers_line;
use crate::features::multiplayer::kind_name;
use crate::features::online::{Driver, TtLaps};
use crate::shell::notices::Notification;
use crate::shell::{Page, Shell};
use crate::ui::kit::{Btn, DisplayText};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;
use crate::ui::{EmptyState, back_row, badge, label};

/// The banner's height at its narrowest and widest; in between it follows the page's width.
const BANNER_MIN: f32 = 168.;
const BANNER_MAX: f32 = 220.;
const AVATAR: f32 = 104.;
const RING: f32 = 4.;
const LEFT_W: f32 = 340.;
/// The Time Trial rail beside the overview on a page this wide or wider.
const RAIL_FROM: f32 = 1700.;
const RAIL_W: f32 = 460.;
/// How many Co-op careers the overview lists before the Co-op tab takes over.
const COOP_OVERVIEW: usize = 2;
/// How many levels the overview shows before the Levels tab takes over.
const LEVELS_OVERVIEW: usize = 3;

/// The 2025 and 2026 teams a player can pick as their favourite: key, name and colour.
pub(crate) const TEAMS: &[(&str, &str, u32)] = &[
    ("alpine", "Alpine", 0x0093cc),
    ("aston_martin", "Aston Martin", 0x229971),
    ("audi", "Audi", 0xff2d00),
    ("cadillac", "Cadillac", 0xaaaadd),
    ("ferrari", "Ferrari", 0xe8002d),
    ("haas", "Haas", 0xb6babd),
    ("kick_sauber", "Kick Sauber", 0x52e252),
    ("mclaren", "McLaren", 0xff8000),
    ("mercedes", "Mercedes", 0x27f4d2),
    ("racing_bulls", "Racing Bulls", 0x6692ff),
    ("red_bull", "Red Bull Racing", 0x3671c6),
    ("williams", "Williams", 0x64c4ff),
];

/// The eight colours a profile can take, in the order the editor shows them.
pub(crate) const ACCENTS: &[&str] = &[
    "#8b7fd6", "#7ba6ff", "#4fd1b4", "#f4b942", "#ff8a3d", "#f27b6b", "#e64980", "#6bcf86",
];

/// What the Profile page holds: the profile on screen and what is on its way.
#[derive(Default)]
pub(crate) struct ProfileView {
    pub(crate) shown: Option<Profile>,
    /// The handle or id being fetched.
    pub(crate) loading: Option<String>,
    pub(crate) error: Option<String>,
    /// A friend action is on its way to the server.
    pub(crate) busy: bool,
    /// The editor opens as soon as the player's own profile is in.
    pub(crate) edit_when_loaded: bool,
    /// The Time Trial driver the page was opened on, which it shows when they have no launcher profile.
    pub(crate) driver: Option<Driver>,
    pub(crate) tab: ProfileTab,
}

/// The parts of a profile, one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ProfileTab {
    #[default]
    Overview,
    TimeTrial,
    Coop,
    Levels,
}

impl ProfileTab {
    fn label(self) -> &'static str {
        match self {
            Self::Overview => tr("Overview"),
            Self::TimeTrial => tr("Time Trial"),
            Self::Coop => tr("Co-op"),
            Self::Levels => tr("Levels"),
        }
    }
}

/// The tabs a profile has in `game`. In F1 25: Overview, Time Trial once the boards have laps (or while it loads
/// for a page opened on it), and Co-op when there are more careers than the overview lists. In Overcooked 2:
/// Overview, and Levels when there are more levels than the overview shows.
pub(crate) fn profile_tabs(
    game: GameId,
    tt: &TtLaps,
    chosen: ProfileTab,
    careers: usize,
    levels: usize,
) -> Vec<ProfileTab> {
    let mut tabs = vec![ProfileTab::Overview];
    match game {
        GameId::F1_25 => {
            let tt = match tt {
                TtLaps::Laps => true,
                TtLaps::Loading | TtLaps::Failed(_) => chosen == ProfileTab::TimeTrial,
                TtLaps::Nothing => false,
            };
            tabs.extend(tt.then_some(ProfileTab::TimeTrial));
            tabs.extend((careers > COOP_OVERVIEW).then_some(ProfileTab::Coop));
        }
        GameId::Overcooked2 => tabs.extend((levels > LEVELS_OVERVIEW).then_some(ProfileTab::Levels)),
        GameId::F1Manager24 => {}
    }
    tabs
}

/// The tab on screen: the chosen one while the profile has it, else the overview.
pub(crate) fn shown_tab(tabs: &[ProfileTab], chosen: ProfileTab) -> ProfileTab {
    if tabs.contains(&chosen) {
        chosen
    } else {
        ProfileTab::Overview
    }
}

/// The ids the signed-in player goes by on the paths to their profile: their account's, their social profile's id
/// and handle, and their Time Trial driver's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Myself {
    pub(crate) account: Option<String>,
    pub(crate) social: Option<(String, String)>,
    pub(crate) driver: Option<String>,
}

impl Myself {
    /// Whether `target`, an id or a handle, names the signed-in player.
    pub(crate) fn is(&self, target: &str) -> bool {
        let target = target.trim_start_matches('@');
        !target.is_empty()
            && (self.account.as_deref() == Some(target)
                || self.driver.as_deref() == Some(target)
                || self
                    .social
                    .as_ref()
                    .is_some_and(|(id, handle)| id == target || handle.eq_ignore_ascii_case(target)))
    }

    /// The profile to open for `target`: none, the player's own, whenever it names them.
    pub(crate) fn target(&self, target: Option<String>) -> Option<String> {
        target.filter(|t| !self.is(t))
    }

    /// The id the player's laps are under on the boards.
    pub(crate) fn driver_id(&self) -> Option<&str> {
        self.driver
            .as_deref()
            .or(self.account.as_deref())
            .or(self.social.as_ref().map(|(id, _)| id.as_str()))
    }
}

/// The id a profile's laps are under on the boards: the signed-in player's driver on their own profile, else the
/// profile's account id.
pub(crate) fn tt_id_of(profile: &Profile, me: &Myself) -> String {
    match (profile.friendship, me.driver_id()) {
        (Friendship::Me, Some(id)) => id.to_owned(),
        _ => profile.user.id.clone(),
    }
}

/// The account ids a profile's levels are uploaded under: the profile's, and on your own profile your signed-in
/// account's too.
fn uploader_ids<'a>(profile: &'a Profile, me: &'a Myself) -> Vec<&'a str> {
    let mut ids = vec![profile.user.id.as_str()];
    if profile.friendship == Friendship::Me {
        ids.extend(me.account.as_deref());
    }
    ids.retain(|id| !id.is_empty());
    ids
}

/// The levels of `online` uploaded under one of `ids`, newest first as the Levels page sorts them.
fn uploaded_by<'a>(online: &'a [Level], ids: &[&str]) -> Vec<&'a Level> {
    let mut theirs: Vec<&Level> = online
        .iter()
        .filter(|l| ids.contains(&l.uploader.id.as_str()))
        .collect();
    theirs.sort_by(|a, b| {
        b.updated.cmp(&a.updated).then_with(|| {
            a.envelope
                .name
                .to_lowercase()
                .cmp(&b.envelope.name.to_lowercase())
        })
    });
    theirs
}

/// What a player's levels add up to: how many, and their plays and stars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LevelTotals {
    levels: usize,
    plays: u64,
    stars: u64,
}

impl LevelTotals {
    fn of(levels: &[&Level]) -> Self {
        Self {
            levels: levels.len(),
            plays: levels.iter().map(|l| l.plays).sum(),
            stars: levels.iter().map(|l| l.stars).sum(),
        }
    }
}

/// The addons of `ids` the shown game's store lists, in order: a profile shows each game's addons in that game.
fn in_store(ids: &[String], listed: impl Fn(&str) -> bool) -> Vec<String> {
    ids.iter().filter(|id| listed(id)).cloned().collect()
}

/// The banner's height on a page `width` wide.
fn banner_height(width: f32) -> f32 {
    (width * 0.116).clamp(BANNER_MIN, BANNER_MAX)
}

/// What a profile's banner is drawn from: their Discord banner over their banner colour, else their accent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Banner {
    pub(crate) picture: Option<String>,
    pub(crate) colour: Option<Hsla>,
    pub(crate) accent: Hsla,
}

impl Banner {
    pub(crate) fn of(user: &UserCard, p: Palette) -> Self {
        Self {
            picture: user
                .banner_url
                .clone()
                .filter(|u| u.starts_with("https://") || u.starts_with("http://")),
            colour: hex_colour(user.banner_color.as_deref()),
            accent: accent_colour(user.accent.as_deref(), p),
        }
    }
}

/// A Co-op career's name as its card says it, "Progressive · 2012".
/// What the overview says of a player's shared careers in a game: how many they play, host, and share with how many
/// people, or that they play none yet.
pub(crate) fn shared_facts(s: &SharedCareers) -> Vec<(&'static str, String)> {
    if s.careers == 0 {
        return vec![(tr("Shared careers"), tr("None yet").to_owned())];
    }
    vec![
        (tr("Shared careers"), s.careers.to_string()),
        (tr("Hosted"), s.hosted.to_string()),
        (tr("Played with"), s.players.to_string()),
    ]
}

pub(crate) fn coop_title(career: &CoopCareer) -> String {
    match (CareerKind::of(Some(&career.kind)), career.season) {
        (Some(CareerKind::Progressive), Some(season)) => {
            trf!("Progressive \u{b7} {season}", season = season)
        }
        (Some(kind), _) => kind_name(kind).to_owned(),
        (None, _) if !career.name.is_empty() => career.name.clone(),
        (None, _) => crate::ui::format::capitalised(&career.kind.replace('_', " ")),
    }
}

/// A Co-op career's addons and last save, "7 addons · Last played 2 days ago".
pub(crate) fn coop_line(career: &CoopCareer, now: i64) -> String {
    let mut parts = Vec::new();
    if let Some(n) = career.addons {
        parts.push(trn(n, "{count} addon", "{count} addons"));
    }
    if career.last_played_at > 0 {
        let ago = crate::ui::format::ago((now - career.last_played_at / 1000) as f64);
        parts.push(trf!("Last played {ago}", ago = ago));
    }
    parts.join(" \u{b7} ")
}

/// A friendship change the Profile page and the room's player list can ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PersonAction {
    Add,
    Cancel(String),
    Accept(String),
    Decline(String),
    Remove,
    Block,
    Unblock,
}

impl PersonAction {
    /// The friendship after the server took the action.
    pub(crate) fn after(&self) -> Friendship {
        match self {
            Self::Add => Friendship::Outgoing,
            Self::Accept(_) => Friendship::Friends,
            Self::Block => Friendship::Blocked,
            Self::Cancel(_) | Self::Decline(_) | Self::Remove | Self::Unblock => Friendship::None,
        }
    }

    fn call(&self, client: &Client, user: &str) -> Result<Option<Requested>, SocialError> {
        match self {
            Self::Add => client.request(Target::Id(user)).map(Some),
            Self::Cancel(id) => client.cancel(id).map(|()| None),
            Self::Accept(id) => client.accept(id).map(|f| Some(Requested::Friend(f))),
            Self::Decline(id) => client.decline(id).map(|()| None),
            Self::Remove => client.remove(user).map(|()| None),
            Self::Block => client.block(user).map(|()| None),
            Self::Unblock => client.unblock(user).map(|()| None),
        }
    }
}

/// A `#rrggbb` colour, when it reads as one.
fn hex_colour(hex: Option<&str>) -> Option<Hsla> {
    hex.and_then(|h| h.strip_prefix('#'))
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map(|v| rgb(v).into())
}

/// A `#rrggbb` colour, or the launcher's accent when there is none or it doesn't read.
pub(crate) fn accent_colour(hex: Option<&str>, p: Palette) -> Hsla {
    hex_colour(hex).unwrap_or(p.accent)
}

pub(crate) fn team(key: &str) -> Option<(&'static str, Hsla)> {
    TEAMS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, name, colour)| (*name, rgb(*colour).into()))
}

pub(crate) fn status_colour(status: Status, p: Palette) -> Hsla {
    match status {
        Status::Online => p.success,
        Status::Away => p.warning,
        Status::Dnd => p.error,
        Status::Invisible | Status::Offline => p.text_placeholder,
    }
}

pub(crate) fn status_word(status: Status) -> &'static str {
    match status {
        Status::Online => tr("Online"),
        Status::Away => tr("Away"),
        Status::Dnd => tr("Do not disturb"),
        Status::Invisible => tr("Invisible"),
        Status::Offline => tr("Offline"),
    }
}

/// What someone is doing, as a line under their name: their activity while online, else their status.
pub(crate) fn presence_line(presence: &Presence) -> String {
    match &presence.activity {
        Some(a)
            if presence.status != Status::Offline && a.addon.as_ref().is_some_and(|x| !x.text.is_empty()) =>
        {
            a.addon.as_ref().map_or_else(String::new, |x| x.text.clone())
        }
        Some(a) if !a.text.is_empty() && presence.status != Status::Offline => a.text.clone(),
        _ => status_word(presence.status).to_owned(),
    }
}

/// A presence dot of `size` with a ring of `ring` in `chrome`, hollow for someone who shows as offline.
pub(crate) fn presence_dot(status: Status, size: f32, ring: f32, chrome: Hsla, p: Palette) -> Div {
    let colour = status_colour(status, p);
    let dot = div()
        .size(px(size))
        .rounded_full()
        .border(px(ring))
        .border_color(chrome);
    match status {
        Status::Offline | Status::Invisible => dot.bg(chrome).child(
            div()
                .size_full()
                .rounded_full()
                .border(px((size / 6.).max(1.5)))
                .border_color(colour),
        ),
        _ => dot.bg(colour),
    }
}

/// The month and year of a unix time on the computer's clock, "October 2024".
pub(crate) fn month_year(ts: i64) -> String {
    let at = clock::local(ts);
    let year = at.year;
    let name = match at.month {
        1 => tr("January"),
        2 => tr("February"),
        3 => tr("March"),
        4 => tr("April"),
        5 => tr("May"),
        6 => tr("June"),
        7 => tr("July"),
        8 => tr("August"),
        9 => tr("September"),
        10 => tr("October"),
        11 => tr("November"),
        _ => tr("December"),
    };
    format!("{name} {year}")
}

fn badge_chip(b: Badge, p: Palette) -> Option<Div> {
    let (text, colour, icon) = match b {
        Badge::Staff => (tr("Staff"), p.error, IconName::ShieldCheck),
        Badge::Supporter => (tr("Supporter"), p.tab_store, IconName::Heart),
        Badge::Creator => (tr("Addon Creator"), p.accent, IconName::Package),
        Badge::Other => return None,
    };
    Some(
        h_flex()
            .h(px(22.))
            .px(px(8.))
            .gap(px(5.))
            .items_center()
            .flex_shrink_0()
            .rounded(px(999.))
            .bg(colour.opacity(0.14))
            .border_1()
            .border_color(colour.opacity(0.35))
            .text_size(font_px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colour)
            .child(Icon::new(icon).size(px(12.)).text_color(colour))
            .child(text),
    )
}

/// The badge chips of `badges`.
pub(crate) fn badge_chips(badges: &[Badge], p: Palette) -> Vec<Div> {
    badges.iter().filter_map(|b| badge_chip(*b, p)).collect()
}

impl Shell {
    /// Opens the Profile page on `target` (a handle or id), or on the player's own profile.
    pub(crate) fn open_profile(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        self.open_profile_at(target, None, ProfileTab::Overview, cx);
    }

    /// Opens the Profile page of a driver picked on the Time Trial boards, on its Time Trial tab. Their driver id
    /// is their launcher account's id, so it is their social profile too when they have one.
    pub(crate) fn open_driver(&mut self, driver: Driver, cx: &mut Context<Self>) {
        let id = driver.id.clone();
        self.open_profile_at(Some(id), Some(driver), ProfileTab::TimeTrial, cx);
    }

    /// The ids the signed-in player goes by, none while signed out.
    pub(crate) fn myself(&self) -> Myself {
        if !self.signed_in() {
            return Myself::default();
        }
        Myself {
            account: self.account.session.as_ref().and_then(|s| s.id.clone()),
            social: self
                .social
                .data
                .me
                .as_ref()
                .map(|m| (m.user.id.clone(), m.user.handle.clone())),
            driver: self.tt_my_driver(),
        }
    }

    fn open_profile_at(
        &mut self,
        target: Option<String>,
        driver: Option<Driver>,
        tab: ProfileTab,
        cx: &mut Context<Self>,
    ) {
        let target = self.myself().target(target);
        let mine = target.is_none();
        self.social.profile_target = target.clone();
        let view = &mut self.social.profile;
        let same = view.shown.as_ref().is_some_and(|s| match &target {
            Some(t) => s.user.handle == *t || s.user.id == *t,
            None => s.friendship == Friendship::Me,
        });
        if !same {
            view.shown = None;
        }
        view.error = None;
        view.driver = driver;
        view.tab = tab;
        self.load_profile(target.unwrap_or_default(), mine, cx);
        self.open_page(Page::Profile, cx);
    }

    fn load_profile_art(&mut self, profile: &Profile, cx: &mut Context<Self>) {
        let urls = [&profile.user]
            .into_iter()
            .chain(profile.coop.iter().filter_map(|c| c.partner.as_ref()))
            .flat_map(|u| u.avatar.iter().chain(&u.banner_url))
            .cloned()
            .collect();
        crate::features::multiplayer::Multiplayer::load_faces(self, urls, cx);
    }

    fn load_profile(&mut self, key: String, mine: bool, cx: &mut Context<Self>) {
        if super::mock() {
            let now = swofty_core::catalog::now_secs();
            let found = if mine {
                Some(mock::me(now).profile)
            } else {
                mock::profile(&key, now)
            };
            if let Some(profile) = &found {
                self.load_profile_art(profile, cx);
            }
            let view = &mut self.social.profile;
            view.error = found
                .is_none()
                .then(|| tr("That player doesn't exist.").to_owned());
            view.shown = found;
            return;
        }
        let Some(client) = super::client(self) else {
            self.social.profile.error = Some(tr("Log in to see profiles.").to_owned());
            return;
        };
        self.social.profile.loading = Some(key.clone());
        cx.spawn(async move |this, cx| {
            let wanted = key.clone();
            let got = cx
                .background_executor()
                .spawn(async move {
                    if mine {
                        client.me().map(|me| me.profile)
                    } else {
                        client.user(&wanted)
                    }
                })
                .await;
            this.update(cx, |s, cx| {
                let view = &mut s.social.profile;
                if view.loading.as_deref() != Some(key.as_str()) {
                    return;
                }
                view.loading = None;
                match got {
                    Ok(profile) => {
                        view.error = None;
                        s.load_profile_art(&profile, cx);
                        s.social.profile.shown = Some(profile);
                    }
                    Err(SocialError::Unavailable) => {
                        view.error = Some(tr("Profiles aren't available on this server yet.").to_owned())
                    }
                    Err(e) if e.status() == 404 => {
                        view.error = Some(tr("That player doesn't exist.").to_owned())
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the server for a friendship change with `user`, and follows it on the profile on screen.
    pub(crate) fn person_act(&mut self, user: String, action: PersonAction, cx: &mut Context<Self>) {
        let planned = action.after();
        let who = user.clone();
        let follow = move |s: &mut Shell, answer: Option<Requested>| {
            let after = match answer {
                Some(Requested::Friend(_)) => Friendship::Friends,
                _ => planned,
            };
            if let Some(shown) = s.social.profile.shown.as_mut().filter(|p| p.user.id == who) {
                shown.friendship = after;
                shown.request_id = match answer {
                    Some(Requested::Request(r)) => Some(r.id),
                    _ => None,
                };
            }
            s.social.invites.followed(&who, after);
        };
        if super::mock() {
            let answer = (action == PersonAction::Add).then(|| {
                Requested::Request(FriendRequest {
                    id: format!("r_{user}"),
                    ..FriendRequest::default()
                })
            });
            follow(self, answer);
            cx.notify();
            return;
        }
        let Some(client) = super::client(self) else {
            return;
        };
        self.social.profile.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { action.call(&client, &user) })
                .await;
            this.update(cx, |s, cx| {
                s.social.profile.busy = false;
                match done {
                    Ok(answer) => follow(s, answer),
                    Err(e) => s.account.toasts.push(Notification::error(e.to_string())),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the player's own profile, with its editor when `edit`.
    pub(crate) fn open_own_profile(&mut self, edit: bool, cx: &mut Context<Self>) {
        self.navigation.popover = None;
        self.social.profile.edit_when_loaded = edit;
        self.open_profile_outside(None, cx);
    }

    /// Opens a profile from outside the pages (the account menu, Settings, a link), with Friends lit under it.
    pub(crate) fn open_profile_outside(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        self.open_profile(target, cx);
        self.navigation.profile_outside = true;
    }
}

/// A section's heading on the profile.
fn section_heading(title: String, p: Palette) -> Div {
    div().display_bold(28.).text_color(p.text).child(title)
}

/// The Co-op heading: the careers a friend plays with you, or on your own profile all of yours.
fn coop_heading(profile: &Profile) -> String {
    let count = profile.coop.len();
    if profile.friendship == Friendship::Me {
        trf!("Co-op careers \u{b7} {count}", count = count)
    } else {
        trf!("Co-op careers together \u{b7} {count}", count = count)
    }
}

/// The Profile page.
pub(crate) fn render(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = crate::ui::theme::palette(cx);
    let view = &shell.social.profile;
    if view.shown.is_none() && view.loading.is_none() && view.error.is_none() {
        let target = shell.social.profile_target.clone();
        let mine = target.is_none();
        shell.load_profile(target.unwrap_or_default(), mine, cx);
    }
    let own = shell
        .social
        .profile
        .shown
        .as_ref()
        .is_some_and(|s| s.friendship == Friendship::Me);
    if own && std::mem::take(&mut shell.social.profile.edit_when_loaded) {
        shell.open_profile_editor(window, cx);
    }
    match shell.games.active {
        GameId::F1_25 => {
            let me = shell.myself();
            let view = &shell.social.profile;
            let tt_id = match (&view.shown, &view.driver) {
                (Some(s), _) => Some(tt_id_of(s, &me)),
                (None, Some(d)) => Some(d.id.clone()),
                (None, None) if shell.social.profile_target.is_none() => me.driver_id().map(str::to_owned),
                (None, None) => None,
            };
            if let Some(id) = tt_id {
                shell.tt_ensure(&id, cx);
            }
        }
        GameId::Overcooked2 => shell.want_levels(cx),
        GameId::F1Manager24 => {}
    }
    let width = shell.layout.content_width - 2. * GUTTER;
    let back = shell.page_back_button(cx);
    let view = &shell.social.profile;
    let place = match (&view.shown, &view.driver) {
        (Some(s), _) => s.user.name.clone(),
        (None, Some(d)) => d.name.clone(),
        (None, None) => tr("Profile").to_owned(),
    };
    let bar = div().px(px(GUTTER)).pt(px(16.)).pb(px(12.)).child(back_row(
        back,
        [div().text_color(p.text).child(place).into_any_element()],
        p,
    ));
    let body = match (&view.shown, &view.error, &view.driver) {
        (Some(profile), _, _) => shell.profile_body(&profile.clone(), width, p, cx),
        (None, Some(_), Some(driver)) => shell.driver_body(&driver.clone(), width, p, cx),
        (None, Some(error), None) => EmptyState::new(IconName::UserX, tr("Couldn't open this profile"))
            .body(error.clone())
            .into_any_element(),
        _ => h_flex()
            .flex_1()
            .justify_center()
            .pt(px(80.))
            .child(Spinner::new().with_size(px(28.)).color(p.text_muted))
            .into_any_element(),
    };
    v_flex()
        .size_full()
        .child(bar)
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .scroll_y("profile-page")
                .pb(px(32.))
                .child(div().w_full().px(px(GUTTER)).child(body)),
        )
        .into_any_element()
}

impl Shell {
    /// A banner filling its box: the Discord banner cover-fit with a shade at the bottom, over the banner colour,
    /// else the accent as a diagonal wash; the favourite team's colour as a thin line along the bottom when `stripe`
    /// is set.
    pub(crate) fn banner_fill(&self, banner: &Banner, stripe: Option<Hsla>, p: Palette) -> Div {
        let picture = banner.picture.as_deref().and_then(|u| self.fetched_image(u));
        let base = match banner.colour {
            Some(c) => div().absolute().inset_0().bg(linear_gradient(
                160.,
                linear_color_stop(c, 0.),
                linear_color_stop(Hsla { l: c.l * 0.55, ..c }, 1.),
            )),
            None => div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(banner.accent.opacity(0.4), 0.),
                    linear_color_stop(p.background, 1.),
                ))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    135.,
                    linear_color_stop(banner.accent, 0.),
                    linear_color_stop(banner.accent.opacity(0.), 0.6),
                ))),
        };
        div()
            .relative()
            .overflow_hidden()
            .child(base)
            .children(picture.map(|image| {
                div()
                    .absolute()
                    .inset_0()
                    .child(img(image).size_full().object_fit(ObjectFit::Cover))
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(black().opacity(0.), 0.45),
                        linear_color_stop(black().opacity(0.55), 1.),
                    )))
            }))
            .children(stripe.map(|c| div().absolute().left_0().right_0().bottom_0().h(px(3.)).bg(c)))
    }

    fn profile_banner(&self, banner: &Banner, stripe: Option<Hsla>, width: f32, p: Palette) -> Div {
        self.banner_fill(banner, stripe, p)
            .h(px(banner_height(width)))
            .flex_shrink_0()
            .rounded(px(12.))
    }

    /// The Time Trial rank chip in a profile's header, which opens the Time Trial tab.
    fn rank_chip(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.tt_rank_line(id)?;
        Some(
            h_flex()
                .id("profile-tt-rank")
                .h(px(22.))
                .px(px(8.))
                .gap(px(5.))
                .items_center()
                .flex_shrink_0()
                .rounded(px(999.))
                .bg(p.accent.opacity(0.14))
                .border_1()
                .border_color(p.accent.opacity(0.35))
                .text_size(font_px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent_hover)
                .cursor_pointer()
                .hover(move |s| s.bg(p.accent.opacity(0.24)))
                .tooltip(|window, cx| Tooltip::new(tr("Time Trial global rank")).build(window, cx))
                .child(
                    Icon::new(IconName::Timer)
                        .size(px(12.))
                        .text_color(p.accent_hover),
                )
                .child(line)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.social.profile.tab = ProfileTab::TimeTrial;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The avatar in its background ring, overlapping the banner, with the presence dot.
    fn profile_avatar(&self, face: Div, presence: Option<&Presence>, p: Palette) -> Div {
        let ring = AVATAR + 2. * RING;
        div()
            .relative()
            .flex_shrink_0()
            .size(px(ring))
            .rounded_full()
            .bg(p.background)
            .p(px(RING))
            .child(face)
            .children(presence.map(|pr| {
                div().absolute().right(px(6.)).bottom(px(6.)).child(presence_dot(
                    pr.status,
                    24.,
                    RING,
                    p.background,
                    p,
                ))
            }))
    }

    /// The signed-in account's picture, the one the top bar shows.
    fn account_picture(&self) -> Option<&std::sync::Arc<Image>> {
        self.account
            .avatar
            .as_ref()
            .filter(|_| self.account.session.as_ref().is_some_and(|s| s.avatar.is_some()))
    }

    fn profile_body(&self, profile: &Profile, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let game = self.games.active;
        let f1 = game == GameId::F1_25;
        let stripe = profile
            .team
            .as_deref()
            .and_then(team)
            .map(|(_, c)| c)
            .filter(|_| matches!(game, GameId::F1_25 | GameId::F1Manager24));
        let banner = self.profile_banner(&Banner::of(&profile.user, p), stripe, width, p);
        let ring = AVATAR + 2. * RING;
        let own = profile.friendship == Friendship::Me;
        let face = match self.account_picture().filter(|_| own) {
            Some(picture) => crate::ui::face(Some(picture), &profile.user.id, &profile.user.name, AVATAR, p),
            None => self.social_face(&profile.user, AVATAR, p),
        };
        let avatar = self.profile_avatar(face, profile.user.presence.as_ref(), p);
        let tt_id = tt_id_of(profile, &self.myself());
        let activity = profile.user.presence.as_ref().map(|pr| {
            h_flex()
                .gap(px(6.))
                .items_center()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(div().size(px(8.)).rounded_full().bg(status_colour(pr.status, p)))
                .child(presence_line(pr))
        });
        let who = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .pb(px(4.))
            .child(
                h_flex().gap(px(10.)).items_baseline().child(
                    div()
                        .display(56.)
                        .text_color(p.text)
                        .truncate()
                        .child(profile.user.name.clone()),
                ),
            )
            .child(
                h_flex()
                    .gap(px(14.))
                    .flex_wrap()
                    .items_center()
                    .text_size(font_px(14.))
                    .text_color(p.text_muted)
                    .child(format!("@{}", profile.user.handle))
                    .children(activity)
                    .child(trf!(
                        "Member since {when}",
                        when = month_year(profile.member_since)
                    ))
                    .child(trn(
                        profile.stats.friends as usize,
                        "{count} friend",
                        "{count} friends",
                    )),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .flex_wrap()
                    .items_center()
                    .children(badge_chips(&profile.user.badges, p))
                    .children(f1.then(|| self.rank_chip(&tt_id, p, cx)).flatten()),
            );
        let overlap = ring * 0.45;
        let head = h_flex()
            .px(px(24.))
            .mt(px(-overlap))
            .gap(px(20.))
            .items_start()
            .child(avatar)
            .child(who.pt(px(overlap + 12.)))
            .child(self.profile_actions(profile, p, cx).pt(px(overlap + 10.)));
        let tt = self.tt_laps(&tt_id);
        let theirs = match game {
            GameId::F1_25 | GameId::F1Manager24 => Vec::new(),
            GameId::Overcooked2 => uploaded_by(&self.levels.online, &uploader_ids(profile, &self.myself())),
        };
        let tabs = profile_tabs(
            game,
            &tt,
            self.social.profile.tab,
            profile.coop.len(),
            theirs.len(),
        );
        let tab = shown_tab(&tabs, self.social.profile.tab);
        let wide = width >= RAIL_FROM;
        let content = match tab {
            ProfileTab::Overview if f1 => self.profile_overview(profile, &tt_id, &tabs, wide, p, cx),
            ProfileTab::Overview => {
                let levels = swofty_core::games::def(game).caps().levels;
                self.side_overview(profile, &theirs, levels, p, cx)
            }
            ProfileTab::TimeTrial => self.tt_full(&tt_id, p, cx),
            ProfileTab::Coop => self
                .coop_cards(profile, &profile.coop, if wide { 3 } else { 2 }, p, cx)
                .into_any_element(),
            ProfileTab::Levels => self
                .profile_levels(profile, &theirs, self.layout.content_width, false, p, cx)
                .into_any_element(),
        };
        let who = profile.user.id.clone();
        v_flex()
            .child(banner)
            .child(head.enter_nth(SharedString::from(format!("profile-head-{who}")), 1, Enter::RISE))
            .children((tabs.len() > 1).then(|| {
                div().child(self.profile_tab_bar(&tabs, tab, p, cx)).enter_nth(
                    SharedString::from(format!("profile-tabs-{who}")),
                    2,
                    Enter::RISE,
                )
            }))
            .child(
                div()
                    .mt(px(if tabs.len() > 1 { 20. } else { 24. }))
                    .child(content)
                    .enter_nth(
                        SharedString::from(format!("profile-content-{who}-{}", tab.label())),
                        3,
                        Enter::RISE,
                    ),
            )
            .into_any_element()
    }

    /// The page of a Time Trial driver with no launcher profile to show: their board name and picture, and their
    /// laps.
    fn driver_body(&self, driver: &Driver, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let f1 = self.games.active == GameId::F1_25;
        let banner = Banner {
            picture: None,
            colour: None,
            accent: crate::ui::face_color(&driver.id, p),
        };
        let ring = AVATAR + 2. * RING;
        let hint = if self.signed_in() {
            tr("Time Trial driver")
        } else {
            tr("Log in to add friends and see their full profile.")
        };
        let who = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .pb(px(4.))
            .child(
                div()
                    .text_size(font_px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .truncate()
                    .child(driver.name.clone()),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .flex_wrap()
                    .items_center()
                    .children(f1.then(|| self.rank_chip(&driver.id, p, cx)).flatten())
                    .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(hint)),
            );
        v_flex()
            .child(self.profile_banner(&banner, None, width, p))
            .child(
                h_flex()
                    .px(px(24.))
                    .mt(px(-ring * 0.45))
                    .gap(px(20.))
                    .items_start()
                    .child(self.profile_avatar(self.tt_driver_face(driver, AVATAR, p), None, p))
                    .child(who.pt(px(ring * 0.45 + 12.))),
            )
            .when(f1, |d| {
                d.child(div().mt(px(24.)).child(self.tt_full(&driver.id, p, cx)))
            })
            .into_any_element()
    }

    fn profile_tab_bar(
        &self,
        tabs: &[ProfileTab],
        shown: ProfileTab,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .mt(px(18.))
            .h(px(44.))
            .gap(px(28.))
            .border_b_1()
            .border_color(p.border_variant)
            .children(tabs.iter().map(|&tab| {
                crate::ui::kit::tab(
                    SharedString::from(format!("profile-tab-{tab:?}")),
                    tab.label(),
                    None,
                    tab == shown,
                    p.accent_hover,
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.social.profile.tab = tab;
                    cx.notify();
                }))
            }))
    }

    /// The overview: who they are on the left, then their Time Trial, Co-op careers and showcase; on a wide page
    /// the Time Trial card is a rail on the right.
    fn profile_overview(
        &self,
        profile: &Profile,
        tt_id: &str,
        tabs: &[ProfileTab],
        wide: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tt = self.tt_summary(
            tt_id,
            |this, cx| {
                this.social.profile.tab = ProfileTab::TimeTrial;
                cx.notify();
            },
            p,
            cx,
        );
        let coop = (!profile.coop.is_empty()).then(|| {
            let shown = &profile.coop[..profile.coop.len().min(COOP_OVERVIEW)];
            let more = tabs.contains(&ProfileTab::Coop);
            v_flex()
                .gap(px(12.))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .child(section_heading(coop_heading(profile), p))
                        .child(div().flex_1())
                        .when(more, |d| {
                            d.child(
                                h_flex()
                                    .id("profile-coop-all")
                                    .gap(px(4.))
                                    .items_center()
                                    .text_size(font_px(13.))
                                    .text_color(p.accent_hover)
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(p.text))
                                    .child(trf!("All {count} careers", count = profile.coop.len()))
                                    .child(Icon::new(IconName::ChevronRight).size(px(14.)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.social.profile.tab = ProfileTab::Coop;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .child(self.coop_grid(profile, shown, 2, p, cx))
        });
        let column = || v_flex().flex_1().min_w_0().gap(px(24.));
        let showcase = self.profile_showcase(profile, p, cx);
        let intro = self.profile_intro(profile, p, cx);
        let row = h_flex()
            .gap(px(24.))
            .items_start()
            .child(self.profile_facts(profile, None, p));
        match tt {
            Some(tt) if wide => row
                .child(column().children(intro).children(coop).child(showcase))
                .child(div().w(px(RAIL_W)).flex_shrink_0().child(tt)),
            tt => row.child(
                column()
                    .children(intro)
                    .children(tt)
                    .children(coop)
                    .child(showcase),
            ),
        }
        .into_any_element()
    }

    /// The overview in a game other than F1 25: who they are on the left, then the game's addons they show off. In
    /// a game with custom levels (`levels`, Overcooked 2) the left adds what their levels add up to, and their
    /// newest levels come before the addons.
    fn side_overview(
        &self,
        profile: &Profile,
        theirs: &[&Level],
        levels: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let column = self.layout.content_width - LEFT_W - 24.;
        h_flex()
            .gap(px(24.))
            .items_start()
            .child(self.profile_facts(profile, levels.then(|| LevelTotals::of(theirs)), p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(24.))
                    .when(levels, |d| {
                        d.child(self.profile_levels(profile, theirs, column, true, p, cx))
                    })
                    .child(self.profile_showcase(profile, p, cx)),
            )
            .into_any_element()
    }

    /// The levels a profile's player uploaded under their heading, or what is said when there are none. The
    /// overview shows the newest few, with a link to the Levels tab when there are more.
    fn profile_levels(
        &self,
        profile: &Profile,
        theirs: &[&Level],
        width: f32,
        overview: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let count = theirs.len();
        let most = if overview { LEVELS_OVERVIEW } else { count };
        let title = match count {
            0 => tr("Levels").to_owned(),
            n => trf!("Levels \u{b7} {count}", count = n),
        };
        let heading = h_flex()
            .gap(px(10.))
            .items_center()
            .child(section_heading(title, p))
            .child(div().flex_1())
            .when(count > most, |d| {
                d.child(
                    h_flex()
                        .id("profile-levels-all")
                        .gap(px(4.))
                        .items_center()
                        .text_size(font_px(13.))
                        .text_color(p.accent_hover)
                        .cursor_pointer()
                        .hover(move |s| s.text_color(p.text))
                        .child(trf!("All {count} levels", count = count))
                        .child(Icon::new(IconName::ChevronRight).size(px(14.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.social.profile.tab = ProfileTab::Levels;
                            cx.notify();
                        })),
                )
            });
        let quiet = |text: &str| {
            div()
                .text_size(font_px(14.))
                .text_color(p.text_placeholder)
                .child(text.to_owned())
        };
        let listing = &self.levels;
        let body = if count > 0 {
            let shown: Vec<String> = theirs.iter().take(most).map(|l| l.id().to_owned()).collect();
            let columns = if overview { LEVELS_OVERVIEW } else { usize::MAX };
            let rows = self.level_rows(&shown, width, columns, p, cx);
            v_flex().gap(px(14.)).children(rows)
        } else if listing.online.is_empty() && listing.fetching {
            v_flex().child(quiet(tr("Checking the levels server…")))
        } else if listing.online.is_empty() && listing.trouble.is_some() {
            v_flex().child(quiet(tr("Couldn't reach the levels server.")))
        } else if profile.friendship == Friendship::Me {
            v_flex().child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(quiet(tr("Levels you upload show here")))
                    .child(
                        Button::new("profile-levels-open")
                            .outline()
                            .small()
                            .icon(IconName::ChefHat)
                            .label(tr("Open Levels"))
                            .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Levels, cx))),
                    ),
            )
        } else {
            v_flex().child(quiet(tr("No levels yet")))
        };
        v_flex().gap(px(12.)).child(heading).child(body)
    }

    /// Every Co-op career of the profile, under its heading: the Co-op tab.
    fn coop_cards(
        &self,
        profile: &Profile,
        careers: &[CoopCareer],
        cols: u16,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        v_flex()
            .gap(px(12.))
            .child(section_heading(coop_heading(profile), p))
            .child(self.coop_grid(profile, careers, cols, p, cx))
    }

    fn coop_grid(
        &self,
        profile: &Profile,
        careers: &[CoopCareer],
        cols: u16,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let now = swofty_core::catalog::now_secs();
        div()
            .w_full()
            .grid()
            .grid_cols(cols)
            .gap(px(12.))
            .children(careers.iter().map(|c| self.coop_card(profile, c, now, p, cx)))
    }

    fn coop_card(
        &self,
        profile: &Profile,
        career: &CoopCareer,
        now: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = career.career_id.clone();
        let partner = career.partner.as_ref().map(|u| {
            let id = u.id.clone();
            h_flex()
                .id(SharedString::from(format!("coop-partner-{}", career.career_id)))
                .gap(px(6.))
                .items_center()
                .min_w_0()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .cursor_pointer()
                .hover(move |s| s.text_color(p.text))
                .child(tr("With"))
                .child(self.social_face(u, 20., p))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(u.name.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_profile(Some(id.clone()), cx)))
        });
        let own = profile.friendship == Friendship::Me;
        h_flex()
            .min_w_0()
            .p(px(16.))
            .gap(px(14.))
            .items_center()
            .rounded(px(12.))
            .bg(p.surface)
            .child(badge(IconName::Trophy, 40., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().display_bold(24.).truncate().child(coop_title(career)))
                    .children(partner)
                    .when(career.partner.is_none() && !own, |d| {
                        d.child(
                            div()
                                .text_size(font_px(13.))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(trf!("With you and {name}", name = profile.user.name.clone())),
                        )
                    })
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(coop_line(career, now)),
                    ),
            )
            .child(
                Btn::new(
                    SharedString::from(format!("coop-continue-{}", career.career_id)),
                    tr("Continue in Co-op"),
                    p,
                )
                .go()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| this.open_coop_career(open.clone(), cx))),
            )
            .into_any_element()
    }

    fn profile_actions(&self, profile: &Profile, p: Palette, cx: &mut Context<Self>) -> Div {
        let user = profile.user.id.clone();
        let busy = self.social.profile.busy;
        let act = |action: PersonAction, user: String| {
            move |this: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
                this.person_act(user.clone(), action.clone(), cx);
            }
        };
        let row = h_flex().gap(px(8.)).flex_shrink_0();
        let request = profile.request_id.clone().unwrap_or_default();
        let row = match profile.friendship {
            Friendship::Me => {
                return row.child(
                    Btn::new("profile-edit", tr("Edit profile"), p)
                        .icon(IconName::Pencil)
                        .on_click(cx.listener(|this, _, window, cx| this.open_profile_editor(window, cx))),
                );
            }
            Friendship::Friends => row.child({
                let to = user.clone();
                Btn::new("profile-message", tr("Message"), p)
                    .go()
                    .icon(IconName::MessageCircle)
                    .on_click(cx.listener(move |this, _, _, cx| super::Social::open_chat(this, &to, cx)))
            }),
            Friendship::Incoming => row
                .child(
                    Btn::new("profile-accept", tr("Accept"), p)
                        .go()
                        .icon(IconName::UserCheck)
                        .disabled(busy)
                        .on_click(cx.listener(act(PersonAction::Accept(request.clone()), user.clone()))),
                )
                .child(
                    Btn::new("profile-decline", tr("Decline"), p)
                        .disabled(busy)
                        .on_click(cx.listener(act(PersonAction::Decline(request.clone()), user.clone()))),
                ),
            Friendship::Outgoing => row.child(
                Btn::new("profile-requested", tr("Requested"), p)
                    .icon(IconName::Check)
                    .tooltip(tr("Click to cancel the request"))
                    .disabled(busy)
                    .on_click(cx.listener(act(PersonAction::Cancel(request.clone()), user.clone()))),
            ),
            Friendship::None => row.child(
                Btn::new("profile-add", tr("Add friend"), p)
                    .go()
                    .icon(IconName::UserPlus)
                    .disabled(busy)
                    .on_click(cx.listener(act(PersonAction::Add, user.clone()))),
            ),
            Friendship::Blocked => row.child(
                Btn::new("profile-unblock", tr("Unblock"), p)
                    .disabled(busy)
                    .on_click(cx.listener(act(PersonAction::Unblock, user.clone()))),
            ),
        };
        let shell = cx.entity().downgrade();
        let friends = profile.friendship == Friendship::Friends;
        let blocked = profile.friendship == Friendship::Blocked;
        let name = profile.user.name.clone();
        let _ = p;
        row.child(
            Button::new("profile-more")
                .outline()
                .icon(IconName::Ellipsis)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let (remove, block, report) = (shell.clone(), shell.clone(), shell.clone());
                    let (u1, u2, u3, name) = (user.clone(), user.clone(), user.clone(), name.clone());
                    menu.when(friends, |m| {
                        m.item(
                            PopupMenuItem::new(tr("Remove friend"))
                                .icon(IconName::UserMinus)
                                .on_click(move |_, _, cx| {
                                    remove
                                        .update(cx, |s, cx| {
                                            s.person_act(u1.clone(), PersonAction::Remove, cx)
                                        })
                                        .ok();
                                }),
                        )
                    })
                    .when(!blocked, |m| {
                        m.item(PopupMenuItem::new(tr("Block")).icon(IconName::Ban).on_click(
                            move |_, _, cx| {
                                block
                                    .update(cx, |s, cx| s.person_act(u2.clone(), PersonAction::Block, cx))
                                    .ok();
                            },
                        ))
                    })
                    .item(
                        PopupMenuItem::new(tr("Report")).icon(IconName::Flag).on_click(
                            move |_, window, cx| {
                                let target = ReportTarget::user(&u3, &name);
                                report
                                    .update(cx, |s, cx| s.open_report(target.clone(), window, cx))
                                    .ok();
                            },
                        ),
                    )
                }),
        )
    }

    /// On your own profile, a card for each thing it doesn't say yet; each opens the editor.
    fn profile_intro(&self, profile: &Profile, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if profile.friendship != Friendship::Me {
            return None;
        }
        let f1 = matches!(self.games.active, GameId::F1_25 | GameId::F1Manager24);
        let cards: Vec<(&'static str, IconName, &'static str, &'static str)> = [
            (profile.bio.trim().is_empty()).then_some((
                "intro-about",
                IconName::Pencil,
                tr("Write an About line"),
                tr("Say who you are"),
            )),
            (f1 && profile.team.is_none()).then_some((
                "intro-team",
                IconName::Flag,
                tr("Pick your favourite team"),
                tr("Shown on your profile"),
            )),
            profile.country.is_none().then_some((
                "intro-country",
                IconName::Globe,
                tr("Add your country"),
                tr("Shown as a flag"),
            )),
        ]
        .into_iter()
        .flatten()
        .collect();
        if cards.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .gap(px(12.))
                .child(section_heading(tr("Introduce yourself").to_owned(), p))
                .child(
                    h_flex()
                        .gap(px(12.))
                        .children(cards.into_iter().map(|(id, icon, title, sub)| {
                            h_flex()
                                .id(id)
                                .flex_1()
                                .min_w_0()
                                .gap(px(12.))
                                .items_center()
                                .px(px(16.))
                                .py(px(14.))
                                .rounded(px(12.))
                                .bg(p.selected)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.hover))
                                .child(Icon::new(icon).size(px(20.)).text_color(p.accent_hover))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(title))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(font_px(13.))
                                                .text_color(p.text_muted)
                                                .child(sub),
                                        ),
                                )
                                .child(
                                    Icon::new(IconName::ChevronRight)
                                        .size(px(16.))
                                        .text_color(p.text_placeholder),
                                )
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_profile_editor(window, cx)),
                                )
                        })),
                ),
        )
    }

    /// Who they are: about, country, member since and friends; in F1 25 their favourite team, and in a game with
    /// levels what their `levels` add up to.
    fn profile_facts(&self, profile: &Profile, levels: Option<LevelTotals>, p: Palette) -> Div {
        let block = |title: &str, value: AnyElement| {
            v_flex()
                .gap(px(6.))
                .child(label(title.to_uppercase(), p))
                .child(value)
        };
        let text = |s: String, muted: bool| {
            div()
                .text_size(font_px(14.))
                .line_height(line_px(20.))
                .text_color(if muted { p.text_placeholder } else { p.text })
                .child(s)
                .into_any_element()
        };
        let about = if profile.bio.trim().is_empty() {
            text(tr("Nothing here yet.").to_owned(), true)
        } else {
            text(profile.bio.clone(), false)
        };
        let team = levels
            .is_none()
            .then(|| match profile.team.as_deref().and_then(team) {
                Some((name, colour)) => h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().w(px(6.)).h(px(18.)).rounded(px(2.)).bg(colour))
                    .child(div().text_size(font_px(14.)).child(name))
                    .into_any_element(),
                None => text(tr("Not picked").to_owned(), true),
            });
        let shared = profile
            .multiplayer
            .get(GameId::F1Manager24.id())
            .filter(|_| self.games.active == GameId::F1Manager24)
            .map(|s| {
                let none = s.careers == 0;
                h_flex().gap(px(24.)).children(
                    shared_facts(s)
                        .into_iter()
                        .map(|(title, value)| block(title, text(value, none))),
                )
            });
        let made = levels.map(|t| {
            h_flex()
                .gap(px(24.))
                .child(block(tr("Levels"), text(t.levels.to_string(), false)))
                .child(block(
                    tr("Plays"),
                    text(crate::ui::format::compact(t.plays), false),
                ))
                .child(block(
                    tr("Stars"),
                    text(crate::ui::format::compact(t.stars), false),
                ))
        });
        let country = match profile.country.as_deref() {
            Some(code) => h_flex()
                .gap(px(8.))
                .items_center()
                .child(div().text_size(font_px(16.)).child(flag(code)))
                .child(div().text_size(font_px(14.)).child(country_name(code).to_owned()))
                .into_any_element(),
            None => text(tr("Not picked").to_owned(), true),
        };
        let mutual = (profile.friendship != Friendship::Me).then(|| {
            let shown = profile.mutual.min(3) as usize;
            let value = if profile.mutual == 0 {
                text(tr("None yet").to_owned(), true)
            } else {
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(h_flex().children((0..shown).map(|i| {
                        div()
                            .size(px(24.))
                            .rounded_full()
                            .when(i > 0, |d| d.ml(px(-8.)))
                            .border_2()
                            .border_color(p.surface)
                            .bg(crate::ui::face_color(&format!("mutual-{i}"), p).opacity(0.7))
                    })))
                    .child(div().text_size(font_px(14.)).child(trn(
                        profile.mutual,
                        "{count} mutual friend",
                        "{count} mutual friends",
                    )))
                    .into_any_element()
            };
            block(tr("Mutual friends"), value)
        });
        v_flex()
            .w(px(LEFT_W))
            .flex_shrink_0()
            .p(px(18.))
            .gap(px(18.))
            .rounded(px(12.))
            .bg(p.surface)
            .child(block(tr("About"), about))
            .children(team.map(|t| block(tr("Favourite team"), t)))
            .child(block(tr("Country"), country))
            .child(
                h_flex()
                    .gap(px(24.))
                    .child(block(
                        tr("Member since"),
                        text(month_year(profile.member_since), false),
                    ))
                    .child(block(
                        tr("Friends"),
                        text(profile.stats.friends.to_string(), false),
                    )),
            )
            .children(made)
            .children(shared)
            .children(mutual)
    }

    /// The addons they show off and the ones they published, those the shown game's catalog has, and how many addon
    /// comments they left. Someone else's empty showcase is left out; your own says how to fill it.
    fn profile_showcase(&self, profile: &Profile, p: Palette, cx: &mut Context<Self>) -> Div {
        let heading = |title: String| section_heading(title, p);
        let listed = |ids: &[String]| in_store(ids, |id| self.browser.has(id));
        let showcase = listed(&profile.showcase);
        let published = listed(&profile.published);
        let own = profile.friendship == Friendship::Me;
        let cards = |ids: &[String], key: &'static str, cx: &mut Context<Self>| {
            div()
                .w_full()
                .grid()
                .grid_cols(2)
                .gap(px(12.))
                .children(ids.iter().filter_map(|id| self.showcase_card(id, key, p, cx)))
        };
        let mut sections: Vec<Div> = Vec::new();
        if !showcase.is_empty() {
            sections.push(
                v_flex()
                    .gap(px(14.))
                    .child(heading(tr("Showcase").to_owned()))
                    .child(cards(&showcase, "showcase", cx)),
            );
        } else if own {
            sections.push(
                v_flex()
                    .gap(px(14.))
                    .child(heading(tr("Showcase").to_owned()))
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .text_color(p.text_placeholder)
                            .child(tr("Pick up to four addons to show here in Edit profile.")),
                    ),
            );
        }
        if !published.is_empty() {
            sections.push(
                v_flex()
                    .gap(px(14.))
                    .child(heading(trf!(
                        "Published addons · {count}",
                        count = published.len()
                    )))
                    .child(cards(&published, "published", cx)),
            );
        }
        v_flex().flex_1().min_w_0().gap(px(36.)).children(sections).child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(
                    Icon::new(IconName::MessageSquare)
                        .size(px(14.))
                        .text_color(p.text_placeholder),
                )
                .child(match profile.stats.comments {
                    0 => tr("No addon comments yet").to_owned(),
                    n => trn(n, "{count} addon comment", "{count} addon comments"),
                }),
        )
    }

    /// An addon's card on a profile, from its catalog entry; none for an addon the catalog doesn't list.
    fn showcase_card(
        &self,
        id: &str,
        key: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let addon = self.browser.find(id)?;
        let name = addon.name.clone();
        let author = if addon.shared() {
            let names: Vec<&str> = addon.everyone().iter().map(|p| p.name.as_str()).collect();
            Some(publishers_line(&names))
        } else {
            Some(addon.author_name())
                .filter(|a| !a.is_empty())
                .map(|a| trf!("by {author}", author = a))
        };
        let summary = addon.summary.clone();
        let downloads = addon.downloads;
        let icon = self
            .catalog_icon_of(id, 44., p)
            .unwrap_or_else(|| badge(IconName::Package, 44., p));
        let open = id.to_owned();
        Some(
            v_flex()
                .id(SharedString::from(format!("profile-{key}-{id}")))
                .w_full()
                .min_w_0()
                .p(px(14.))
                .gap(px(10.))
                .rounded(px(12.))
                .bg(p.surface)
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .on_click(cx.listener(move |this, _, _, cx| this.discover_addon(&open, cx)))
                .child(
                    h_flex().gap(px(12.)).items_center().child(icon).child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(name),
                            )
                            .children(author.map(|a| {
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(a)
                            })),
                    ),
                )
                .when(!summary.trim().is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(font_px(12.))
                            .line_height(line_px(17.))
                            .text_color(p.text_muted)
                            .text_ellipsis()
                            .line_clamp(2)
                            .child(summary),
                    )
                })
                .child(
                    h_flex()
                        .gap(px(4.))
                        .text_size(font_px(11.))
                        .text_color(p.text_placeholder)
                        .child(Icon::new(IconName::Download).size(px(11.)))
                        .child(crate::ui::format::compact(downloads)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn month_year_reads_a_unix_time() {
        assert_eq!(month_year(1_729_000_000), "October 2024");
        assert_eq!(month_year(1_000_000), "January 1970");
        assert_eq!(month_year(1_765_500_000), "December 2025");
        assert_eq!(month_year(951_782_400), "February 2000");
    }

    #[test]
    fn the_overview_counts_shared_careers_or_says_there_are_none() {
        let none = SharedCareers::default();
        assert_eq!(shared_facts(&none), [("Shared careers", "None yet".to_owned())]);
        let some = SharedCareers {
            careers: 2,
            hosted: 1,
            players: 3,
            last_played_at: Some(1),
        };
        assert_eq!(
            shared_facts(&some),
            [
                ("Shared careers", "2".to_owned()),
                ("Hosted", "1".to_owned()),
                ("Played with", "3".to_owned()),
            ]
        );
    }

    #[test]
    fn accents_parse_and_fall_back() {
        let p = crate::ui::theme::Palette::dark();
        assert_eq!(accent_colour(Some("#f27b6b"), p), rgb(0xf27b6b).into());
        assert_eq!(accent_colour(Some("red"), p), p.accent);
        assert_eq!(accent_colour(None, p), p.accent);
    }

    #[test]
    fn friend_actions_land_on_the_right_friendship() {
        assert_eq!(PersonAction::Add.after(), Friendship::Outgoing);
        assert_eq!(PersonAction::Accept("r".into()).after(), Friendship::Friends);
        assert_eq!(PersonAction::Block.after(), Friendship::Blocked);
        assert_eq!(PersonAction::Cancel("r".into()).after(), Friendship::None);
        assert_eq!(PersonAction::Remove.after(), Friendship::None);
    }

    #[test]
    fn every_team_has_a_name_and_colour() {
        assert_eq!(TEAMS.len(), 12);
        assert_eq!(team("audi").map(|t| t.0), Some("Audi"));
        assert_eq!(team("cadillac").map(|t| t.0), Some("Cadillac"));
        assert_eq!(team("mclaren").map(|t| t.0), Some("McLaren"));
        assert!(team("lotus").is_none());
    }

    fn career(kind: &str, season: Option<u32>) -> CoopCareer {
        CoopCareer {
            career_id: "1".into(),
            kind: kind.into(),
            season,
            ..CoopCareer::default()
        }
    }

    #[test]
    fn every_path_to_your_own_profile_gives_the_same_page() {
        let account = "873815509097918504";
        let me = Myself {
            account: Some(account.into()),
            social: Some((mock::ME.into(), "swofty".into())),
            driver: None,
        };
        let own = Profile {
            user: UserCard {
                id: mock::ME.into(),
                handle: "swofty".into(),
                ..UserCard::default()
            },
            friendship: Friendship::Me,
            coop: vec![career("progressive", Some(2012)); 3],
            ..Profile::default()
        };
        let menu = me.target(None);
        let tt_id = tt_id_of(&own, &me);
        let menu_tabs = profile_tabs(
            GameId::F1_25,
            &TtLaps::Laps,
            ProfileTab::Overview,
            own.coop.len(),
            0,
        );
        for path in [account, mock::ME, "swofty", "@Swofty"] {
            assert_eq!(me.target(Some(path.into())), menu, "{path}");
            let board_tabs = profile_tabs(
                GameId::F1_25,
                &TtLaps::Laps,
                ProfileTab::TimeTrial,
                own.coop.len(),
                0,
            );
            assert_eq!(board_tabs, menu_tabs, "{path}");
        }
        assert_eq!(
            menu_tabs,
            [ProfileTab::Overview, ProfileTab::TimeTrial, ProfileTab::Coop]
        );
        let oc2_menu = profile_tabs(GameId::Overcooked2, &TtLaps::Laps, ProfileTab::Overview, 3, 5);
        let oc2_board = profile_tabs(GameId::Overcooked2, &TtLaps::Laps, ProfileTab::TimeTrial, 3, 5);
        assert_eq!(oc2_menu, oc2_board);
        assert_eq!(oc2_menu, [ProfileTab::Overview, ProfileTab::Levels]);
        assert_eq!(tt_id, account);
        let boards = Myself {
            driver: Some("2137".into()),
            ..me.clone()
        };
        assert_eq!(tt_id_of(&own, &boards), "2137");
        assert!(boards.is("2137"));
        assert_eq!(me.target(Some(mock::JORDI.into())).as_deref(), Some(mock::JORDI));
        assert!(!Myself::default().is(mock::ME));
        let friend = Profile {
            user: UserCard {
                id: mock::JORDI.into(),
                ..UserCard::default()
            },
            friendship: Friendship::Friends,
            ..Profile::default()
        };
        assert_eq!(tt_id_of(&friend, &me), mock::JORDI);
    }

    fn level(id: &str, name: &str, uploader: &str, plays: u64, stars: u64, updated: &str) -> Level {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "uploader": {"id": uploader, "name": "chef"},
            "plays": plays,
            "stars": stars,
            "updated": updated,
        }))
        .expect("a level")
    }

    #[test]
    fn tabs_follow_the_game_shown() {
        use ProfileTab::*;
        let f1 =
            |tt: &TtLaps, chosen, careers, levels| profile_tabs(GameId::F1_25, tt, chosen, careers, levels);
        let oc2 = |tt: &TtLaps, chosen, careers, levels| {
            profile_tabs(GameId::Overcooked2, tt, chosen, careers, levels)
        };
        assert_eq!(f1(&TtLaps::Laps, Overview, 3, 9), [Overview, TimeTrial, Coop]);
        assert_eq!(oc2(&TtLaps::Laps, TimeTrial, 3, 0), [Overview]);
        assert_eq!(oc2(&TtLaps::Nothing, Overview, 0, LEVELS_OVERVIEW), [Overview]);
        assert_eq!(
            oc2(&TtLaps::Nothing, Overview, 0, LEVELS_OVERVIEW + 1),
            [Overview, Levels]
        );
        let switched = oc2(&TtLaps::Laps, TimeTrial, 3, 5);
        assert_eq!(shown_tab(&switched, TimeTrial), Overview);
        assert_eq!(shown_tab(&switched, Coop), Overview);
        assert_eq!(shown_tab(&switched, Levels), Levels);
        let back = f1(&TtLaps::Laps, Levels, 3, 5);
        assert_eq!(shown_tab(&back, Levels), Overview);
        assert_eq!(shown_tab(&back, TimeTrial), TimeTrial);
    }

    #[test]
    fn a_profile_shows_the_levels_its_player_uploaded_newest_first_and_what_they_add_up_to() {
        let online = vec![
            level(
                "aaaaaaaaaaaa",
                "Rush Hour",
                mock::JORDI,
                40,
                3,
                "2026-11-29T01:00:00Z",
            ),
            level("bbbbbbbbbbbb", "Hatch", mock::ME, 9, 1, "2026-11-30T01:00:00Z"),
            level("cccccccccccc", "Draft", mock::JORDI, 2, 0, "2026-12-02T01:00:00Z"),
            level("dddddddddddd", "Another", "", 100, 50, "2026-12-03T01:00:00Z"),
        ];
        let ids = |levels: &[&Level]| levels.iter().map(|l| l.id().to_owned()).collect::<Vec<_>>();
        let jordi = uploaded_by(&online, &[mock::JORDI]);
        assert_eq!(ids(&jordi), ["cccccccccccc", "aaaaaaaaaaaa"]);
        assert_eq!(
            LevelTotals::of(&jordi),
            LevelTotals {
                levels: 2,
                plays: 42,
                stars: 3
            }
        );
        assert_eq!(LevelTotals::of(&[]), LevelTotals::default());
        assert!(uploaded_by(&online, &[mock::STRANGER]).is_empty());
        let account = "873815509097918504";
        let me = Myself {
            account: Some(account.into()),
            social: Some((mock::ME.into(), "swofty".into())),
            driver: None,
        };
        let own = Profile {
            user: UserCard {
                id: mock::ME.into(),
                ..UserCard::default()
            },
            friendship: Friendship::Me,
            ..Profile::default()
        };
        assert_eq!(uploader_ids(&own, &me), [mock::ME, account]);
        let friend = Profile {
            user: UserCard {
                id: mock::JORDI.into(),
                ..UserCard::default()
            },
            friendship: Friendship::Friends,
            ..Profile::default()
        };
        assert_eq!(uploader_ids(&friend, &me), [mock::JORDI]);
        assert_eq!(uploader_ids(&Profile::default(), &me), Vec::<&str>::new());
        let both = [
            level(
                "eeeeeeeeeeee",
                "Old account",
                account,
                5,
                0,
                "2026-12-01T00:00:00Z",
            ),
            online[1].clone(),
        ];
        let mine = uploaded_by(&both, &uploader_ids(&own, &me));
        assert_eq!(ids(&mine), ["eeeeeeeeeeee", "bbbbbbbbbbbb"]);
    }

    #[test]
    fn showcase_and_published_addons_show_in_their_own_game() {
        let f1 = ["swofty.f1-1990", "swofty.career-editor"];
        let oc2 = ["swofty.hello-kitchen", "swofty.sky-works"];
        let showcase: Vec<String> = ["swofty.f1-1990", "swofty.hello-kitchen", "swofty.career-editor"]
            .map(String::from)
            .to_vec();
        let published = vec!["swofty.sky-works".to_owned()];
        let in_f1 = |ids: &[String]| in_store(ids, |id| f1.contains(&id));
        let in_oc2 = |ids: &[String]| in_store(ids, |id| oc2.contains(&id));
        assert_eq!(in_f1(&showcase), ["swofty.f1-1990", "swofty.career-editor"]);
        assert_eq!(in_oc2(&showcase), ["swofty.hello-kitchen"]);
        assert!(in_f1(&published).is_empty());
        assert_eq!(in_oc2(&published), ["swofty.sky-works"]);
    }

    #[test]
    fn the_banner_grows_with_the_page_between_its_limits() {
        assert_eq!(banner_height(1000.), BANNER_MIN);
        assert!((200. ..=BANNER_MAX).contains(&banner_height(1852.)));
        assert_eq!(banner_height(4000.), BANNER_MAX);
    }

    #[test]
    fn tabs_follow_what_the_profile_has() {
        use ProfileTab::*;
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Nothing, Overview, 0, 0),
            [Overview]
        );
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Laps, Overview, 2, 0),
            [Overview, TimeTrial]
        );
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Laps, Overview, 3, 0),
            [Overview, TimeTrial, Coop]
        );
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Loading, Overview, 0, 0),
            [Overview]
        );
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Loading, TimeTrial, 0, 0),
            [Overview, TimeTrial]
        );
        let down = TtLaps::Failed("offline".into());
        assert_eq!(
            profile_tabs(GameId::F1_25, &down, TimeTrial, 0, 0),
            [Overview, TimeTrial]
        );
        assert_eq!(
            profile_tabs(GameId::F1_25, &TtLaps::Nothing, TimeTrial, 0, 0),
            [Overview]
        );
        assert_eq!(shown_tab(&[Overview], TimeTrial), Overview);
        assert_eq!(shown_tab(&[Overview, Coop], Coop), Coop);
    }

    #[test]
    fn a_banner_takes_the_picture_then_the_colour_then_the_accent() {
        let p = crate::ui::theme::Palette::dark();
        let mut user = UserCard {
            accent: Some("#4fd1b4".into()),
            banner_url: Some("https://cdn.discordapp.com/banners/1/a.gif".into()),
            banner_color: Some("#123456".into()),
            ..UserCard::default()
        };
        let banner = Banner::of(&user, p);
        assert!(banner.picture.is_some());
        assert_eq!(banner.colour, Some(rgb(0x123456).into()));
        user.banner_url = Some("file:///etc/passwd".into());
        user.banner_color = Some("blue".into());
        let banner = Banner::of(&user, p);
        assert_eq!((banner.picture, banner.colour), (None, None));
        assert_eq!(banner.accent, rgb(0x4fd1b4).into());
    }

    #[test]
    fn coop_cards_name_the_kind_and_the_last_save() {
        assert_eq!(
            coop_title(&career("progressive", Some(2012))),
            "Progressive \u{b7} 2012"
        );
        assert_eq!(coop_title(&career("progressive", None)), "Progressive");
        assert_eq!(coop_title(&career("f1_2026", Some(2026))), "F1 2026");
        assert_eq!(coop_title(&career("standard_2025", Some(2025))), "Standard 2025");
        let later = CoopCareer {
            name: "Legends".into(),
            ..career("legends", None)
        };
        assert_eq!(coop_title(&later), "Legends");
        let now = 1_765_500_000;
        let played = CoopCareer {
            addons: Some(7),
            last_played_at: (now - 2 * 86_400) * 1000,
            ..career("progressive", Some(2012))
        };
        assert_eq!(coop_line(&played, now), "7 addons \u{b7} Last played 2 days ago");
        assert_eq!(coop_line(&career("f1_2026", None), now), "");
    }

    #[test]
    fn the_coop_heading_says_together_on_a_friend() {
        let mut profile = Profile {
            coop: vec![career("f1_2026", None)],
            friendship: Friendship::Friends,
            ..Profile::default()
        };
        assert_eq!(coop_heading(&profile), "Co-op careers together \u{b7} 1");
        profile.friendship = Friendship::Me;
        assert_eq!(coop_heading(&profile), "Co-op careers \u{b7} 1");
    }

    #[test]
    fn presence_line_prefers_the_activity_while_online() {
        let mut presence = Presence {
            status: Status::Online,
            activity: Some(swofty_core::social::Activity {
                kind: swofty_core::social::ActivityKind::Playing,
                text: "In F1 25".into(),
                room: None,
                game: None,
                addon: None,
            }),
            since: 0,
        };
        assert_eq!(presence_line(&presence), "In F1 25");
        presence.status = Status::Offline;
        assert_eq!(presence_line(&presence), "Offline");
        presence.status = Status::Dnd;
        presence.activity = None;
        assert_eq!(presence_line(&presence), "Do not disturb");
    }
}
