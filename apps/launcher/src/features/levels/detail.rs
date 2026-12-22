//! The page of one level: its thumbnail, what it is, who made it, and Play in game, Open in editor, Upload or
//! Update, Delete and Remove download.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trf, trn};

use super::page::{players_text, time_text};
use super::*;
use crate::shell::{Page, Shell};
use crate::ui::format;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{back_button, back_row, fact, label};

const SIDE_W: f32 = 340.;

fn when(iso: &str) -> Option<String> {
    let at = swofty_core::catalog::epoch(iso)?;
    Some(format!(
        "{} · {}",
        crate::features::news::format_date(iso.get(..10).unwrap_or(iso)),
        format::ago_since(at as f64)
    ))
}

impl Shell {
    pub(super) fn level_detail(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.levels.entry(id) else {
            return div().into_any_element();
        };
        let e = entry.envelope();
        let back = back_button("levels-back").on_click(cx.listener(|this, _, _, cx| this.close_level(cx)));
        let place = [
            div().child(Page::Levels.label()).into_any_element(),
            Icon::new(IconName::ChevronRight)
                .size(px(12.))
                .text_color(p.text_placeholder)
                .into_any_element(),
            div()
                .truncate()
                .text_color(p.text)
                .child(e.name.clone())
                .into_any_element(),
        ];
        let width = (self.layout.content_width - GUTTER - SIDE_W - 18.).clamp(320., 900.);
        let picture = div()
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(p.border)
            .child(self.level_thumbnail(&entry, width - 2., p));
        let about = v_flex()
            .gap(px(10.))
            .child(
                div()
                    .text_size(font_px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(e.name.clone()),
            )
            .child(self.level_byline(&entry, 22., p, cx))
            .child(self.level_tags(&entry, p))
            .child(
                div()
                    .text_size(font_px(13.))
                    .line_height(line_px(20.))
                    .text_color(if e.description.is_empty() {
                        p.text_placeholder
                    } else {
                        p.text_muted
                    })
                    .child(match e.description.is_empty() {
                        true => tr("No description.").to_owned(),
                        false => e.description.clone(),
                    }),
            );
        let chips = self.level_chips(e);
        let main = v_flex()
            .w(px(width))
            .flex_shrink_0()
            .gap(px(16.))
            .child(picture)
            .child(about)
            .child(self.level_facts(&entry, p))
            .enter(SharedString::from(format!("level-main-{id}")), Enter::RISE);
        let side = v_flex()
            .w(px(SIDE_W))
            .flex_shrink_0()
            .gap(px(16.))
            .child(self.level_actions(&entry, &chips, p, cx))
            .children(self.level_addons_panel(&chips, p, cx))
            .enter(
                SharedString::from(format!("level-side-{id}")),
                Enter::FromRight(14.),
            );
        let body = v_flex()
            .id("level-detail")
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(24.))
            .child(h_flex().items_start().gap(px(18.)).child(main).child(side));
        v_flex()
            .flex_1()
            .min_h_0()
            .child(div().px(px(GUTTER)).pb(px(14.)).child(back_row(back, place, p)))
            .child(
                self.levels
                    .smooth
                    .area("level-scroll", body, &self.levels.scroll, cx),
            )
            .into_any_element()
    }

    fn level_facts(&self, entry: &Entry, p: Palette) -> Div {
        let e = entry.envelope();
        let mut facts = v_flex()
            .child(fact(tr("Kitchen"), e.kitchen().to_owned(), p))
            .child(fact(tr("Players"), players_text(e.players.min, e.players.max), p))
            .child(fact(
                tr("Time limit"),
                e.time_limit
                    .map_or_else(|| tr("The kitchen's own").to_owned(), time_text),
                p,
            ))
            .child(fact(tr("Version"), e.version.to_string(), p));
        if let Some(l) = entry.online {
            facts = facts
                .child(fact(
                    tr("Played"),
                    trn(l.plays as usize, "{count} time", "{count} times"),
                    p,
                ))
                .child(fact(tr("Downloads"), format::compact(l.downloads), p))
                .child(fact(tr("Stars"), format::compact(l.stars), p))
                .when_some(when(&l.uploaded), |d, w| d.child(fact(tr("Uploaded"), w, p)))
                .when_some(when(&l.updated).filter(|_| l.updated != l.uploaded), |d, w| {
                    d.child(fact(tr("Updated"), w, p))
                });
        }
        if let Some(dir) = entry.mine.or(entry.downloaded).map(|l| &l.dir) {
            facts = facts.child(fact(
                tr("Folder"),
                div().truncate().child(dir.display().to_string()),
                p,
            ));
        }
        facts.child(fact(tr("Level id"), e.id.clone(), p))
    }

    fn level_actions(
        &self,
        entry: &Entry,
        chips: &[super::addons::Chip],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = entry.id().to_owned();
        let work = self.levels.working.get(&id).copied();
        let signed_in = self.account.session.is_some();
        let admin = self.account.session.as_ref().is_some_and(|s| s.admin);
        let running = self.games.side().is_some_and(|s| s.run.is_some());
        let play_note = match (chips.iter().all(|c| c.ready()), running) {
            (false, _) => trf!(
                "Install and turn on its addons first: {addons}.",
                addons = super::addons::missing_line(chips)
            ),
            (true, true) => tr("The game is running: the level starts there from the main menu.").to_owned(),
            (true, false) => {
                tr("Starts the game with Swofty Core and goes straight into the level.").to_owned()
            }
        };
        let mut col = v_flex()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(self.level_play_button(&id, "level-play", cx).w_full())
            .child(
                div()
                    .text_size(font_px(12.))
                    .line_height(line_px(17.))
                    .text_color(p.text_placeholder)
                    .child(play_note),
            );
        if let Some(level) = entry
            .online
            .filter(|_| entry.mine.is_none() && entry.playable().is_none())
        {
            let level = level.clone();
            col = col.child(
                Button::new("level-get")
                    .outline()
                    .w_full()
                    .icon(IconName::Download)
                    .label(match entry.downloaded {
                        Some(_) => tr("Get the update"),
                        None => tr("Get level"),
                    })
                    .loading(work == Some(Work::Downloading))
                    .disabled(work.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.download_level(level.clone(), false, window, cx)
                    })),
            );
        }
        if let Some(mine) = entry.mine {
            let dir = mine.dir.clone();
            col = col.child(
                Button::new("level-edit")
                    .outline()
                    .w_full()
                    .icon(IconName::SquarePen)
                    .label(tr("Open in editor"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_level_editor(Some(dir.clone()), window, cx)
                    })),
            );
            col = col.child(div().h(px(1.)).bg(p.border_variant));
            col = col.child(label(tr("SHARE"), p));
            let (text, button) = match (entry.shared(), signed_in) {
                (_, false) => (
                    tr("Sign in with Discord to upload your levels for everyone to play."),
                    Button::new("level-upload")
                        .outline()
                        .icon(IconName::LogIn)
                        .label(tr("Sign in to upload")),
                ),
                (Some(Shared::Behind { here, there }), true) => (
                    tr("You saved it again since you uploaded it. Update sends the new version."),
                    Button::new("level-upload")
                        .primary()
                        .icon(IconName::CloudUpload)
                        .label(trf!("Update v{there} to v{here}", there = there, here = here)),
                ),
                (Some(Shared::Yes), true) => (
                    tr("Uploaded and up to date. Save it again in the editor to update it."),
                    Button::new("level-upload")
                        .outline()
                        .icon(IconName::CircleCheck)
                        .label(tr("Up to date")),
                ),
                (_, true) => (
                    tr("Only on this computer. Upload it so other players can find and play it."),
                    Button::new("level-upload")
                        .primary()
                        .icon(IconName::Upload)
                        .label(tr("Upload")),
                ),
            };
            let target = id.clone();
            col = col
                .child(
                    div()
                        .text_size(font_px(12.))
                        .line_height(line_px(17.))
                        .text_color(p.text_muted)
                        .child(text),
                )
                .child(
                    button
                        .w_full()
                        .loading(work == Some(Work::Uploading))
                        .disabled(work.is_some() || entry.shared() == Some(Shared::Yes))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.upload_level(&target, window, cx)),
                        ),
                );
        }
        if entry.online.is_some() && signed_in && (entry.mine.is_some() || admin) {
            let target = id.clone();
            col =
                col.child(
                    Button::new("level-delete")
                        .danger()
                        .w_full()
                        .icon(IconName::Trash)
                        .label(tr("Delete from the server"))
                        .loading(work == Some(Work::Deleting))
                        .disabled(work.is_some())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.confirm_delete_level(&target, window, cx)
                        })),
                );
        }
        if entry.downloaded.is_some() && entry.mine.is_none() {
            let target = id.clone();
            col = col.child(
                Button::new("level-remove")
                    .ghost()
                    .w_full()
                    .icon(IconName::Trash)
                    .label(tr("Remove download"))
                    .disabled(work.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_level_download(&target, window, cx)
                    })),
            );
        }
        col
    }
}
