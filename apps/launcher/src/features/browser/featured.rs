//! Discover's landing rows: Trending this month, Recently updated and New.

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::search::Query;
use swofty_i18n::tr;

use super::*;
use crate::shell::Shell;
use crate::ui::scale::px;
use crate::ui::side_scroll;
use crate::ui::theme::Palette;

const ROW_LEN: usize = 12;
const ROW_CARD_W: f32 = 330.;

/// A sideways row of addons on Discover's landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Strip {
    Trending,
    Updated,
    New,
}

impl Strip {
    pub(super) const ALL: [Strip; 3] = [Self::Trending, Self::Updated, Self::New];

    fn title(self) -> &'static str {
        match self {
            Self::Trending => tr("Trending this month"),
            Self::Updated => tr("Recently updated"),
            Self::New => tr("New"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Trending => "browser-row-trending",
            Self::Updated => "browser-row-updated",
            Self::New => "browser-row-new",
        }
    }

    fn slot(self) -> usize {
        self as usize
    }
}

/// Up to `n` of `shown`, the indices into `addons` Discover lists, highest `key` first and then by name.
fn top_by<K: Ord>(addons: &[Addon], shown: &[usize], n: usize, key: impl Fn(&Addon) -> K) -> Vec<usize> {
    let mut picked: Vec<usize> = shown.iter().copied().filter(|&i| i < addons.len()).collect();
    picked.sort_by(|&a, &b| {
        key(&addons[b])
            .cmp(&key(&addons[a]))
            .then_with(|| addons[a].name.to_lowercase().cmp(&addons[b].name.to_lowercase()))
    });
    picked.truncate(n);
    picked
}

/// The addons of the row `strip`.
pub(super) fn strip(addons: &[Addon], shown: &[usize], strip: Strip) -> Vec<usize> {
    match strip {
        Strip::Trending => {
            let mut picked = top_by(addons, shown, ROW_LEN, |a| a.downloads_30d);
            picked.retain(|&i| addons[i].downloads_30d > 0);
            picked
        }
        Strip::Updated => top_by(addons, shown, ROW_LEN, |a| a.updated_at.clone()),
        Strip::New => top_by(addons, shown, ROW_LEN, |a| a.created_at.clone()),
    }
}

impl Shell {
    fn landing_shown(&self) -> Arc<[usize]> {
        self.browser
            .grid_cache
            .as_ref()
            .map_or_else(|| Arc::from(Vec::new()), |c| c.shown.clone())
    }

    /// The row `strip` on Discover's landing: its title, then its addons scrolling sideways.
    pub(super) fn landing_strip(
        &self,
        strip: Strip,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.landing_shown();
        let picks = self::strip(&self.browser.addons, &shown, strip);
        if picks.is_empty() {
            return div().into_any_element();
        }
        let query = Query::default();
        let row = h_flex()
            .id(strip.id())
            .w_full()
            .items_stretch()
            .gap(px(GAP))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .children(picks.iter().filter_map(|&i| {
                let a = self.browser.addons.get(i)?;
                Some(
                    div()
                        .flex_shrink_0()
                        .w(px(ROW_CARD_W))
                        .flex()
                        .child(self.browser_card(a, &query, ROW_CARD_W, p, cx)),
                )
            }));
        v_flex()
            .w(px(width - 1.))
            .flex_shrink_0()
            .pb(px(GAP + 6.))
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(strip.title()),
            )
            .child(side_scroll(
                strip.id(),
                row,
                &self.browser.strips[strip.slot()],
                p,
                cx,
            ))
            .into_any_element()
    }
}
