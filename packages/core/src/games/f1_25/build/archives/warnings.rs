use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::asset::{AssetOp, FileOp, Op};
use crate::erp::Resized;

/// The warning for an addon's archive changes a build skips because the
/// archives they change aren't in the game folder.
pub(in crate::games::f1_25::build) fn missing_archives(name: &str, rels: &BTreeSet<String>) -> String {
    let first = rels.first().map_or("", String::as_str);
    let what = match rels.len() {
        1 => format!("{first} is not a file in F1 25"),
        n => format!("{n} of the files it changes are not in F1 25, such as {first}"),
    };
    format!(
        "{name}: archive changes skipped; {what}. Turn {name} off if it doesn't work, and tell its author"
    )
}

/// The warning for an addon's change a build skips because the archive
/// another addon provides has no such resource.
pub(in crate::games::f1_25::build) fn missing_resource(
    name: &str,
    erp: &str,
    resource: &str,
    provider: &str,
) -> String {
    format!(
        "{name}: change skipped; {resource} is not in {erp}, which {provider} provides. Turn {name} off if it doesn't work, and tell its author"
    )
}

/// An addon's texture that was left out, with the car it belongs to when its path names one.
pub(in crate::games::f1_25::build) fn incomplete_texture(
    name: &str,
    left: &crate::erp::LeftOut,
    instead: Option<&str>,
) -> String {
    let mut parts = left.resource.trim_start_matches("eaid://").split('/');
    let package = parts.next().unwrap_or_default();
    let team = parts.clone().skip_while(|p| *p != "teams").nth(1);
    let file = left.resource.rsplit('/').next().unwrap_or(&left.resource);
    let file = file.split('.').next().unwrap_or(file);
    let which = match team {
        Some(team) => format!(
            "{file}, on the {} car ({})",
            team.replace('_', " "),
            package.trim_end_matches("_vehicle_package").replace('_', " ")
        ),
        None => format!("{file}, in {}", left.erp),
    };
    let shown = instead.map_or_else(|| "the game's own".to_owned(), |other| format!("{other}'s"));
    format!(
        "{name}: left out one incomplete texture, {which}, which would crash the game. You see {shown} instead; \
         the rest of {name} is in"
    )
}

/// The refusal for two addons that add the same entry.
pub(in crate::games::f1_25::build) fn duplicate_entry(
    later: &str,
    earlier: &str,
    origin: &str,
    at: &str,
    entry: &str,
) -> String {
    format!(
        "{later} and {earlier} both add the entry {entry} ({at}); turn one of them off, or ask their authors which \
         one should own it (applying {origin})"
    )
}

/// The game-root folders addons put files in that the game never reads from
/// there: not a folder at the game root, but one under `2025_asset_groups/`.
/// Each is the addon, the folder and how many files go in it.
pub(in crate::games::f1_25::build) fn stray_asset_groups(
    game: &Path,
    files: &[Op],
) -> Vec<(String, String, usize)> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for op in files {
        let AssetOp::File(FileOp::Put { target, .. }) = &op.op else {
            continue;
        };
        let Some((top, _)) = target.split_once('/') else {
            continue;
        };
        if top.is_empty()
            || top.eq_ignore_ascii_case("2025_asset_groups")
            || game.join(top).is_dir()
            || !game.join("2025_asset_groups").join(top).is_dir()
        {
            continue;
        }
        *counts
            .entry((op.origin.addon.clone(), top.to_owned()))
            .or_default() += 1;
    }
    counts.into_iter().map(|((a, f), n)| (a, f, n)).collect()
}

pub(in crate::games::f1_25::build) fn stray_asset_group_line(name: &str, folder: &str, n: usize) -> String {
    format!(
        "{name}: {n} file(s) under {folder}/ land at the game root, where the game never reads them; the folder belongs under 2025_asset_groups/ - re-import it with that path"
    )
}

// The game loads a resource from whichever archive reads it first, so a
// resized resource that another stock archive also carries can still show
// the stock copy. Each name is matched as it sits in an archive index.
#[cfg(test)]
pub(in crate::games::f1_25::build) fn stock_holders(game_dir: &Path, resized: &[Resized]) -> Vec<String> {
    let query = Query::new(resized);
    let files = query.files(game_dir);
    query.scan(game_dir, &files)
}

/// [`stock_holders`], answered from `cache` when the same resized names were checked against the same
/// stock archives before. Reading the index of every stock archive under each touched folder takes
/// seconds on every build although those archives only change with a game update, so the answer is kept
/// under a key of the names and each archive's size and modified time; only the newest answers are kept.
pub(in crate::games::f1_25::build) fn stock_holders_cached(
    game_dir: &Path,
    resized: &[Resized],
    cache: &Path,
) -> Vec<String> {
    let query = Query::new(resized);
    if query.by_root.is_empty() {
        return Vec::new();
    }
    let files = query.files(game_dir);
    let key = query.key(game_dir, &files);
    let scan = || Ok::<_, std::convert::Infallible>(query.scan(game_dir, &files));
    let Ok(found) = crate::cache::kept_answer(cache, &key, STOCK_HOLDERS_BYTES, |_| true, scan);
    found
}

/// Room for the kept [`stock_holders_cached`] answers; each is a few hundred bytes.
const STOCK_HOLDERS_BYTES: u64 = 1 << 20;

/// The resized names of a build by the folder of archives they are looked for in.
struct Query<'a> {
    by_root: BTreeMap<String, Vec<&'a str>>,
    written: BTreeSet<(String, &'a str)>,
}

impl<'a> Query<'a> {
    fn new(resized: &'a [Resized]) -> Self {
        let mut by_root: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        let mut written = BTreeSet::new();
        for r in resized {
            let root: Vec<&str> = r.erp.splitn(3, '/').take(2).collect();
            for (uri, _) in &r.resources {
                written.insert((r.erp.to_ascii_lowercase(), uri.as_str()));
                by_root.entry(root.join("/")).or_default().push(uri);
            }
        }
        for uris in by_root.values_mut() {
            uris.sort_unstable();
            uris.dedup();
        }
        Self { by_root, written }
    }

    /// The archives under each root, sorted.
    fn files(&self, game_dir: &Path) -> BTreeMap<&str, Vec<String>> {
        let roots: Vec<&str> = self.by_root.keys().map(String::as_str).collect();
        let files = crate::parallel::in_parallel(&roots, crate::parallel::LOOKING, |root| {
            let mut files = Vec::new();
            crate::erp::erp_files(&game_dir.join(root), root, &mut files);
            files.sort();
            files
        });
        roots.into_iter().zip(files).collect()
    }

    /// A key that changes with the names, the archives they are kept in, and each stock archive's size and
    /// modified time.
    fn key(&self, game_dir: &Path, files: &BTreeMap<&str, Vec<String>>) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"stock-holders 2\n");
        for (root, uris) in &self.by_root {
            h.update(format!("root {root}\n"));
            for uri in uris {
                h.update(format!("uri {uri}\n"));
            }
        }
        for (erp, uri) in &self.written {
            h.update(format!("written {erp} {uri}\n"));
        }
        let files: Vec<&String> = files.values().flatten().collect();
        let stamps = crate::parallel::over_files(&files, crate::parallel::LOOKING, |rel| {
            std::fs::metadata(game_dir.join(rel)).ok().map(|m| {
                let at = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                (m.len(), at)
            })
        });
        for (rel, stamp) in files.into_iter().zip(stamps) {
            h.update(format!("file {rel} {stamp:?}\n"));
        }
        crate::game_folder::baseline::hex(&h.finalize())
    }

    fn scan(&self, game_dir: &Path, files: &BTreeMap<&str, Vec<String>>) -> Vec<String> {
        let mut out = Vec::new();
        for (root, uris) in &self.by_root {
            let names: Vec<(&str, crate::erp::IndexName)> = uris
                .iter()
                .map(|uri| (*uri, crate::erp::IndexName::new(uri)))
                .collect();
            for rel in files.get(root.as_str()).into_iter().flatten() {
                let Some(index) = crate::erp::index_of(&game_dir.join(rel)) else {
                    continue;
                };
                let held: Vec<&str> = names
                    .iter()
                    .filter(|(uri, name)| {
                        name.in_index(&index) && !self.written.contains(&(rel.to_ascii_lowercase(), *uri))
                    })
                    .map(|(uri, _)| *uri)
                    .collect();
                out.extend(held_line(&held, rel));
            }
        }
        out
    }
}

/// One line for each stock archive: a track's sponsors alone made sixteen thousand, a line per resource.
fn held_line(uris: &[&str], rel: &str) -> Option<String> {
    let first = uris.first()?;
    Some(match uris.len() - 1 {
        0 => format!(
            "erp: {first} is resized, but {rel} also carries it and keeps the stock copy; replace it there too, or the game may show either one"
        ),
        more => format!(
            "erp: {first} and {more} more resized resource(s) are also in {rel}, which keeps the stock copies; replace them there too, or the game may show either one"
        ),
    })
}
