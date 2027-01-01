use gpui_kit::component::scroll::{ScrollbarAxis, ScrollbarHandle, ScrollbarMode};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    Anchor, App, Div, Element, ElementId, Global, Hsla, InteractiveElement, ParentElement, Stateful, Styled,
    WindowAppearance, hsla, px, rgb,
};
use swofty_core::session::Appearance;

use super::scroll::{ScrollBar, Scrolled};

#[derive(Clone, Copy)]
pub struct Palette {
    pub chrome: Hsla,
    pub background: Hsla,
    pub surface: Hsla,
    pub hover: Hsla,
    pub elevated: Hsla,
    pub selected: Hsla,
    pub border_variant: Hsla,
    pub border: Hsla,
    pub switch_off: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_placeholder: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// What sits under [`Self::on_accent`] text: dark enough for 4.5:1.
    pub accent_fill: Hsla,
    pub accent_fill_hover: Hsla,
    /// Install and its like, which must not compete with Play.
    pub calm: Hsla,
    pub calm_hover: Hsla,
    pub calm_border: Hsla,
    pub on_calm: Hsla,
    /// The lighter violet of focus rings, links on dark and the active mark on violet.
    pub accent_hi: Hsla,
    /// The section bar under the top bar.
    pub sub_bar: Hsla,
    /// Popovers and menus that float over the page.
    pub popover: Hsla,
    pub on_accent: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub tab_home: Hsla,
    pub tab_library: Hsla,
    pub tab_discover: Hsla,
    pub tab_levels: Hsla,
    pub tab_editor: Hsla,
    pub tab_trial: Hsla,
    pub tab_store: Hsla,
    pub tab_multiplayer: Hsla,
    pub tab_coop: Hsla,
    pub tab_friends: Hsla,
}

impl Global for Palette {}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            chrome: hex(0x121419),
            background: hex(0x181b22),
            surface: hex(0x1f232d),
            hover: hex(0x272c38),
            elevated: hex(0x2d323f),
            selected: hex(0x2b2d47),
            border_variant: hex(0x272b35),
            border: hex(0x353b49),
            switch_off: hex(0x434956),
            text: hex(0xf1f1f6),
            text_muted: hex(0xb3b8c6),
            text_placeholder: hex(0x8c93a5),
            accent: hex(0x8b7fd6),
            accent_hover: hex(0x998ee0),
            accent_fill: hex(0x6f60cc),
            accent_fill_hover: hex(0x7667d0),
            calm: hex(0x383253),
            calm_hover: hex(0x453e66),
            calm_border: hex(0x7c6eb5),
            on_calm: hex(0xe0d8ff),
            accent_hi: hex(0xa9a0ec),
            sub_bar: hex(0x1c202a),
            popover: hex(0x262b37),
            on_accent: hex(0xffffff),
            success: hex(0x5fd38a),
            warning: hex(0xf4b942),
            error: hex(0xe2706c),
            tab_home: hex(0x7ea2ff),
            tab_library: hex(0xf4b942),
            tab_discover: hex(0x4fd1b0),
            tab_levels: hex(0xff8a3d),
            tab_editor: hex(0x7cc4ff),
            tab_trial: hex(0xf07b72),
            tab_store: hex(0xff5fa2),
            tab_multiplayer: hex(0x5fd38a),
            tab_coop: hex(0x63aef5),
            tab_friends: hex(0x8b7fd6),
        }
    }
}

pub fn palette(cx: &App) -> Palette {
    *cx.global::<Palette>()
}

pub fn init(cx: &mut App) {
    apply(false, cx);
    cx.set_global(crate::shell::notices::Notices::default());
}

pub fn follow(preference: Appearance, system: WindowAppearance, cx: &mut App) {
    let light = match preference {
        Appearance::Dark => false,
        Appearance::Light => true,
        Appearance::System => matches!(system, WindowAppearance::Light | WindowAppearance::VibrantLight),
    };
    apply(light, cx);
}

fn apply(light: bool, cx: &mut App) {
    let p = if light {
        Palette {
            chrome: hex(0xe9eaf1),
            background: hex(0xf5f6fa),
            surface: hex(0xffffff),
            hover: hex(0xedeef5),
            elevated: hex(0xe8e9f2),
            selected: hex(0xe2defa),
            border_variant: hex(0xdedfe8),
            border: hex(0xc7cad8),
            switch_off: hex(0x81879a),
            text: hex(0x1d2332),
            text_muted: hex(0x505a70),
            text_placeholder: hex(0x616b80),
            accent: hex(0x5743a6),
            accent_hover: hex(0x463389),
            accent_fill: hex(0x5743a6),
            accent_fill_hover: hex(0x463389),
            calm: hex(0xe6e1fa),
            calm_hover: hex(0xd9d2f6),
            calm_border: hex(0x8f7fd0),
            on_calm: hex(0x43318a),
            accent_hi: hex(0x6a56c4),
            sub_bar: hex(0xeeeff5),
            popover: hex(0xffffff),
            on_accent: hex(0xffffff),
            success: hex(0x226d42),
            warning: hex(0x855700),
            error: hex(0xa62942),
            tab_home: hex(0x315db2),
            tab_library: hex(0x855700),
            tab_discover: hex(0x15736a),
            tab_levels: hex(0x984500),
            tab_editor: hex(0x175785),
            tab_trial: hex(0xa23835),
            tab_store: hex(0xa82b5d),
            tab_multiplayer: hex(0xa23835),
            tab_coop: hex(0x205c9a),
            tab_friends: hex(0x226d42),
        }
    } else {
        Palette::dark()
    };
    Theme::change(if light { ThemeMode::Light } else { ThemeMode::Dark }, None, cx);
    Theme::update(cx, |t| {
        t.font_family = crate::ui::tokens::font::BODY.into();
        t.font_size = crate::ui::scale::font_px(14.);
        t.radius = px(crate::ui::tokens::radius::CONTROL);
        t.radius_lg = px(crate::ui::tokens::radius::SURFACE);
        t.shadow = false;
        t.background = p.background;
        t.foreground = p.text;
        t.border = p.border;
        t.input = p.border;
        t.ring = p.accent;
        t.caret = p.accent;
        t.selection = p.selected;
        t.muted = p.elevated;
        t.muted_foreground = p.text_muted;
        t.accent = p.hover;
        t.accent_foreground = p.text;
        t.primary = p.accent;
        t.primary_hover = p.accent_hover;
        t.primary_active = p.accent;
        t.primary_foreground = p.on_accent;
        t.secondary = p.hover;
        t.secondary_hover = p.border;
        t.secondary_active = p.selected;
        t.secondary_foreground = p.text;
        t.button = p.hover;
        t.button_hover = p.border;
        t.button_active = p.selected;
        t.button_foreground = p.text;
        t.button_primary = p.accent_fill;
        t.button_primary_hover = p.accent_fill_hover;
        t.button_primary_active = p.accent_fill;
        t.button_primary_foreground = p.on_accent;
        t.link = p.text;
        t.link_hover = p.accent;
        t.link_active = p.accent;
        t.popover = p.popover;
        t.popover_foreground = p.text;
        t.colors.list = p.background;
        t.list_hover = p.hover;
        t.list_active = p.selected;
        t.list_active_border = p.border;
        t.sidebar = p.chrome;
        t.sidebar_border = p.border_variant;
        t.sidebar_foreground = p.text;
        t.title_bar = p.chrome;
        t.title_bar_border = p.chrome;
        t.status_bar = p.chrome;
        t.status_bar_border = p.border_variant;
        t.window_border = p.border;
        t.switch = p.switch_off;
        t.switch_thumb = if light { p.on_accent } else { p.text };
        t.scrollbar_mode = ScrollbarMode::Always;
        t.scrollbar = hsla(0., 0., 0., 0.);
        t.scrollbar_thumb = p.switch_off;
        t.scrollbar_thumb_hover = p.text_placeholder;
        t.success = p.success;
        t.warning = p.warning;
        t.danger = p.error;
        t.overlay = hsla(0., 0., 0., 0.55);
        t.notification.placement = Anchor::BottomRight;
        t.notification.margins.bottom = px(16.);
    });
    cx.set_global(p);
}

/// Room a column keeps clear of the scrollbar thumb at its right edge.
pub const SCROLLBAR_GAP: f32 = 14.;

/// Scrolls an area down, with the launcher's scrollbar. `id` keys the scroll position.
pub trait ScrollArea: InteractiveElement + Styled + ParentElement + Element {
    /// Everything in the area moves, its padding and border too.
    fn scroll_y(self, id: impl Into<ElementId>) -> Scrolled<Self> {
        Scrolled::content(id, self)
    }

    /// The area stays as it is, with its border, and what is in it moves.
    fn scroll_in_frame(self, id: impl Into<ElementId>) -> Scrolled<Self> {
        Scrolled::frame(id, self)
    }
}

impl ScrollArea for Div {}
impl ScrollArea for Stateful<Div> {}

/// The scrollbar of a table that is wider than its place, over its parent.
pub(crate) fn scrollbar_x<H: ScrollbarHandle + Clone>(id: impl Into<ElementId>, handle: &H) -> ScrollBar<H> {
    ScrollBar::new(id, handle, ScrollbarAxis::Horizontal)
}
