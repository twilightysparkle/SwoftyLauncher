use gpui_kit::component::scroll::{Scrollable, ScrollableElement, Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{Anchor, App, ElementId, Global, Hsla, WindowAppearance, hsla, px, rgb};
use swofty_core::session::Appearance;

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
            border: hex(0x3a3f4d),
            switch_off: hex(0x434956),
            text: hex(0xe9ecf3),
            text_muted: hex(0xa3a8b7),
            text_placeholder: hex(0x737988),
            accent: hex(0x8b7fd6),
            accent_hover: hex(0xa196e6),
            on_accent: hex(0xf8f6ff),
            success: hex(0x6bcf86),
            warning: hex(0xe3b43e),
            error: hex(0xf06d78),
            tab_home: hex(0x7ba6ff),
            tab_library: hex(0xf4b942),
            tab_discover: hex(0x4fd1b4),
            tab_levels: hex(0xff8a3d),
            tab_editor: hex(0x7cc4ff),
            tab_trial: hex(0xf27b6b),
            tab_store: hex(0xe64980),
            tab_multiplayer: hex(0xf27b6b),
            tab_coop: hex(0x5fb3f9),
            tab_friends: hex(0x6bcf86),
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
        t.font_size = px(14.);
        t.radius = px(5.);
        t.radius_lg = px(6.);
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
        t.secondary = p.elevated;
        t.secondary_hover = p.selected;
        t.secondary_active = p.selected;
        t.secondary_foreground = p.text;
        t.button = p.elevated;
        t.button_hover = p.selected;
        t.button_active = p.selected;
        t.button_foreground = p.text;
        t.button_primary = p.accent;
        t.button_primary_hover = p.accent_hover;
        t.button_primary_active = p.accent;
        t.button_primary_foreground = p.on_accent;
        t.link = p.text;
        t.link_hover = p.accent;
        t.link_active = p.accent;
        t.popover = p.elevated;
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
        t.notification.margins.bottom = px(crate::shell::play_bar::HEIGHT + 16.);
    });
    cx.set_global(p);
}

/// Room a column keeps clear of the scrollbar thumb at its right edge.
pub const SCROLLBAR_GAP: f32 = 14.;

/// Scrolls an area that has no scroll handle of its own, with the launcher's
/// scrollbar. `id` keys the scroll position.
pub trait ScrollArea: ScrollableElement + Sized {
    fn scroll_y(self, id: impl Into<ElementId>) -> Scrollable<Self> {
        self.overflow_y_scrollbar().id(id)
    }
}

impl<E: ScrollableElement> ScrollArea for E {}

#[track_caller]
pub fn scrollbar_x(handle: &(impl ScrollbarHandle + Clone)) -> Scrollbar {
    Scrollbar::horizontal(handle)
}
