//! The addons a level needs, on the Levels tab: each one's chip and state, Install, Update or Enable and its
//! Discover page, the core's `need_addons`, and `load_addons` when one comes on while the game runs. Nothing
//! installs by itself: a level whose addons aren't all installed and on doesn't play.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use semver::Version;
use swofty_core::catalog;
use swofty_core::games::Installed;
use swofty_core::games::overcooked_2::inbox::{self, AddonRef, Command, NeedFor};
use swofty_core::games::overcooked_2::levels::addons::{
    self as level_addons, LevelAddon, Need, Offer, State,
};
use swofty_core::games::overcooked_2::levels::{Envelope, Store};
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use crate::features::browser::Browser;
use crate::shell::Shell;
use crate::shell::notices::Notification;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{label, tag};

/// What the player can do about one addon a level needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fix {
    /// It is installed and on.
    Nothing,
    Install,
    Update,
    Enable,
    /// Discover has no version that fits, and why.
    Unavailable(String),
    /// The registry's list hasn't loaded yet: only its Discover page.
    Look,
}

/// One addon a level needs, as its chip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub(crate) need: Need,
    pub(crate) fix: Fix,
}

impl Chip {
    pub(crate) fn ready(&self) -> bool {
        self.need.ready()
    }

    pub(crate) fn name(&self) -> &str {
        self.need.addon.label()
    }

    pub(crate) fn state_text(&self) -> String {
        match (&self.need.state, &self.fix) {
            (State::Ready, _) => tr("Installed").to_owned(),
            (_, Fix::Unavailable(_)) => tr("Unavailable").to_owned(),
            (State::Off, _) => tr("Off").to_owned(),
            (State::WrongVersion(v), _) => trf!("{version} installed", version = v),
            (State::NotInstalled, _) => tr("Not installed").to_owned(),
        }
    }

    fn color(&self, p: Palette) -> Hsla {
        match (&self.need.state, &self.fix) {
            (State::Ready, _) => p.success,
            (_, Fix::Unavailable(_)) => p.error,
            _ => p.warning,
        }
    }
}

/// How each addon `wanted` stands against the addons `installed`, with what Discover offers for the missing ones
/// from `catalog`, the game's registry list.
pub(crate) fn chips(
    wanted: &[LevelAddon],
    installed: &[Installed],
    catalog: &[catalog::Addon],
    launcher: &Version,
) -> Vec<Chip> {
    level_addons::needs(wanted, installed)
        .into_iter()
        .map(|need| {
            let fix = match &need.state {
                State::Ready => Fix::Nothing,
                State::Off => Fix::Enable,
                _ if catalog.is_empty() => Fix::Look,
                state => match level_addons::offer(&need.addon, catalog, launcher) {
                    Offer::Fits(_) if matches!(state, State::WrongVersion(_)) => Fix::Update,
                    Offer::Fits(_) => Fix::Install,
                    Offer::No(why) => Fix::Unavailable(why),
                },
            };
            Chip { need, fix }
        })
        .collect()
}

/// "Needs 2 addons" while any of `chips` isn't installed and on.
pub(crate) fn needs_label(chips: &[Chip]) -> Option<String> {
    let n = chips.iter().filter(|c| !c.ready()).count();
    (n > 0).then(|| trn(n, "Needs {count} addon", "Needs {count} addons"))
}

/// The addons of `chips` a level is waiting for, as one line.
pub(crate) fn missing_line(chips: &[Chip]) -> String {
    chips
        .iter()
        .filter(|c| !c.ready())
        .map(|c| {
            format!(
                "{} {} ({})",
                c.name(),
                c.need.addon.version,
                c.state_text().to_lowercase()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// "Used by 2 of your levels", when any level here lists the addon.
pub(crate) fn used_text(count: usize) -> Option<String> {
    (count > 0).then(|| {
        trn(
            count,
            "Used by {count} of your levels",
            "Used by {count} of your levels",
        )
    })
}

pub(crate) fn level_content_tag(p: Palette) -> impl IntoElement {
    tag(tr("Level content"), p)
        .text_color(p.tab_levels)
        .bg(p.tab_levels.opacity(0.1))
        .border_color(p.tab_levels.opacity(0.4))
}

/// The names `refs` name: a level's own name for each, else the registry's, else the id.
fn ref_names(refs: &[AddonRef], wanted: &[LevelAddon], catalog: &[catalog::Addon]) -> Vec<String> {
    refs.iter()
        .map(|r| {
            let name = wanted
                .iter()
                .find(|a| a.id == r.id && !a.name.trim().is_empty())
                .map(|a| a.name.clone())
                .or_else(|| catalog.iter().find(|a| a.id == r.id).map(|a| a.name.clone()))
                .unwrap_or_else(|| r.id.clone());
            match r.version.is_empty() {
                true => name,
                false => format!("{name} {}", r.version),
            }
        })
        .collect()
}

impl Shell {
    /// The registry's list of the shown game's addons, when the Addon Browser holds it.
    pub(super) fn level_catalog(&self) -> &[catalog::Addon] {
        match self.games.side() {
            Some(side) if side.game() == self.browser.game => &self.browser.addons,
            _ => &[],
        }
    }

    fn installed_here(&self) -> &[Installed] {
        self.games.side().map_or(&[], |s| s.listing.addons.as_slice())
    }

    pub(crate) fn level_chips(&self, envelope: &Envelope) -> Vec<Chip> {
        chips(
            &envelope.addons,
            self.installed_here(),
            self.level_catalog(),
            &current_version(),
        )
    }

    /// Asks the Addon Browser for the registry's list when it is old and a level lists addons.
    pub(super) fn fetch_level_catalog(&mut self, cx: &mut Context<Self>) {
        let wanted = self.levels.local.iter().any(|l| !l.envelope.addons.is_empty())
            || self.levels.online.iter().any(|l| !l.envelope.addons.is_empty());
        if wanted && self.browser.stale() {
            Browser::fetch_catalog(self, cx);
        }
    }

    /// The levels on this computer read again, for the Library and Discover to count the ones using an addon.
    pub(crate) fn read_local_levels(&mut self) {
        if self.games.side().is_some_and(|s| s.def.caps().levels) {
            let (local, unreadable) = Store::new(&self.store.root).read();
            self.levels.local = local;
            self.levels.unreadable = unreadable;
        }
    }

    /// How many levels on this computer list the addon `id`.
    pub(crate) fn levels_using(&self, id: &str) -> usize {
        level_addons::used_by(&self.levels.local, id)
    }

    /// Whether the Addon Browser marks `a` as level content: the registry says so, or its installed copy does.
    pub(crate) fn level_content(&self, a: &catalog::Addon) -> bool {
        a.level_content
            || self
                .installed_here()
                .iter()
                .any(|i| i.manifest.id == a.id && i.level_content)
    }

    /// Install, Update or Enable for an addon a level needs.
    pub(crate) fn fix_level_addon(
        &mut self,
        id: &str,
        fix: &Fix,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match fix {
            Fix::Install | Fix::Update => {
                crate::app::app_log::note(&format!("levels: installing {id} for a level"));
                Browser::install(self, id, cx);
                cx.notify();
            }
            Fix::Enable => self.set_side_addon(id, true, window, cx),
            Fix::Nothing | Fix::Unavailable(_) | Fix::Look => self.discover_addon(id, cx),
        }
    }

    /// The chips of a level's addons on its card.
    pub(super) fn level_addon_chips(&self, chips: &[Chip], p: Palette) -> Option<Div> {
        if chips.is_empty() {
            return None;
        }
        Some(h_flex().flex_wrap().gap(px(6.)).children(chips.iter().map(|c| {
            let color = c.color(p);
            tag(
                match c.ready() {
                    true => c.name().to_owned(),
                    false => format!("{} · {}", c.name(), c.state_text()),
                },
                p,
            )
            .text_color(color)
            .bg(color.opacity(0.1))
            .border_color(color.opacity(0.35))
        })))
    }

    /// The addons a level needs on its page: each with its state, Install, Update or Enable, and its Discover page.
    pub(super) fn level_addons_panel(
        &self,
        chips: &[Chip],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if chips.is_empty() {
            return None;
        }
        let blocked = chips.iter().any(|c| !c.ready());
        let mut panel = v_flex()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(if blocked { p.warning.opacity(0.5) } else { p.border })
            .bg(p.surface)
            .child(label(tr("ADDONS THIS LEVEL NEEDS"), p))
            .child(
                div()
                    .text_size(font_px(12.))
                    .line_height(line_px(17.))
                    .text_color(p.text_muted)
                    .child(match blocked {
                        true => tr(
                            "It doesn't play until every addon below is installed and on. Install them here or from their Discover pages.",
                        ),
                        false => tr("Every addon it needs is installed and on."),
                    }),
            );
        for (i, c) in chips.iter().enumerate() {
            panel = panel.child(self.level_addon_row(i, c, p, cx));
        }
        Some(panel)
    }

    fn level_addon_row(&self, i: usize, c: &Chip, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = c.need.addon.id.clone();
        let installing = self.browser.installing(&id);
        let color = c.color(p);
        let action = match &c.fix {
            Fix::Install => Some((tr("Install"), IconName::Download)),
            Fix::Update => Some((tr("Update"), IconName::RefreshCw)),
            Fix::Enable => Some((tr("Turn on"), IconName::Power)),
            Fix::Nothing | Fix::Unavailable(_) | Fix::Look => None,
        };
        let why = match &c.fix {
            Fix::Unavailable(why) => Some(why.clone()),
            Fix::Look => Some(tr("Discover's list hasn't loaded; open its page there.").to_owned()),
            _ => None,
        };
        let discover = {
            let id = id.clone();
            Button::new(SharedString::from(format!("level-addon-discover-{i}")))
                .ghost()
                .icon(IconName::PackageSearch)
                .label(tr("Discover"))
                .on_click(cx.listener(move |this, _, _, cx| this.discover_addon(&id, cx)))
        };
        let fix = action.map(|(text, icon)| {
            let (id, fix) = (id.clone(), c.fix.clone());
            Button::new(SharedString::from(format!("level-addon-fix-{i}")))
                .primary()
                .icon(icon)
                .label(match installing {
                    true => tr("Installing…"),
                    false => text,
                })
                .loading(installing)
                .disabled(installing)
                .on_click(cx.listener(move |this, _, window, cx| this.fix_level_addon(&id, &fix, window, cx)))
        });
        v_flex()
            .gap(px(6.))
            .pt(px(10.))
            .border_t_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(c.name().to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_placeholder)
                                    .child(trf!(
                                        "{version} or newer {major}.x",
                                        version = c.need.addon.version,
                                        major = c.need.addon.version.major
                                    )),
                            ),
                    )
                    .child(
                        tag(c.state_text(), p)
                            .text_color(color)
                            .bg(color.opacity(0.1))
                            .border_color(color.opacity(0.35)),
                    ),
            )
            .when_some(why, |d, why| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .line_height(line_px(17.))
                        .text_color(p.text_muted)
                        .child(why),
                )
            })
            .child(h_flex().gap(px(8.)).children(fix).child(discover))
    }

    /// Sends `load_addons` to the running game for the addons that came on since `before`, so it loads them
    /// without a restart.
    pub(crate) fn load_new_level_addons(&mut self, before: &[Installed], cx: &mut Context<Self>) {
        if !self.games.side().is_some_and(|s| s.def.caps().levels) {
            return;
        }
        let was = level_addons::loaded(before);
        let now = level_addons::loaded(self.installed_here());
        let dirs: Vec<PathBuf> = level_addons::added(&was, &now)
            .into_iter()
            .map(PathBuf::from)
            .collect();
        if dirs.is_empty() {
            return;
        }
        let Some(session) = self.level_session() else {
            return;
        };
        match inbox::send(&session, &Command::LoadAddons { dirs: dirs.clone() }) {
            Ok(file) => crate::app::app_log::note(&format!(
                "levels: asked the game to load {} addon(s) in {}",
                dirs.len(),
                file.display()
            )),
            Err(e) => {
                crate::app::app_log::action("send load_addons").failed(&e);
                crate::shell::notices::post(
                    Notification::error(e.to_string())
                        .title(tr("Couldn't load the addon in the running game")),
                    cx,
                );
            }
        }
    }

    /// The notice for the core's `need_addons`: which addons, and a way to their Discover pages.
    pub(super) fn need_addons_notice(
        &self,
        for_: NeedFor,
        level: &str,
        refs: &[AddonRef],
        cx: &mut Context<Self>,
    ) -> Notification {
        let local = self.levels.entry(level);
        let wanted: &[LevelAddon] = local.map_or(&[], |e| e.envelope().addons.as_slice());
        let names = ref_names(refs, wanted, self.level_catalog()).join(", ");
        let level_name = local.map(|e| e.envelope().name.clone());
        let (title, body) = match (for_, level_name) {
            (NeedFor::Level, name) => (
                match name {
                    Some(name) => trf!("{name} needs addons", name = name),
                    None => tr("The level needs addons").to_owned(),
                },
                trf!(
                    "Install and turn on {addons}, then play it again.",
                    addons = names
                ),
            ),
            (NeedFor::Lobby, Some(name)) => (
                tr("The host's level needs addons").to_owned(),
                trf!(
                    "To play {name} in this lobby, install {addons} at the host's versions.",
                    name = name,
                    addons = names
                ),
            ),
            (NeedFor::Lobby, None) => (
                tr("The host's level needs addons").to_owned(),
                trf!(
                    "To play the host's level in this lobby, install {addons} at the host's versions.",
                    addons = names
                ),
            ),
        };
        let note = Notification::warning(body).title(title).autohide(false);
        let shell = cx.entity().downgrade();
        match (refs, local.is_some()) {
            ([one], _) => {
                let id = one.id.clone();
                note.action(tr("Open in Discover"), move |_, cx| {
                    shell.update(cx, |s, cx| s.discover_addon(&id, cx)).ok();
                })
            }
            (_, true) => {
                let id = level.to_owned();
                note.action(tr("See the addons"), move |_, cx| {
                    shell
                        .update(cx, |s, cx| {
                            s.open_page(crate::shell::Page::Levels, cx);
                            s.open_level(&id, cx);
                        })
                        .ok();
                })
            }
            ([first, ..], false) => {
                let id = first.id.clone();
                note.action(tr("Open in Discover"), move |_, cx| {
                    shell.update(cx, |s, cx| s.discover_addon(&id, cx)).ok();
                })
            }
            ([], false) => note,
        }
    }

    pub(super) fn addons_loaded_notice(&self, refs: &[AddonRef], failed: Option<&str>) -> Notification {
        let names = ref_names(refs, &[], self.level_catalog()).join(", ");
        match failed {
            None => Notification::success(trf!("Loaded {addons} in the game.", addons = names)),
            Some(why) => Notification::error(why.to_owned())
                .title(trf!("Couldn't load {addons} in the game", addons = names)),
        }
    }

    /// Uninstall from the Library, asking first when a level here uses the addon.
    pub(crate) fn confirm_uninstall_side_addon(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.read_local_levels();
        let used = self.levels_using(id);
        if used == 0 {
            self.uninstall_side_addon(id, window, cx);
            return;
        }
        let name = self
            .installed_here()
            .iter()
            .find(|a| a.manifest.id == id)
            .map_or_else(|| id.to_owned(), |a| a.manifest.name.clone());
        let (shell, id) = (cx.entity().downgrade(), id.to_owned());
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, id) = (shell.clone(), id.clone());
            alert
                .title(trf!("Uninstall {name}?", name = name))
                .description(trn(
                    used,
                    "One of your levels uses it, and won't play until you install it again.",
                    "{count} of your levels use it, and won't play until you install it again.",
                ))
                .ok_text(tr("Uninstall"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    shell
                        .update(cx, |s, cx| s.uninstall_side_addon(&id, window, cx))
                        .ok();
                    true
                })
        });
    }

    /// Why the registry would refuse the addons of a level being uploaded, read off the UI thread.
    pub(super) fn unpublished_addons(
        root: &std::path::Path,
        addons: &[LevelAddon],
        feed: Option<&catalog::Feed>,
        shown: &[catalog::Addon],
    ) -> Result<Vec<String>, String> {
        if addons.is_empty() {
            return Ok(Vec::new());
        }
        let fetched = feed.map(|f| catalog::fetch_feed(root, f));
        let listed = match fetched {
            Some(Ok(listed)) => listed,
            Some(Err(_)) if !shown.is_empty() => shown.to_vec(),
            Some(Err(e)) => return Err(e.to_string()),
            None => shown.to_vec(),
        };
        Ok(level_addons::unpublished(addons, &listed, &|id| {
            catalog::fetch_one(root, id).ok()
        }))
    }
}

pub(super) fn feed_of(shell: &Shell) -> Option<catalog::Feed> {
    let side = shell.games.side()?;
    Some(side.shelf.feed(&shell.store.root))
}

#[cfg(test)]
mod tests {
    use super::{Fix, chips, missing_line, needs_label, used_text};
    use std::path::PathBuf;
    use swofty_core::catalog;
    use swofty_core::games::Installed;
    use swofty_core::games::overcooked_2::levels::addons::{LevelAddon, State};

    fn wanted(id: &str, version: &str, name: &str) -> LevelAddon {
        LevelAddon {
            id: id.into(),
            version: version.parse().unwrap(),
            name: name.into(),
            available: None,
        }
    }

    fn installed(id: &str, version: &str, enabled: bool) -> Installed {
        Installed {
            manifest: serde_json::from_value(serde_json::json!({
                "schema_version": 1,
                "id": id,
                "name": id,
                "version": version,
                "author": "",
                "compat": {"game": "overcooked_2"},
            }))
            .unwrap(),
            dir: PathBuf::from("/data/addons").join(id),
            enabled,
            icon: None,
            level_content: true,
            not_ready: Vec::new(),
            native: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn listing(entries: &[(&str, &str)]) -> Vec<catalog::Addon> {
        let addons: Vec<_> = entries
            .iter()
            .map(|(id, v)| {
                serde_json::json!({"id": id, "name": id, "versions": [
                    {"version": v, "game": "overcooked_2", "size": 1, "sha256": "00", "url": "https://x/y.zip"}
                ]})
            })
            .collect();
        catalog::parse(&serde_json::json!({ "addons": addons }).to_string()).unwrap()
    }

    #[test]
    fn each_addon_a_level_needs_gets_a_state_and_what_to_do_about_it() {
        let launcher = semver::Version::new(1, 10, 0);
        let want = [
            wanted("swofty.taco-stand", "1.0.0", "Taco Stand"),
            wanted("b", "1.0.0", ""),
            wanted("c", "1.2.0", ""),
            wanted("d", "1.0.0", ""),
            wanted("e", "1.0.0", ""),
        ];
        let here = [
            installed("swofty.taco-stand", "1.1.0", true),
            installed("b", "1.0.0", false),
            installed("c", "1.0.0", true),
        ];
        let catalog = listing(&[("c", "1.3.0"), ("d", "1.0.0"), ("e", "2.0.0")]);
        let got = chips(&want, &here, &catalog, &launcher);
        let fixes: Vec<_> = got.iter().map(|c| c.fix.clone()).collect();
        assert_eq!(fixes[..4], [Fix::Nothing, Fix::Enable, Fix::Update, Fix::Install]);
        assert!(matches!(&fixes[4], Fix::Unavailable(why) if why.contains("needs 1.0.0 or a newer 1.x")));
        assert_eq!(got[0].name(), "Taco Stand");
        assert_eq!(got[2].need.state, State::WrongVersion("1.0.0".parse().unwrap()));
        assert_eq!(
            got.iter().map(|c| c.state_text()).collect::<Vec<_>>(),
            [
                "Installed",
                "Off",
                "1.0.0 installed",
                "Not installed",
                "Unavailable"
            ]
        );
        assert_eq!(needs_label(&got).as_deref(), Some("Needs 4 addons"));
        assert_eq!(needs_label(&got[..1]), None);
        assert_eq!(missing_line(&got[..2]), "b 1.0.0 (off)");

        let before_the_list = chips(&want[3..4], &here, &[], &launcher);
        assert_eq!(before_the_list[0].fix, Fix::Look);
        assert_eq!(needs_label(&before_the_list).as_deref(), Some("Needs 1 addon"));
        assert!(chips(&[], &here, &catalog, &launcher).is_empty());
        assert_eq!(used_text(0), None);
        assert_eq!(used_text(2).as_deref(), Some("Used by 2 of your levels"));
    }
}
