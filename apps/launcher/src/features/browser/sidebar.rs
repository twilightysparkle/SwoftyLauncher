use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::*;
use swofty_core::manifest::Category;

use super::*;
use crate::shell::Shell;
use crate::ui::TRACK;
use crate::ui::scale::px;
use crate::ui::theme::Palette;

pub(super) fn shelf_tint(tab: Tab, p: Palette) -> Hsla {
    let hue = match tab {
        None => return p.accent,
        Some(None) => return p.text_muted,
        Some(Some(Category::Seasons)) => 38.,
        Some(Some(Category::Tracks)) => 145.,
        Some(Some(Category::Cars)) => 2.,
        Some(Some(Category::Helmets)) => 205.,
        Some(Some(Category::Shaders)) => 320.,
        Some(Some(Category::Career)) => 280.,
        Some(Some(Category::Ai)) => 175.,
        Some(Some(Category::Performance)) => 85.,
        Some(Some(Category::Utility)) => 245.,
    };
    Hsla {
        h: hue / 360.,
        ..p.accent
    }
}

pub(crate) fn shelf_glyph(tab: Tab, size: f32, color: Hsla) -> AnyElement {
    let icon = match tab {
        Some(Some(Category::Tracks)) => {
            return svg()
                .data(TRACK)
                .size(px(size))
                .text_color(color)
                .into_any_element();
        }
        Some(Some(Category::Helmets)) => {
            return svg()
                .data(HELMET)
                .size(px(size))
                .text_color(color)
                .into_any_element();
        }
        None => IconName::LayoutGrid,
        Some(None) => IconName::Shapes,
        Some(Some(Category::Seasons)) => IconName::CalendarRange,
        Some(Some(Category::Cars)) => IconName::Car,
        Some(Some(Category::Shaders)) => IconName::Palette,
        Some(Some(Category::Career)) => IconName::Briefcase,
        Some(Some(Category::Ai)) => IconName::Bot,
        Some(Some(Category::Performance)) => IconName::Gauge,
        Some(Some(Category::Utility)) => IconName::Wrench,
    };
    Icon::new(icon)
        .size(px(size))
        .text_color(color)
        .into_any_element()
}

impl Shell {
    /// How many addons `f` would show with the other filters as they are.
    pub(super) fn facet_count(&self, f: &Facet) -> usize {
        let b = &self.browser;
        if let Some(&count) = b.facet_counts.borrow().get(f) {
            return count;
        }
        let count = b
            .addons
            .iter()
            .zip(&b.grid_cache.as_ref().unwrap().scores)
            .filter(|(a, s)| self.catalog_passes(a, s.is_some(), Some(f.group())) && self.catalog_facet(a, f))
            .count();
        b.facet_counts.borrow_mut().insert(f.clone(), count);
        count
    }
}
