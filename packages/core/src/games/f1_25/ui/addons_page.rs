//! The rows of the ADDONS page of the in-car MFD: a heading per addon, then its rows.

use std::collections::BTreeMap;

use swofty_addon::manifest::{MfdRowIcon, MfdRowPage};

use super::{mfd, stock_rows};
use crate::addons::settings::SessionSettings;

pub struct MfdRow {
    pub addon: String,
    pub title: String,
    pub option: String,
    pub label: String,
    pub text: String,
}

pub fn mfd_rows(settings: &SessionSettings) -> Vec<MfdRow> {
    let mut out = Vec::new();
    for a in settings.addons.iter().filter(|a| a.enabled) {
        let Some(m) = &a.mfd else { continue };
        for id in &m.rows {
            if let Some(o) = a.options.iter().find(|o| &o.id == id) {
                out.push(MfdRow {
                    addon: a.id.clone(),
                    title: m.title.clone(),
                    option: o.id.clone(),
                    label: o.label.clone(),
                    text: o
                        .states
                        .get(o.current)
                        .map(|s| s.text.clone())
                        .unwrap_or_default(),
                });
            }
        }
    }
    out.truncate(swofty_addon::manifest::MFD_ROWS_MAX);
    out
}

pub struct PageRow {
    pub addon: String,
    pub id: String,
    pub page: MfdRowPage,
    pub label: String,
    pub values: Vec<String>,
    pub default: usize,
    pub read_only: bool,
    pub icon: Option<MfdRowIcon>,
    /// The row's slot: its node is `swofty_mfd_<slot>` and its data `ui_menu_data.swofty.mfd_r<slot>`.
    pub slot: usize,
    /// The addon page's title, on the rows of that page.
    pub page_title: Option<String>,
}

impl PageRow {
    pub fn name(&self) -> String {
        stock_rows::row_name(self.slot)
    }
}

/// The MFD rows of the enabled addons, in load order, as many as each page holds. The addon page
/// belongs to the first enabled addon with a `hud.mfd_page`; other addons' rows for it are left out.
pub fn page_rows(settings: &SessionSettings) -> Vec<PageRow> {
    let owner = settings.addons.iter().find(|a| a.enabled && a.mfd_page.is_some());
    let title = owner.and_then(|a| a.mfd_page.as_ref()).map(|p| p.title.clone());
    let owner = owner.map(|a| a.id.as_str());
    let mut count: BTreeMap<MfdRowPage, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for a in settings.addons.iter().filter(|a| a.enabled) {
        for r in &a.mfd_rows {
            let n = count.entry(r.page).or_default();
            if *n >= r.page.capacity() || (r.page == MfdRowPage::Addon && owner != Some(a.id.as_str())) {
                continue;
            }
            *n += 1;
            out.push(PageRow {
                addon: a.id.clone(),
                id: r.id.clone(),
                page: r.page,
                label: r.label.clone(),
                values: r.values.clone(),
                default: r.default,
                read_only: r.read_only,
                icon: r.icon,
                slot: out.len(),
                page_title: (r.page == MfdRowPage::Addon).then(|| title.clone()).flatten(),
            });
        }
    }
    out
}

/// True when an enabled addon fills the pit graphics' info line.
pub fn pit_info_on(settings: &SessionSettings) -> bool {
    settings.addons.iter().any(|a| a.enabled && a.pit_info)
}

/// The rows of the ADDONS MFD page: a heading per addon, then its rows.
pub fn mfd_page_rows(mfd_rows: &[MfdRow]) -> Vec<mfd::Row> {
    let mut rows: Vec<mfd::Row> = Vec::new();
    for (k, r) in mfd_rows.iter().enumerate() {
        if k == 0 || mfd_rows[k - 1].addon != r.addon {
            rows.push(mfd::Row {
                label: r.title.clone(),
                value: None,
            });
        }
        rows.push(mfd::Row {
            label: r.label.clone(),
            value: Some(mfd::value_path(k)),
        });
    }
    rows
}
