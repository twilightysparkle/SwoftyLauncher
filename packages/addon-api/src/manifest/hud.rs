use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hud {
    /// Rows on the ADDONS page of the race MFD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mfd: Option<HudMfd>,
    /// Rows the player changes on the race MFD's pit page, car settings page or the addon's own page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mfd_rows: Option<Vec<HudMfdRow>>,
    /// The addon's own MFD page, which holds its rows with `page` "addon".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mfd_page: Option<HudMfdPage>,
    /// A line the addon fills from native code on the pit window, pit approach and pit lane graphics.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pit_info: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HudMfd {
    /// The group title the page shows above the addon's rows; the addon name when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Option ids, in page order; each is a toggle or choice option of this addon.
    pub rows: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MfdRowPage {
    PitSettings,
    CarSettings,
    Addon,
}

impl MfdRowPage {
    pub const ALL: [MfdRowPage; 3] = [
        MfdRowPage::PitSettings,
        MfdRowPage::CarSettings,
        MfdRowPage::Addon,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MfdRowPage::PitSettings => "pit_settings",
            MfdRowPage::CarSettings => "car_settings",
            MfdRowPage::Addon => "addon",
        }
    }

    /// How many addon rows the page holds, from every addon that is on.
    pub fn capacity(self) -> usize {
        match self {
            MfdRowPage::PitSettings | MfdRowPage::CarSettings => MFD_STOCK_PAGE_ROWS_MAX,
            MfdRowPage::Addon => MFD_ADDON_PAGE_ROWS_MAX,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HudMfdRow {
    /// The id the addon's native code names the row by.
    pub id: String,
    pub page: MfdRowPage,
    /// The text the row shows, as written.
    pub label: String,
    /// The texts the row steps through with the MFD's left and right; one value makes an action row.
    pub values: Vec<String>,
    /// The index of the value the row starts on.
    #[serde(default)]
    pub default: usize,
    /// The player cannot change it; the addon sets its value.
    #[serde(default)]
    pub read_only: bool,
    /// One of the game's row icons beside the label; none by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<MfdRowIcon>,
}

/// The icons of the game's own settings rows an addon row can show.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MfdRowIcon {
    Fuel,
    BrakeBias,
    Differential,
    Downforce,
    Tyres,
    Repair,
}

impl MfdRowIcon {
    /// The icon's entry in the game's `overrides.osd.car_settings_icons`.
    pub fn texture(self) -> &'static str {
        match self {
            MfdRowIcon::Fuel => "fuel",
            MfdRowIcon::BrakeBias => "brake_bias",
            MfdRowIcon::Differential => "differential",
            MfdRowIcon::Downforce => "downforce",
            MfdRowIcon::Tyres => "tyre_select",
            MfdRowIcon::Repair => "repair_icon",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HudMfdPage {
    /// The page's header text.
    pub title: String,
}

pub const MFD_ROWS_MAX: usize = 8;

pub const MFD_TEXT_MAX: usize = 32;

pub const MFD_STOCK_PAGE_ROWS_MAX: usize = 4;

pub const MFD_ADDON_PAGE_ROWS_MAX: usize = 12;

pub const MFD_ROW_ID_MAX: usize = 32;

pub const MFD_ROW_LABEL_MAX: usize = 24;

pub const MFD_ROW_VALUES_MAX: usize = 12;

pub const MFD_ROW_VALUE_MAX: usize = 16;

pub const MFD_PAGE_TITLE_MAX: usize = 24;
