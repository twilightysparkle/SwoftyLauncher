use gpui_kit::SharedString;

use crate::shell::Page;

/// A view in the section bar: its page, its name and the count beside it.
#[derive(Clone)]
pub(crate) struct Link {
    pub page: Page,
    pub label: SharedString,
    pub count: Option<usize>,
}

impl Link {
    pub(crate) fn new(page: Page, count: Option<usize>) -> Self {
        Self {
            page,
            label: page.sub_label().into(),
            count,
        }
    }

    pub(crate) fn named(page: Page, label: String) -> Self {
        Self {
            page,
            label: label.into(),
            count: None,
        }
    }
}
