mod page;

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use swofty_core::catalog::modpacks::{self, Modpack};
use swofty_core::catalog::{self, Addon};
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use crate::features::browser::Browser;
use crate::shell::Shell;
use crate::shell::notices::Notification;

const ICONS_DIR: &str = "modpack-icons";
const STALE: Duration = Duration::from_secs(300);

/// The Mod Packs page: the registry's modpacks, and the addons of the ones being installed that switch on once
/// they are in.
#[derive(Default)]
pub(crate) struct Modpacks {
    pub(crate) list: Vec<Modpack>,
    pub(crate) icons: HashMap<String, Arc<Image>>,
    fetching: bool,
    fetched: Option<Instant>,
    error: Option<String>,
    turn_on: BTreeSet<String>,
    asked_icons: BTreeSet<String>,
    debug_installed: BTreeSet<String>,
    expanded: BTreeSet<String>,
    pub(crate) scroll: ScrollHandle,
    smooth: crate::ui::scroll::SmoothScroll,
    /// The pack to scroll to when the page next shows.
    pub(crate) reveal: Option<String>,
}

impl Modpacks {
    pub(crate) fn started(root: &Path) -> Self {
        Self {
            list: modpacks::cached(root).unwrap_or_default(),
            ..Self::default()
        }
    }

    fn find(&self, id: &str) -> Option<&Modpack> {
        self.list.iter().find(|m| m.id == id)
    }

    fn stale(&self) -> bool {
        !self.fetching && self.fetched.is_none_or(|at| at.elapsed() > STALE)
    }
}

fn icon_dir(root: &Path) -> std::path::PathBuf {
    root.join(catalog::CACHE_DIR).join(ICONS_DIR)
}

/// The order to queue `missing` in: an addon after the others of the modpack it requires, so each download is
/// its own job and nothing is fetched twice.
pub(crate) fn queue_order(missing: &[String], catalog: &[Addon]) -> Vec<String> {
    let launcher = current_version();
    let needs = |id: &str| -> BTreeSet<String> {
        catalog
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| a.offered(&launcher))
            .and_then(|v| v.requires.as_ref())
            .map(|r| r.iter().map(|q| q.id.clone()).collect())
            .unwrap_or_default()
    };
    let mut left: Vec<String> = missing.to_vec();
    let mut out = Vec::new();
    while !left.is_empty() {
        let ready: Vec<String> = left
            .iter()
            .filter(|id| needs(id).iter().all(|n| !left.contains(n) || n == *id))
            .cloned()
            .collect();
        let ready = match ready.is_empty() {
            true => left.clone(),
            false => ready,
        };
        left.retain(|id| !ready.contains(id));
        out.extend(ready);
    }
    out
}

impl Shell {
    pub(crate) fn enter_modpacks(&mut self, cx: &mut Context<Self>) {
        if self.browser.stale() {
            Browser::fetch_catalog(self, cx);
        }
        if self.modpacks.stale() {
            self.fetch_modpacks(cx);
        } else {
            self.load_pack_icons(cx);
        }
    }

    /// Fetches the mod packs when they are old, for the places off their page that show them.
    pub(crate) fn follow_modpacks(&mut self, cx: &mut Context<Self>) {
        if self.modpacks.stale() {
            self.fetch_modpacks(cx);
        }
    }

    pub(crate) fn fetch_modpacks(&mut self, cx: &mut Context<Self>) {
        if self.modpacks.fetching {
            return;
        }
        self.modpacks.fetching = true;
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { modpacks::fetch(&root) })
                .await;
            this.update(cx, |s, cx| {
                s.modpacks.fetching = false;
                s.modpacks.fetched = Some(Instant::now());
                match fetched {
                    Ok(list) => {
                        s.modpacks.list = list;
                        s.modpacks.error = None;
                        s.refresh_installed_packs();
                    }
                    Err(e) => {
                        crate::app::app_log::action("fetch modpacks").failed(e.to_string());
                        s.modpacks.error = Some(e.to_string());
                    }
                }
                s.load_pack_icons(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Fetches the icons of the listed modpacks and of the installed modpack folders that aren't loaded yet.
    pub(crate) fn load_pack_icons(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<String> = self
            .modpacks
            .list
            .iter()
            .filter_map(|m| m.icon.clone())
            .chain(self.library.folders.packs.iter().filter_map(|p| p.icon.clone()))
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            .filter(|u| !self.modpacks.icons.contains_key(u) && !self.modpacks.asked_icons.contains(u))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if wanted.is_empty() {
            return;
        }
        self.modpacks.asked_icons.extend(wanted.iter().cloned());
        let dir = icon_dir(&self.store.root);
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    std::fs::create_dir_all(&dir).ok();
                    wanted
                        .into_iter()
                        .filter_map(|u| crate::features::news::image(&dir, &u).map(|i| (u, i)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                s.modpacks.icons.extend(loaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Debug builds: installs the modpacks `SWOFTY_DEBUG_INSTALL_MODPACK` names (comma separated) once the
    /// catalog and the modpacks are in.
    fn debug_install_modpack(&mut self, cx: &mut Context<Self>) {
        if !cfg!(debug_assertions) || self.browser.addons.is_empty() || self.modpacks.list.is_empty() {
            return;
        }
        let Ok(ids) = std::env::var("SWOFTY_DEBUG_INSTALL_MODPACK") else {
            return;
        };
        for id in ids.split(',').map(str::trim) {
            if self.modpacks.find(id).is_some() && self.modpacks.debug_installed.insert(id.to_owned()) {
                self.install_modpack(id, cx);
            }
        }
    }

    pub(crate) fn pack_icon(&self, url: Option<&str>) -> Option<Arc<Image>> {
        self.modpacks.icons.get(url?).cloned()
    }

    pub(crate) fn installed_ids(&self) -> BTreeSet<String> {
        self.library
            .addons
            .iter()
            .map(|a| a.manifest.id.clone())
            .collect()
    }

    /// Brings installed modpack folders' names and icons up to date with the registry; their addons only change
    /// when the player updates the modpack.
    fn refresh_installed_packs(&mut self) {
        let mut f = self.library.folders.clone();
        for m in &self.modpacks.list {
            if let Some(p) = f.packs.iter_mut().find(|p| p.id == m.id) {
                p.name = m.name.clone();
                p.icon = m.icon.clone();
            }
        }
        if f != self.library.folders {
            match self.store.save_folders(&f) {
                Ok(()) => self.library.folders = f,
                Err(e) => crate::app::app_log::action("save folders").failed(&e),
            }
        }
    }

    /// Installs the modpack `id`: its folder goes in the Library at once, with the addons the player already has
    /// moved into it, and the rest download and switch on as they arrive.
    pub(crate) fn install_modpack(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(m) = self.modpacks.find(id).cloned() else {
            return;
        };
        if self.data_move_locked() {
            return;
        }
        let mut f = self.library.folders.clone();
        f.put_pack(m.pack());
        if let Err(e) = self.store.save_folders(&f) {
            crate::app::app_log::action("save folders").failed(&e);
            self.browser.toasts.push(Notification::error(e.to_string()));
            return;
        }
        let installed = self.installed_ids();
        let missing = m.missing(&installed);
        let mut unavailable = Vec::new();
        let mut queued = Vec::new();
        for addon in queue_order(&missing, &self.browser.addons) {
            match self.browser.find(&addon).is_some() && Browser::enqueue(self, &addon, cx) {
                true => queued.push(addon),
                false => unavailable.push(addon),
            }
        }
        let have: Vec<String> = m
            .addons
            .iter()
            .filter(|a| installed.contains(*a))
            .cloned()
            .collect();
        self.modpacks.turn_on.extend(queued.iter().cloned());
        self.turn_on_addons(&have);
        self.reload(cx);
        let note = match queued.len() {
            0 => Notification::success(trf!("{name} is in your Library", name = m.name)),
            n => Notification::success(trn(
                n,
                "Downloading {count} addon into its Library folder",
                "Downloading {count} addons into its Library folder",
            ))
            .title(trf!("Installing {name}", name = m.name)),
        };
        self.browser.toasts.push(note);
        if !unavailable.is_empty() {
            let names: Vec<String> = unavailable
                .iter()
                .map(|id| {
                    self.browser
                        .find(id)
                        .map_or_else(|| id.clone(), |a| a.name.clone())
                })
                .collect();
            self.browser.toasts.push(
                Notification::warning(trf!(
                    "Couldn't queue {names}. Try again from Discover.",
                    names = names.join(", ")
                ))
                .title(tr("Some addons aren't available")),
            );
        }
        catalog::log(
            &self.store.root,
            &format!(
                "modpack {}: {} installed, {} queued, {} unavailable",
                m.id,
                have.len(),
                queued.len(),
                unavailable.len()
            ),
        );
        cx.notify();
    }

    /// Removes a modpack's folder; its addons stay installed and go back to their own folders.
    pub(crate) fn remove_modpack(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut f = self.library.folders.clone();
        f.remove_pack(id);
        if let Err(e) = self.store.save_folders(&f) {
            crate::app::app_log::action("save folders").failed(&e);
            self.addons.toasts.push(Notification::error(e.to_string()));
            return;
        }
        if let Some(pack) = self.library.folders.pack(id) {
            self.modpacks.turn_on.retain(|a| !pack.addons.contains(a));
        }
        self.reload(cx);
    }

    /// Switches on the addons of a modpack being installed that have arrived since.
    pub(crate) fn turn_on_arrived_pack_addons(&mut self, cx: &mut Context<Self>) {
        if self.modpacks.turn_on.is_empty() {
            return;
        }
        let installed = self.installed_ids();
        let arrived: Vec<String> = self
            .modpacks
            .turn_on
            .iter()
            .filter(|id| installed.contains(*id))
            .cloned()
            .collect();
        let browser = &self.browser;
        self.modpacks
            .turn_on
            .retain(|id| !installed.contains(id) && browser.pending(id));
        if !arrived.is_empty() {
            self.turn_on_addons(&arrived);
            self.reload(cx);
        }
    }

    fn turn_on_addons(&mut self, ids: &[String]) {
        if ids.is_empty() || self.vanilla() {
            return;
        }
        let registry = self.library.registry.clone();
        let profile = self.library.profile.name.clone();
        let result = self.store.update_profile(&profile, |p| {
            for id in ids {
                if !p.enabled().any(|e| e == id) {
                    registry.set_enabled(p, id, true)?;
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            crate::app::app_log::action("turn on modpack addons").failed(&e);
            self.browser.toasts.push(Notification::error(e.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::queue_order;
    use swofty_core::catalog::{self, Addon};

    fn addon(id: &str, requires: &[&str]) -> Addon {
        let requires: Vec<String> = requires
            .iter()
            .map(|r| format!(r#"{{"id":"{r}","version":">=1.0.0"}}"#))
            .collect();
        let version = format!(
            r#"{{"version":"1.0.0","url":"https://example.invalid/a.zip","size":1,"sha256":"00","requires":[{}]}}"#,
            requires.join(",")
        );
        let text = format!(
            r#"{{"addons":[{{"id":"{id}","name":"{id}","versions":[{version}],"latest":{version}}}]}}"#
        );
        catalog::parse(&text).unwrap().remove(0)
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn requirements_queue_before_what_needs_them() {
        let catalog = vec![
            addon("s.2010", &["swofty.core"]),
            addon("s.2010-real", &["swofty.core", "s.2010"]),
            addon("s.2011", &[]),
            addon("s.prog", &["s.2010", "s.2011"]),
        ];
        let missing = ids(&["s.2010", "s.2010-real", "s.2011", "s.prog"]);
        assert_eq!(
            queue_order(&missing, &catalog),
            ids(&["s.2010", "s.2011", "s.2010-real", "s.prog"])
        );
        assert_eq!(
            queue_order(&ids(&["s.2010-real", "s.prog"]), &catalog),
            ids(&["s.2010-real", "s.prog"])
        );
        assert_eq!(queue_order(&ids(&["x.unknown"]), &catalog), ids(&["x.unknown"]));
    }
}
