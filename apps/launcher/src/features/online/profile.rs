//! The Time Trial part of a player's profile page: their ranks, best laps and recent laps on the boards.

use super::model::*;
use super::widgets::*;
use super::{Load, Online};
use crate::shell::{Page, Shell};
use crate::ui::format::{iso_date, lap_time};
use crate::ui::scale::px;
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trf};

/// How many best laps the profile's overview lists.
const SUMMARY_LAPS: usize = 4;

/// What the Time Trial part of someone's profile has to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TtLaps {
    Loading,
    /// They have laps on the boards.
    Laps,
    /// They have no laps, or the boards don't know them.
    Nothing,
    Failed(String),
}

impl TtLaps {
    fn of(load: Option<&Load<Profile>>) -> Self {
        match load {
            None | Some(Load::Idle | Load::Loading) => Self::Loading,
            Some(Load::Ready(p)) if p.global.is_none() && p.bests.is_empty() && p.seasons.is_empty() => {
                Self::Nothing
            }
            Some(Load::Ready(_)) => Self::Laps,
            Some(Load::Failed(e)) if e.status == 404 => Self::Nothing,
            Some(Load::Failed(e)) => Self::Failed(e.message.clone()),
        }
    }
}

/// A global rank as the profile's header shows it, "#66 · 16 pts".
fn rank_line(entry: &RankEntry) -> String {
    trf!(
        "#{rank} \u{b7} {points} pts",
        rank = entry.rank,
        points = score_text(entry.points)
    )
}

/// The best laps the overview lists: the highest placed first, then the newest.
fn summary_laps(bests: &[BestLap]) -> Vec<&BestLap> {
    let mut laps: Vec<&BestLap> = bests.iter().collect();
    laps.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| b.date.cmp(&a.date)));
    laps.truncate(SUMMARY_LAPS);
    laps
}

impl Shell {
    fn tt_page(&self, id: &str) -> Option<&Profile> {
        match self.online.profiles.get(id) {
            Some(Load::Ready(page)) => Some(page),
            _ => None,
        }
    }

    /// Asks the boards for driver `id` once, for their profile page.
    pub(crate) fn tt_ensure(&mut self, id: &str, cx: &mut Context<Self>) {
        if !id.is_empty() && !self.online.profiles.contains_key(id) {
            Online::load_profile(self, id, cx);
        }
    }

    /// The signed-in player's driver id on the boards, once the boards have said who they are.
    pub(crate) fn tt_my_driver(&self) -> Option<String> {
        self.online.me.as_ref().map(|m| m.driver.id.clone())
    }

    pub(crate) fn tt_laps(&self, id: &str) -> TtLaps {
        TtLaps::of(self.online.profiles.get(id))
    }

    /// Driver `id`'s global rank and points, "#66 · 16 pts", once the boards have them.
    pub(crate) fn tt_rank_line(&self, id: &str) -> Option<String> {
        self.tt_page(id)?.global.as_ref().map(rank_line)
    }

    /// The round picture of a driver known only from the boards.
    pub(crate) fn tt_driver_face(&self, driver: &Driver, size: f32, p: Palette) -> Div {
        self.tt_face(driver, size, p)
    }

    fn tt_open_board(&mut self, b: &BestLap, cx: &mut Context<Self>) {
        let card = TrackCard::bare(b.key.clone(), b.track.clone());
        Online::open_track(self, b.key.content.clone(), b.season.clone(), card, cx);
        self.open_page(Page::Online, cx);
    }

    fn tt_stats(&self, page: &Profile, p: Palette) -> Option<Div> {
        page.global.as_ref().map(|g| {
            h_flex()
                .gap(px(10.))
                .flex_wrap()
                .child(stat_card(
                    tr("GLOBAL RANK"),
                    format!("#{}", g.rank),
                    medal(g.rank, &p),
                    p,
                ))
                .child(stat_card(tr("SCORE"), score_text(g.points), p.text, p))
                .child(stat_card(tr("WINS"), g.wins.to_string(), p.text, p))
                .child(stat_card(tr("PODIUMS"), g.podiums.to_string(), p.text, p))
        })
    }

    /// The Time Trial card on a profile's overview: ranks and the best placed laps, with a way to all of them.
    pub(crate) fn tt_summary(
        &self,
        id: &str,
        see_all: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self.tt_page(id)?.clone();
        if TtLaps::of(self.online.profiles.get(id)) != TtLaps::Laps {
            return None;
        }
        let laps = summary_laps(&page.bests);
        let cards: Vec<TrackCard> = laps
            .iter()
            .map(|b| TrackCard::bare(b.key.clone(), b.track.clone()))
            .collect();
        let bylines = self.online_bylines(&cards.iter().collect::<Vec<_>>());
        let rows: Vec<AnyElement> = laps
            .iter()
            .zip(bylines)
            .enumerate()
            .map(|(i, (b, byline))| self.best_row(b, byline, &format!("tt-summary-{i}"), p, cx))
            .collect();
        let more = page.bests.len();
        let head = h_flex()
            .px(px(18.))
            .pt(px(16.))
            .gap(px(10.))
            .items_center()
            .child(
                Icon::new(IconName::Timer)
                    .size(px(16.))
                    .text_color(p.accent_hover),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Time Trial")),
            )
            .child(
                h_flex()
                    .id("tt-summary-all")
                    .gap(px(4.))
                    .items_center()
                    .text_size(px(13.))
                    .text_color(p.accent_hover)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.text))
                    .child(trf!("All {count} laps", count = more))
                    .child(Icon::new(IconName::ChevronRight).size(px(14.)))
                    .on_click(cx.listener(move |this, _, _, cx| see_all(this, cx))),
            );
        Some(
            panel(p)
                .child(head)
                .children(
                    self.tt_stats(&page, p)
                        .map(|stats| div().px(px(18.)).pt(px(14.)).child(stats)),
                )
                .when(!rows.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(18.))
                            .pt(px(16.))
                            .pb(px(6.))
                            .child(section_title(tr("BEST RESULTS"), p)),
                    )
                    .child(
                        v_flex()
                            .border_t_1()
                            .border_color(p.border_variant)
                            .children(rows),
                    )
                })
                .into_any_element(),
        )
    }

    /// The Time Trial tab of a profile: every best lap, the season ranks and the recent laps.
    pub(crate) fn tt_full(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let page = match (self.tt_laps(id), self.tt_page(id)) {
            (TtLaps::Loading, _) => return self.skeleton(p, 4, 64.),
            (TtLaps::Failed(e), _) => {
                return note(IconName::CloudOff, tr("Can't load the boards"), e, p).into_any_element();
            }
            (TtLaps::Laps, Some(page)) => page.clone(),
            _ => {
                return note(
                    IconName::Timer,
                    tr("No Time Trial laps yet"),
                    tr("Laps show up here once they are uploaded.").to_owned(),
                    p,
                )
                .into_any_element();
            }
        };
        let cards: Vec<TrackCard> = page
            .bests
            .iter()
            .map(|b| TrackCard::bare(b.key.clone(), b.track.clone()))
            .collect();
        let bylines = self.online_bylines(&cards.iter().collect::<Vec<_>>());
        let bests: Vec<AnyElement> = page
            .bests
            .iter()
            .zip(bylines)
            .enumerate()
            .flat_map(|(i, (b, byline))| {
                let mut out = vec![self.best_row(b, byline, &format!("best-{i}"), p, cx)];
                if SHOW_SETUPS
                    && self.online.setup_open.as_deref() == Some(b.lap_id.as_str())
                    && let Some(setup) = &b.setup
                {
                    out.push(self.setup_panel(setup, None, p, cx));
                }
                out
            })
            .collect();
        let standings: Vec<AnyElement> = page
            .seasons
            .iter()
            .map(|s| {
                h_flex()
                    .h(px(40.))
                    .px(px(14.))
                    .gap(px(10.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_variant)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .child(s.season.clone()),
                    )
                    .child(
                        div()
                            .w(px(50.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(medal(s.rank, &p))
                            .child(format!("#{}", s.rank)),
                    )
                    .child(div().w(px(70.)).text_size(px(13.)).child(score_text(s.points)))
                    .into_any_element()
            })
            .collect();
        let recent: Vec<AnyElement> = page
            .recent
            .iter()
            .map(|r| {
                h_flex()
                    .h(px(38.))
                    .px(px(14.))
                    .gap(px(12.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_variant)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .child(format!("{} \u{b7} {}", r.season, r.track)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lap_time(r.time_ms)),
                    )
                    .child(
                        div()
                            .w(px(84.))
                            .text_size(px(12.))
                            .text_color(p.text_muted)
                            .child(iso_date(&r.date).to_owned()),
                    )
                    .into_any_element()
            })
            .collect();
        let side = v_flex()
            .w(px(340.))
            .flex_shrink_0()
            .gap(px(18.))
            .when(!standings.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap(px(10.))
                        .child(section_title(tr("SEASON RANKS"), p))
                        .child(panel(p).children(standings)),
                )
            })
            .when(!recent.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap(px(10.))
                        .child(section_title(tr("RECENT LAPS"), p))
                        .child(panel(p).children(recent)),
                )
            });
        v_flex()
            .gap(px(18.))
            .children(self.tt_stats(&page, p))
            .child(
                h_flex()
                    .gap(px(18.))
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(10.))
                            .child(section_title(tr("BEST LAPS"), p))
                            .child(panel(p).children(bests)),
                    )
                    .child(side),
            )
            .into_any_element()
    }

    fn best_row(
        &self,
        b: &BestLap,
        byline: Option<String>,
        key: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lap = b.clone();
        h_flex()
            .id(SharedString::from(key.to_owned()))
            .h(px(46.))
            .px(px(14.))
            .gap(px(12.))
            .items_center()
            .border_b_1()
            .border_color(p.border_variant)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(
                div()
                    .w(px(44.))
                    .flex_shrink_0()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(medal(b.position, &p))
                    .child(trf!("P{position}", position = b.position)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(b.track.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.text_muted)
                            .child(match byline {
                                Some(by) => format!("{} \u{b7} {by}", b.season),
                                None => b.season.clone(),
                            }),
                    ),
            )
            .child(div().font_weight(FontWeight::BOLD).child(lap_time(b.time_ms)))
            .child(
                div()
                    .w(px(84.))
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(p.text_muted)
                    .child(iso_date(&b.date).to_owned()),
            )
            .children(SHOW_SETUPS.then(|| self.setup_button(key, &b.lap_id, b.setup.is_some(), cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.tt_open_board(&lap, cx)))
            .into_any_element()
    }
}

/// A quiet line in place of the laps: an icon, a title and a sentence.
fn note(icon: IconName, title: &'static str, body: String, p: Palette) -> Div {
    h_flex()
        .p(px(18.))
        .gap(px(14.))
        .items_center()
        .rounded(px(12.))
        .border_1()
        .border_color(p.border_variant)
        .bg(p.surface)
        .child(Icon::new(icon).size(px(20.)).text_color(p.text_placeholder))
        .child(
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_size(px(13.)).text_color(p.text_muted).child(body)),
        )
}

fn stat_card(label: &'static str, value: String, colour: Hsla, p: Palette) -> Div {
    v_flex()
        .min_w(px(96.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(p.elevated)
        .child(
            div()
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_placeholder)
                .child(label),
        )
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(colour)
                .child(value),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn driver() -> Driver {
        Driver {
            id: "100000000000000002".into(),
            name: "Jordi".into(),
            avatar: None,
        }
    }

    fn best(track: &str, position: u32, date: &str) -> BestLap {
        BestLap {
            season: "SWOFTY 2016".into(),
            track: track.into(),
            key: BoardKey {
                content: "c".into(),
                track: track.to_lowercase(),
                weather: "dry".into(),
            },
            time_ms: 90_000,
            position,
            lap_id: format!("lap-{track}"),
            date: date.into(),
            setup: None,
        }
    }

    fn profile(global: Option<RankEntry>, bests: Vec<BestLap>) -> Profile {
        Profile {
            driver: driver(),
            global,
            seasons: Vec::new(),
            bests,
            recent: Vec::new(),
        }
    }

    #[test]
    fn the_time_trial_part_shows_only_for_a_driver_with_laps() {
        assert_eq!(TtLaps::of(None), TtLaps::Loading);
        assert_eq!(TtLaps::of(Some(&Load::Loading)), TtLaps::Loading);
        let empty = Load::Ready(profile(None, Vec::new()));
        assert_eq!(TtLaps::of(Some(&empty)), TtLaps::Nothing);
        let laps = Load::Ready(profile(None, vec![best("Monza", 3, "2026-11-01")]));
        assert_eq!(TtLaps::of(Some(&laps)), TtLaps::Laps);
        let unknown = Load::Failed(OnlineError {
            status: 404,
            message: "no such user".into(),
        });
        assert_eq!(TtLaps::of(Some(&unknown)), TtLaps::Nothing);
        let down = Load::Failed(OnlineError::network("offline"));
        assert_eq!(TtLaps::of(Some(&down)), TtLaps::Failed("offline".into()));
    }

    #[test]
    fn the_rank_line_reads_rank_and_rounded_points() {
        let entry = RankEntry {
            rank: 66,
            driver: driver(),
            points: 16.4,
            wins: 0,
            podiums: 0,
        };
        assert_eq!(rank_line(&entry), "#66 \u{b7} 16 pts");
        let leader = RankEntry {
            rank: 1,
            points: 12_345.6,
            ..entry
        };
        assert_eq!(rank_line(&leader), "#1 \u{b7} 12,346 pts");
    }

    #[test]
    fn the_overview_lists_the_best_placed_laps_first() {
        let bests = vec![
            best("Monza", 4, "2026-11-01"),
            best("Suzuka", 1, "2026-10-01"),
            best("Spa", 2, "2026-11-05"),
            best("Baku", 1, "2026-11-03"),
            best("Bahrain", 9, "2026-11-09"),
        ];
        let picked: Vec<&str> = summary_laps(&bests).iter().map(|b| b.track.as_str()).collect();
        assert_eq!(picked, ["Baku", "Suzuka", "Spa", "Monza"]);
    }
}
