use swofty_formats::erp::{ErpFile, Resource};

use super::{Archive, ErpBuild, SCENE, Slot, fail};
use crate::activation::wheel_check;
use crate::parallel::{readers, try_in_parallel};
use crate::{Error, Result};

pub(super) fn is_handling(r: &Resource) -> bool {
    r.name.to_ascii_lowercase().ends_with(".vtf")
}

/// A practice programme record. The game reads it with the current game mode's settings, and the in-game
/// loader's shared archives load before there is a game mode.
pub(crate) fn is_programme(r: &Resource) -> bool {
    r.name.to_ascii_lowercase().ends_with(".taprogram")
}

pub fn texture_findings_in(file: &ErpFile) -> Result<Vec<crate::content::texture_check::Finding>> {
    use crate::content::texture_check::{check_surface, view_name};
    let mut out = Vec::new();
    for r in file.erp.resources.iter().filter(|r| r.kind() == "GfxSurfaceRes") {
        let view = match view_name(&r.name) {
            Some(v) => file
                .erp
                .resources
                .iter()
                .find(|x| x.name == v)
                .map(|x| file.load(x))
                .transpose()?,
            None => None,
        };
        out.extend(check_surface(&file.load(r)?, view.as_ref()));
    }
    Ok(out)
}

/// Whether a UI finding at `at` is in `resource` of `erp`: a finding names the resource and then its part, as
/// `erp: resource: part` or `erp: resource ui#0: part`.
pub(super) fn found_in(at: &str, erp: &str, resource: &str) -> bool {
    at.strip_prefix(erp)
        .and_then(|r| r.strip_prefix(": "))
        .and_then(|r| r.strip_prefix(resource))
        .is_some_and(|r| r.starts_with(": ") || r.starts_with(' '))
}

/// Room for the kept reports of the UI check, most of them a few KB.
const UI_CHECKS_BYTES: u64 = 4 << 20;

/// The key a UI check's report is kept under: the UI resources it was given, by their `digests`, and the check with the
/// rules and the catalog it goes by, which the pipeline hash covers.
fn ui_check_key<'d>(digests: impl Iterator<Item = &'d [u8; 32]>) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(format!("ui-check 1|{}|", env!("SWOFTY_PIPELINE")));
    for d in digests {
        h.update(d);
    }
    crate::game_folder::baseline::hex(&h.finalize())
}

impl ErpBuild<'_> {
    /// The warnings for the handling files addons wrote that move a stock car's wheels: its render positions,
    /// visual height offsets or tyre sizes, beyond [`wheel_check::TOLERANCE`].
    pub fn wheel_warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (rel, a) in &self.erps {
            for r in a.written().filter(|r| is_handling(r)) {
                let Some(stock) = a.file.erp.resources.iter().find(|s| s.name == r.name) else {
                    continue;
                };
                let moved = (|| -> Result<Vec<wheel_check::Change>> {
                    let before = a.file.load(stock)?.fragments[0].data()?;
                    wheel_check::changes_in_data(&before, &r.fragments[0].data()?)
                })()
                .unwrap_or_default();
                let by = self
                    .writers
                    .get(&(rel.clone(), r.name.clone()))
                    .map_or("an addon", String::as_str);
                let car = r.name.rsplit('/').next().unwrap_or(&r.name);
                out.extend(wheel_check::warning(by, car, &moved));
            }
        }
        out
    }

    /// Checks the textures an addon wrote or appended to against what the
    /// game's D3D12 renderer accepts. Each finding names the addon that last
    /// wrote the resource, as `name` gives it, and the archive.
    pub fn check_textures(
        &self,
        name: &dyn Fn(&str) -> String,
    ) -> Vec<(crate::content::texture_check::Severity, String)> {
        use crate::content::texture_check::{check_surface, view_name};
        let mut out = Vec::new();
        for (rel, a) in &self.erps {
            for r in a.written() {
                let view = view_name(&r.name).and_then(|v| a.written().find(|v2| v2.name == v));
                let key = (rel.clone(), r.name.clone());
                let by = self
                    .writers
                    .get(&key)
                    .or_else(|| self.appended.get(&key))
                    .map_or_else(|| "an addon".to_owned(), |o| name(o));
                for f in check_surface(r, view) {
                    out.push((f.severity, format!("{by}: {rel}: {f}")));
                }
            }
        }
        out
    }

    /// Checks the archives with UI resources that ops wrote against the rules
    /// the game's UI loader enforces. Each finding starts with the origin that
    /// last wrote its resource, as `name` gives it. A name that no longer
    /// matches its stored hash is a warning: the game finds the node, event or
    /// signal by the stored hash, as it did before the rename.
    ///
    /// The report of a check without a broken rule is kept in `kept`, so a build whose UI resources are the ones of an
    /// earlier build only reads them.
    pub fn check_ui(
        &self,
        name: &dyn Fn(&str) -> String,
        kept: Option<&std::path::Path>,
    ) -> Result<Vec<String>> {
        use crate::ui::check::{ArchiveUi, Finding, STALE_HASH};
        let ui = |r: &Resource| matches!(r.kind().as_str(), "UIDF" | SCENE) && !r.name.contains('?');
        let frags = |r: &Resource| {
            r.fragments
                .iter()
                .map(|f| f.data())
                .collect::<swofty_formats::Result<Vec<_>>>()
        };
        let written: Vec<(&String, &Archive)> =
            self.erps.iter().filter(|(_, a)| a.written().any(ui)).collect();
        let threads = readers(written.iter().filter_map(|(_, a)| a.file.path.parent()));
        let read = try_in_parallel(&written, threads, |(rel, a)| {
            let mut was = ArchiveUi {
                archive: (*rel).clone(),
                ..Default::default()
            };
            for r in a.file.erp.resources.iter().filter(|r| ui(r)) {
                let loaded = a.file.load(r)?;
                was.resources.insert(r.name.clone(), (r.kind(), frags(&loaded)?));
            }
            let mut now = ArchiveUi {
                archive: (*rel).clone(),
                ..Default::default()
            };
            for s in &a.slots {
                let r = a.entry(s);
                if !ui(r) {
                    continue;
                }
                let entry = match (s, was.resources.get(&r.name)) {
                    (Slot::Stock(_), Some(stock)) => stock.clone(),
                    _ => (r.kind(), frags(r)?),
                };
                now.resources.insert(r.name.clone(), entry);
            }
            let digest = kept.map(|_| [now.digest(), was.digest()]);
            Ok::<_, Error>(((now, was), digest))
        })?;
        let (read, digests): (Vec<_>, Vec<_>) = read.into_iter().unzip();
        let (edited, stock): (Vec<_>, Vec<_>) = read.into_iter().unzip();
        if edited.is_empty() {
            return Ok(Vec::new());
        }
        let report = crate::diagnostics::phases::time_part("build.check.ui.report", || {
            let check = || {
                crate::ui::check::archives_in_short(
                    &edited,
                    &stock,
                    crate::ui::catalog::stock(),
                    crate::ui::catalog::engine(),
                )
            };
            let Some(kept) = kept else { return check() };
            let key = ui_check_key(digests.iter().flatten().flatten());
            // A name that no longer matches its hash is only a warning, below.
            let keep = |r: &crate::ui::check::Report| r.hard.iter().all(|f| f.code == STALE_HASH);
            crate::cache::kept_answer(kept, &key, UI_CHECKS_BYTES, keep, check)
        })
        .map_err(|e| fail(format!("checking UI edits: {e}")))?;
        let by = |f: &Finding| {
            self.writers
                .iter()
                .find(|((erp, res), _)| found_in(&f.at, erp, res))
                .map_or_else(|| "the game's own copy".to_owned(), |(_, origin)| name(origin))
        };
        let (renamed, hard): (Vec<Finding>, Vec<Finding>) =
            report.hard.into_iter().partition(|f| f.code == STALE_HASH);
        if !hard.is_empty() {
            let lines: Vec<String> = hard.iter().map(|f| format!("{}: {f}", by(f))).collect();
            return Err(fail(format!(
                "{} UI edit(s) break rules the game's UI loader enforces:\n  {}",
                lines.len(),
                lines.join("\n  ")
            )));
        }
        Ok(renamed
            .iter()
            .map(|f| {
                format!(
                    "{}: {}: {}: the name no longer matches its stored hash, so the game still finds it by the hash, as before the rename",
                    by(f),
                    f.at,
                    f.message
                )
            })
            .chain(report.warnings.iter().map(|f| format!("{}: {f}", by(f))))
            .collect())
    }
}
