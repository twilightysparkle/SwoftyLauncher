//! The Settings page: a category list on the left and the chosen category's
//! sections on the right. Storage shows where Swofty keeps its files: the data
//! folder's size by part, the room left on its drive and on the drive F1 25
//! needs, and clearing old game session logs.

mod account;
mod sections;
mod usage;

use crate::ui::scale::px;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::data::space::Usage;
use swofty_i18n::{tr, trf, trn};

use crate::shell::{Page, Shell};
use crate::ui::form::side_nav_item;
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

pub use usage::{GameCopy, clear_logs_at_start, low_space_warning};

const NAV_WIDTH: f32 = 200.;
const CONTENT_WIDTH: f32 = 760.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Category {
    #[default]
    General,
    Account,
    Display,
    Storage,
    Advanced,
    About,
}

impl Category {
    const ALL: [Self; 6] = [
        Self::General,
        Self::Account,
        Self::Display,
        Self::Storage,
        Self::Advanced,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => tr("General"),
            Self::Account => tr("Account"),
            Self::Display => tr("Display"),
            Self::Storage => tr("Storage"),
            Self::Advanced => tr("Advanced"),
            Self::About => tr("About"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Account => IconName::UserRound,
            Self::Display => IconName::Monitor,
            Self::Storage => IconName::HardDrive,
            Self::Advanced => IconName::Wrench,
            Self::About => IconName::Info,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AddonRecheck {
    #[default]
    Idle,
    Checking {
        cleared_skipped: usize,
    },
    Done {
        cleared_skipped: usize,
        available: usize,
        error: Option<String>,
    },
}

pub(super) fn addon_recheck_description(state: &AddonRecheck, skipped_count: usize) -> String {
    match state {
        AddonRecheck::Idle => {
            if skipped_count == 0 {
                tr("Check the Addon Browser catalog for addon updates and clear any versions you skipped.")
                    .to_owned()
            } else {
                trf!(
                    "{skipped} currently skipped. Rechecking clears skipped versions and checks the catalog for addon updates.",
                    skipped = trn(skipped_count, "{count} addon update", "{count} addon updates")
                )
            }
        }
        AddonRecheck::Checking { cleared_skipped } => {
            if *cleared_skipped > 0 {
                trf!(
                    "Cleared {skipped}. Rechecking addon updates…",
                    skipped = trn(
                        *cleared_skipped,
                        "{count} skipped version",
                        "{count} skipped versions"
                    )
                )
            } else {
                tr("Rechecking addon updates…").to_owned()
            }
        }
        AddonRecheck::Done {
            cleared_skipped,
            available,
            error,
        } => {
            if let Some(error) = error {
                if *cleared_skipped > 0 {
                    trf!(
                        "Cleared {skipped}, but couldn't check the catalog: {error}",
                        skipped = trn(
                            *cleared_skipped,
                            "{count} skipped version",
                            "{count} skipped versions"
                        ),
                        error = error
                    )
                } else {
                    trf!("Couldn't check for addon updates: {error}", error = error)
                }
            } else if *available > 0 {
                let updates = trn(
                    *available,
                    "{count} addon update available",
                    "{count} addon updates available",
                );
                if *cleared_skipped > 0 {
                    trf!(
                        "{updates} ({skipped} cleared).",
                        updates = updates,
                        skipped = trn(
                            *cleared_skipped,
                            "{count} skipped version",
                            "{count} skipped versions"
                        )
                    )
                } else {
                    trf!("{updates}.", updates = updates)
                }
            } else if *cleared_skipped > 0 {
                trf!(
                    "All addons up to date ({skipped} cleared).",
                    skipped = trn(
                        *cleared_skipped,
                        "{count} skipped version",
                        "{count} skipped versions"
                    )
                )
            } else {
                tr("All addons up to date.").to_owned()
            }
        }
    }
}

#[derive(Default)]
pub struct Settings {
    pub category: Category,
    pub usage: Option<Usage>,
    pub prunable: swofty_core::data::space::Pruned,
    pub measuring: bool,
    pub clearing: bool,
    pub cache: GameCopy,
    pub addon_recheck: AddonRecheck,
}

impl Shell {
    pub(crate) fn settings_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let category = self.settings.category;
        if category == Category::Storage && self.settings.usage.is_none() {
            Settings::measure(self, cx);
        }
        v_flex()
            .size_full()
            .child(self.header(
                Page::Settings.label(),
                tr("Launcher options, and where Swofty keeps its files").to_owned(),
                div(),
                p,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap(px(24.))
                    .px(px(GUTTER))
                    .child(self.settings_nav(category, p, cx))
                    .child(
                        div()
                            .id(SharedString::from(format!("settings-scroll-{category:?}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .child(
                                v_flex()
                                    .max_w(px(CONTENT_WIDTH))
                                    .gap(px(24.))
                                    .pb(px(28.))
                                    .pr(px(8.))
                                    .child(self.settings_category(category, p, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn settings_nav(&self, current: Category, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_shrink_0()
            .gap(px(2.))
            .tab_group()
            .children(Category::ALL.into_iter().map(|category| {
                let shell = shell.clone();
                side_nav_item(
                    SharedString::from(format!("settings-nav-{category:?}")),
                    category.icon(),
                    category.label(),
                    category == current,
                    move |_, cx| {
                        shell
                            .update(cx, |s, cx| {
                                s.settings.category = category;
                                cx.notify();
                            })
                            .ok();
                    },
                    p,
                )
            }))
    }

    fn settings_category(&mut self, category: Category, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match category {
            Category::General => self.settings_general(cx),
            Category::Account => self.settings_account(p, cx),
            Category::Display => self.settings_display(p, cx),
            Category::Storage => self.settings_storage(p, cx),
            Category::Advanced => self.settings_advanced(cx),
            Category::About => self.settings_about(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AddonRecheck, addon_recheck_description};

    #[test]
    fn addon_recheck_description_reports_idle_checking_and_done_states() {
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Idle, 0),
            "Check the Addon Browser catalog for addon updates and clear any versions you skipped."
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Idle, 1),
            "1 addon update currently skipped. Rechecking clears skipped versions and checks the catalog for addon updates."
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Checking { cleared_skipped: 0 }, 0),
            "Rechecking addon updates…"
        );
        assert_eq!(
            addon_recheck_description(&AddonRecheck::Checking { cleared_skipped: 2 }, 0),
            "Cleared 2 skipped versions. Rechecking addon updates…"
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 1,
                    error: None,
                },
                0,
            ),
            "1 addon update available (1 skipped version cleared)."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 0,
                    available: 2,
                    error: None,
                },
                0,
            ),
            "2 addon updates available."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 0,
                    error: None,
                },
                0,
            ),
            "All addons up to date (1 skipped version cleared)."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 0,
                    available: 0,
                    error: None,
                },
                0,
            ),
            "All addons up to date."
        );
        assert_eq!(
            addon_recheck_description(
                &AddonRecheck::Done {
                    cleared_skipped: 1,
                    available: 0,
                    error: Some("offline".to_owned()),
                },
                0,
            ),
            "Cleared 1 skipped version, but couldn't check the catalog: offline"
        );
    }
}
