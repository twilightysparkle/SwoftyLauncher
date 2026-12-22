//! What the room page draws for a career room. What it says is worked out in [`super::career`].

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::online::multiplayer::types::SessionState;
use swofty_i18n::{tr, trf};

use super::career::CareerCard;
use super::room_dialog::join_step;
use crate::shell::Shell;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Pill, badge, label};

impl Shell {
    /// A career room's career on its page: which one it is, who it is with, and what the player does in F1 25
    /// to get into it.
    pub(super) fn room_career_card(&self, state: &SessionState, p: Palette) -> Option<Div> {
        let now = crate::services::game::now_secs() as u64;
        let card = CareerCard::of(state, &self.rooms.careers, now)?;
        let line = |text: String| div().text_size(font_px(13.)).text_color(p.text_muted).child(text);
        let head = h_flex()
            .gap(px(12.))
            .items_center()
            .child(badge(IconName::Trophy, 36., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(card.title),
                    )
                    .children(card.lines.into_iter().map(line)),
            );
        let steps = (!card.steps.is_empty()).then(|| {
            v_flex()
                .gap(px(12.))
                .pt(px(4.))
                .child(label(tr("WHAT TO DO IN F1 25"), p))
                .children(card.steps.iter().enumerate().map(|(i, s)| join_step(i + 1, s, p)))
                .children(card.note.map(|n| line(n.to_owned())))
        });
        let addons = (!card.addons.is_empty()).then(|| {
            v_flex()
                .gap(px(8.))
                .pt(px(4.))
                .child(label(
                    trf!("ADDONS \u{00b7} {count}", count = card.addons.len()),
                    p,
                ))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(card.addons.iter().map(|a| Pill::new(a.clone()))),
                )
        });
        Some(
            v_flex()
                .gap(px(8.))
                .child(self.section_head(tr("TWO PLAYER CAREER"), p))
                .child(self.room_card(p).child(head).children(steps).children(addons)),
        )
    }
}
