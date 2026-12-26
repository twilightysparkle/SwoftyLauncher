use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::saves::vault::{Notice, Vault};
use swofty_i18n::tr;

use super::banner_data::Kind;
use crate::shell::Shell;
use crate::ui::Callout;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

impl Shell {
    pub(crate) fn saves_banner(&self, on_page: bool, _: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let banner = self.saves.visible_banner()?;
        let review_button = !on_page || banner.reviewable();
        let shown = banner.shown();
        let kind = shown.kind;
        let review = shown.snapshot.clone();
        let restorable = shown.restorable;
        let restore = (
            shown.source.clone(),
            shown.snapshot,
            shown.generation,
            shown.modes,
        );
        let dismiss_source = shown.source;
        let dismiss_sha = shown.sha256;
        let actions = h_flex()
            .gap(px(8.))
            .flex_wrap()
            .when(restorable, |row| {
                row.child(
                    Button::new("saves-banner-restore")
                        .tap_sm()
                        .label(tr("Restore"))
                        .on_click(cx.listener(move |this, _, window, cx| match kind {
                            Kind::Lost => {
                                this.ask_restore_modes(&restore.0, &restore.3, restore.2, window, cx);
                            }
                            Kind::Dropped | Kind::Stalled | Kind::Stuck => {
                                this.restore_version(&restore.0, &restore.1, window, cx);
                            }
                        })),
                )
            })
            .when(review_button, |row| {
                row.child(
                    Button::new("saves-banner-review")
                        .outline()
                        .tap_sm()
                        .label(match on_page {
                            true => tr("Review the restore"),
                            false => tr("Open Career saves"),
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_saves(Some(review.clone()), cx);
                        })),
                )
            })
            .child(
                Button::new("saves-banner-dismiss")
                    .ghost()
                    .tap_sm()
                    .label(tr("Dismiss"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let root = this.store.root.clone();
                        let source = dismiss_source.clone();
                        let sha = dismiss_sha.clone();
                        if !this.saves.dismissing.insert(source.clone()) {
                            return;
                        }
                        cx.spawn(async move |this, cx| {
                            let target = source.clone();
                            let result = cx
                                .background_executor()
                                .spawn(async move { dismiss(&root, kind, &source, &sha) })
                                .await;
                            this.update(cx, |shell, cx| {
                                let saves = &mut shell.saves;
                                if result.is_ok()
                                    && saves.banner.as_ref().is_some_and(|b| b.source() == target)
                                {
                                    saves.banner = None;
                                }
                                saves.dismissing.remove(&target);
                                if let Err(e) = result {
                                    crate::app::app_log::action("dismiss the save warning").failed(&e);
                                }
                                super::SavesPage::refresh(shell, cx);
                                cx.notify();
                            })
                            .ok();
                        })
                        .detach();
                        cx.notify();
                    })),
            );
        Some(
            div()
                .px(px(GUTTER))
                .pb(px(12.))
                .flex_shrink_0()
                .child(Callout::warning(shown.text).actions(actions)),
        )
    }
}

pub(super) fn dismiss(
    root: &std::path::Path,
    kind: Kind,
    source: &str,
    sha: &str,
) -> swofty_core::Result<()> {
    match kind {
        Kind::Stalled => swofty_core::saves::stall::dismiss(root, source, sha),
        Kind::Stuck => swofty_core::saves::stuck::dismiss(root, source, sha),
        Kind::Dropped => Vault::open(root, source)?.dismiss_drop(),
        Kind::Lost => {
            Vault::open(root, source)?.dismiss_loss()?;
            Notice::clear(root);
            Ok(())
        }
    }
}
