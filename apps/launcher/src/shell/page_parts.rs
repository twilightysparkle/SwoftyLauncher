use crate::shell::{Page, Shell};
use crate::ui::scale::px;
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;
use crate::ui::{EmptyState, PageHeader, Toggle, row, row_head};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollable;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use swofty_i18n::tr;

impl Shell {
    pub(crate) fn header(
        &self,
        title: impl Into<SharedString>,
        subtitle: String,
        actions: impl IntoElement,
        _: Palette,
    ) -> PageHeader {
        PageHeader::new(title)
            .subtitle(subtitle)
            .error(self.browser_library().error.clone())
            .actions(actions)
    }

    pub(crate) fn list(
        &self,
        id: impl Into<ElementId>,
        rows: Vec<AnyElement>,
        p: Palette,
    ) -> Scrollable<Div> {
        self.list_under(id, None, rows, p)
    }

    /// A list whose scroll also carries `above`, a card that sits over the rows outside their border.
    pub(crate) fn list_under(
        &self,
        id: impl Into<ElementId>,
        above: Option<AnyElement>,
        rows: Vec<AnyElement>,
        p: Palette,
    ) -> Scrollable<Div> {
        v_flex()
            .flex_1()
            .min_h_0()
            .scroll_y(id)
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(24.))
            .children(above.map(|a| div().flex_shrink_0().pb(px(12.)).child(a)))
            .child(
                v_flex()
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border)
                    .overflow_hidden()
                    .children(rows),
            )
    }

    pub(crate) fn empty(
        &self,
        icon: IconName,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        action: impl IntoElement,
        _: Palette,
    ) -> AnyElement {
        EmptyState::new(icon, title)
            .body(body)
            .action(action)
            .into_any_element()
    }

    pub(crate) fn row(&self, first: bool, open: bool, p: Palette) -> Div {
        row(first, open, p)
    }

    pub(crate) fn row_head(&self, id: String, open: bool, p: Palette) -> Stateful<Div> {
        row_head(id, open, p)
    }

    pub(crate) fn toggle(
        &self,
        id: String,
        on: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        Toggle::new(id, on)
            .disabled(self.vanilla())
            .on_change(cx.listener(move |this, on: &bool, window, cx| change(this, *on, window, cx)))
            .into_any_element()
    }

    pub(crate) fn vanilla(&self) -> bool {
        self.lib().profile.is_vanilla()
    }

    // On every page in the Addons group.
    pub(crate) fn install_addon_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        Button::new("install-addon")
            .outline()
            .icon(IconName::Plus)
            .label(tr("Install addon…"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (file, folder) = (shell.clone(), shell.clone());
                menu.item(
                    PopupMenuItem::new(tr("Choose a file…"))
                        .icon(IconName::File)
                        .on_click(move |_, window, cx| {
                            file.update(cx, |s, cx| s.pick_addons(false, window, cx)).ok();
                        }),
                )
                .item(
                    PopupMenuItem::new(tr("Choose a folder…"))
                        .icon(IconName::FolderOpen)
                        .on_click(move |_, window, cx| {
                            folder.update(cx, |s, cx| s.pick_addons(true, window, cx)).ok();
                        }),
                )
            })
    }

    pub(crate) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        let moved = self.navigation.page != page;
        if moved {
            self.cancel_scroll();
        }
        self.db_page_change(page, cx);
        self.navigation.page = page;
        if let Page::Section(i) = page {
            crate::features::sections::AddonViews::fetch(self, Some(i), cx);
        } else if moved {
            self.reload(cx);
        }
        cx.notify();
    }
}
