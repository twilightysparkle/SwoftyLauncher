use gpui_kit::{Hsla, Pixels};

use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// The two typefaces: Swofty Display for names, headings and big numbers, Onest for everything people read.
pub mod font {
    pub const BODY: &str = "Onest";
    pub const DISPLAY: &str = "Swofty Display";
}

/// Heights of the shared controls, unscaled: buttons, inputs, selects and segmented controls are one height.
pub mod size {
    pub const CONTROL: f32 = 40.;
    pub const CONTROL_SMALL: f32 = 34.;
}

/// Font sizes, unscaled. Use the matching function for a scaled [`Pixels`].
pub mod text {
    use super::*;

    pub const CAPTION: f32 = 11.;
    pub const SMALL: f32 = 12.;
    pub const BODY: f32 = 13.;
    pub const TITLE: f32 = 15.;
    pub const HEADING: f32 = 18.;

    pub fn caption() -> Pixels {
        font_px(CAPTION)
    }

    pub fn small() -> Pixels {
        font_px(SMALL)
    }

    pub fn body() -> Pixels {
        font_px(BODY)
    }

    pub fn title() -> Pixels {
        font_px(TITLE)
    }

    pub fn heading() -> Pixels {
        font_px(HEADING)
    }
}

/// Corner radii, unscaled.
pub mod radius {
    use super::*;

    pub const XS: f32 = 4.;
    pub const SM: f32 = 5.;
    pub const MD: f32 = 6.;
    #[allow(dead_code)]
    pub const LG: f32 = 10.;
    #[allow(dead_code)]
    pub const XL: f32 = 14.;
    /// Buttons, inputs and other controls.
    pub const CONTROL: f32 = 8.;
    /// Surfaces: the raised boxes pages are built from.
    pub const SURFACE: f32 = 12.;
    /// Floating panels: popovers, the lobby, dialogs.
    pub const PANEL: f32 = 14.;

    pub fn xs() -> Pixels {
        px(XS)
    }

    pub fn sm() -> Pixels {
        px(SM)
    }

    pub fn md() -> Pixels {
        px(MD)
    }

    #[allow(dead_code)]
    pub fn lg() -> Pixels {
        px(LG)
    }

    #[allow(dead_code)]
    pub fn xl() -> Pixels {
        px(XL)
    }
}

/// Gaps and padding, unscaled.
pub mod space {
    use super::*;

    pub const XS: f32 = 4.;
    pub const SM: f32 = 8.;
    pub const MD: f32 = 12.;
    pub const LG: f32 = 16.;
    #[allow(dead_code)]
    pub const XL: f32 = 24.;
    /// The page's left and right padding.
    pub const GUTTER: f32 = 28.;
    /// The gap between a page's surfaces, and its top padding.
    pub const GAP: f32 = 20.;

    pub fn xs() -> Pixels {
        px(XS)
    }

    pub fn sm() -> Pixels {
        px(SM)
    }

    pub fn md() -> Pixels {
        px(MD)
    }

    pub fn lg() -> Pixels {
        px(LG)
    }

    #[allow(dead_code)]
    pub fn xl() -> Pixels {
        px(XL)
    }

    pub fn gutter() -> Pixels {
        px(GUTTER)
    }
}

/// How serious a message or badge is; picks its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Info,
    Warning,
    Error,
}

impl Tone {
    pub fn color(self, p: &Palette) -> Hsla {
        match self {
            Self::Info => p.accent,
            Self::Warning => p.warning,
            Self::Error => p.error,
        }
    }

    pub fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName;
        match self {
            Self::Info => IconName::Info,
            Self::Warning => IconName::TriangleAlert,
            Self::Error => IconName::CircleX,
        }
    }
}
