//! The people behind the addons: publisher profiles, the Creators list, "more
//! from" lists, and the trail of views the browser walks back along.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::publishers::{self, Creator};
use swofty_i18n::{tr, trf, trn};

use super::*;
use crate::shell::Shell;
use crate::ui::format;
use crate::ui::kit::DisplayText;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;

mod byline;
mod creators;
mod members;
mod names;
mod profile;
mod related;
mod trail;

pub(super) use names::CARD_GROUP;
pub(crate) use names::{Ring, publishers_line};
pub(super) use trail::Trail;

const MORE_SHOWN: usize = 4;
const MORE_INSTALLED: usize = 3;
const CREATORS_FOUND: usize = 4;
const CREATOR_W: f32 = 300.;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What the browser shows. `Installed` is the Addons page, for the way back to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum View {
    #[default]
    Grid,
    Creators,
    Addon(String),
    Author(String),
    Installed(String),
    /// The Mod Packs page an addon was opened from.
    ModPacks,
}

fn joined(iso: &str) -> Option<String> {
    let year = iso.get(..4)?.parse::<u32>().ok()?;
    let month = iso.get(5..7)?.parse::<usize>().ok()?;
    Some(trf!(
        "Joined {month} {year}",
        month = tr(MONTHS.get(month.checked_sub(1)?)?),
        year = year
    ))
}

fn author_links(links: &[publishers::Link]) -> Vec<AnyElement> {
    links
        .iter()
        .filter(|l| l.url.starts_with("https://"))
        .enumerate()
        .map(|(i, l)| {
            let url = l.url.clone();
            let text = match l.label.trim() {
                "" => host(&l.url).to_owned(),
                label => label.to_owned(),
            };
            Button::new(SharedString::from(format!("browser-author-link-{i}")))
                .outline()
                .tap_sm()
                .icon(IconName::ExternalLink)
                .label(text)
                .tooltip(url.clone())
                .on_click(move |_, _, cx| cx.open_url(&url))
                .into_any_element()
        })
        .collect()
}

fn author_totals(totals: publishers::Totals, p: Palette) -> Div {
    let figure = |title: &'static str, value: String| {
        v_flex()
            .flex_1()
            .px(px(30.))
            .py(px(18.))
            .flex_col_reverse()
            .child(
                div()
                    .text_size(font_px(14.))
                    .text_color(p.text_muted)
                    .child(title),
            )
            .child(div().display(44.).child(value))
    };
    h_flex()
        .bg(p.chrome.opacity(0.55))
        .child(figure(tr("Addons"), totals.addons.to_string()))
        .child(figure(tr("Downloads"), format::compact(totals.downloads)))
        .child(figure(
            tr("Downloads this month"),
            format::compact(totals.downloads_30d),
        ))
        .child(figure(tr("Stars"), format::compact(totals.stars)))
}

pub(super) fn text_link(key: String, text: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(SharedString::from(key))
        .gap(px(4.))
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(font_px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.tab_discover)
        .hover(move |s| s.underline())
        .child(text.into())
}

fn stats_line(addons: u64, downloads: u64, stars: u64, p: Palette) -> Div {
    h_flex()
        .gap(px(14.))
        .text_size(font_px(13.5))
        .text_color(p.text_muted)
        .whitespace_nowrap()
        .child(
            h_flex()
                .gap(px(4.))
                .child(Icon::new(IconName::Package).size(px(12.)))
                .child(trn(addons as usize, "{count} addon", "{count} addons")),
        )
        .child(
            h_flex()
                .gap(px(4.))
                .child(Icon::new(IconName::Download).size(px(12.)))
                .child(format::compact(downloads)),
        )
        .child(
            h_flex()
                .gap(px(4.))
                .child(Icon::new(IconName::Star).size(px(12.)))
                .child(format::compact(stars)),
        )
}

impl Browser {
    /// Whether `account` publishes `a`, as themself or through one of its groups.
    pub(crate) fn publishes(&self, account: &str, a: &Addon) -> bool {
        a.published_by_account(account, &self.creators)
    }

    pub(super) fn all_creators(&self) -> Vec<Creator> {
        if self.creators.is_empty() {
            publishers::from_catalog(&self.addons)
        } else {
            self.creators.clone()
        }
    }

    fn creator(&self, id: &str) -> Option<Creator> {
        self.creators_of(&[id]).pop().flatten()
    }

    /// Each of `ids` as the registry lists them, else summed from the catalog, which is read once at most.
    fn creators_of(&self, ids: &[&str]) -> Vec<Option<Creator>> {
        let mut summed = None;
        ids.iter()
            .map(|id| {
                self.creators.iter().find(|c| c.id == *id).cloned().or_else(|| {
                    summed
                        .get_or_insert_with(|| publishers::from_catalog(&self.addons))
                        .iter()
                        .find(|c| c.id == *id)
                        .cloned()
                })
            })
            .collect()
    }

    fn publisher_name(&self, id: &str) -> String {
        let named = |name: &String| !name.trim().is_empty();
        self.profiles
            .get(id)
            .map(|pr| pr.name.clone())
            .filter(named)
            .or_else(|| self.creator(id).map(|c| c.name).filter(named))
            .or_else(|| {
                members::named_entry(&self.profiles, &self.creators, id)
                    .map(|p| p.name.clone())
                    .filter(named)
            })
            .unwrap_or_else(|| tr("Creator").to_owned())
    }

    fn publisher_picture(&self, id: &str) -> Option<String> {
        self.profiles
            .get(id)
            .and_then(|pr| pr.avatar.clone())
            .or_else(|| self.creator(id).and_then(|c| c.avatar))
            .or_else(|| {
                members::named_entry(&self.profiles, &self.creators, id)?
                    .avatar
                    .clone()
            })
    }

    fn author_addons(&self, id: &str) -> Vec<&Addon> {
        let listed: BTreeSet<&str> = self
            .profiles
            .get(id)
            .map(|pr| pr.addons.iter().map(|a| a.id.as_str()).collect())
            .unwrap_or_default();
        self.addons
            .iter()
            .filter(|a| a.published_by(id) || listed.contains(a.id.as_str()))
            .collect()
    }
}

impl Shell {}

#[cfg(test)]
mod tests {
    use super::joined;

    #[test]
    fn names_the_month_someone_joined() {
        assert_eq!(
            joined("2025-12-27T13:13:04Z").as_deref(),
            Some("Joined December 2025")
        );
        assert_eq!(joined("2026-01-01").as_deref(), Some("Joined January 2026"));
        assert!(joined("2026-13-01").is_none());
        assert!(joined("").is_none());
    }
}
