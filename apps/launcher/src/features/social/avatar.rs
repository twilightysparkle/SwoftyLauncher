//! A person's round avatar with their presence dot, as every social list draws it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::social::{Status, UserCard};

use crate::shell::Shell;
use crate::ui::scale::px;
use crate::ui::theme::Palette;

/// The colour of someone's accent (`#8b7fd6`), when it reads as one.
pub(crate) fn accent(user: &UserCard) -> Option<Hsla> {
    let hex = user.accent.as_deref()?.strip_prefix('#')?;
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
        .map(|v| rgb(v).into())
}

/// The dot for a status: green online, amber away, red busy, grey offline.
pub(crate) fn dot_color(status: Status, p: Palette) -> Hsla {
    match status {
        Status::Online => p.success,
        Status::Away => p.warning,
        Status::Dnd => p.error,
        Status::Invisible | Status::Offline => p.text_placeholder,
    }
}

impl Shell {
    /// Someone's round picture once it is in, else their letter face.
    pub(crate) fn person_face(
        &self,
        id: &str,
        name: &str,
        avatar: Option<&str>,
        size: f32,
        p: Palette,
    ) -> Div {
        let image = avatar.and_then(|u| self.fetched_image(u));
        crate::ui::face(image.as_ref(), id, name, size, p)
    }

    /// `user`'s round picture, their letter face named by their handle when they have no name.
    pub(crate) fn social_face(&self, user: &UserCard, size: f32, p: Palette) -> Div {
        let name = if user.name.is_empty() {
            &user.handle
        } else {
            &user.name
        };
        self.person_face(&user.id, name, user.avatar.as_deref(), size, p)
    }

    /// [`Shell::social_face`] with the presence dot at its bottom right, ringed in `ring` (the colour behind it).
    pub(crate) fn social_face_dot(&self, user: &UserCard, size: f32, ring: Hsla, p: Palette) -> Div {
        let status = super::state::status_of(user);
        let dot = (size * 0.3).clamp(9., 16.);
        let border = (dot * 0.2).max(2.);
        div()
            .relative()
            .flex_shrink_0()
            .size(px(size))
            .child(self.social_face(user, size, p))
            .when(user.presence.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(-1.))
                        .bottom(px(-1.))
                        .size(px(dot))
                        .rounded_full()
                        .border(px(border))
                        .border_color(ring)
                        .bg(dot_color(status, p)),
                )
            })
    }
}
