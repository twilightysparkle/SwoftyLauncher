//! A slot's names in the game's own text: the `Volta.locres` of the cultures the player uses, derived from the
//! player's copy with the slot's keys set from its record. The game's C++ (inbox mails, keys nested in other keys)
//! and screens drawn before the std's hooks read these, not the runtime `string` records.

use std::path::Path;

use sha2::{Digest, Sha256};
use swofty_formats::unreal::locres::{Entry, LocMeta, LocRes, key_hash};

use super::super::build::stock::Stock;
use super::Track;
use crate::Result;

/// The game's localization target, below the pak mount root.
pub const TARGET: &str = "F1Manager24/Content/Localization/Volta";

/// The track's text, a slot id and its base's, for each track built.
pub type Named<'a> = (&'a Track, u32, u32);

/// The cultures to derive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cultures<'a> {
    /// The game's native culture (English) and the player's: the game's culture of that name, or else of its
    /// language (`fr` for `fr-FR`), when the game has text in it.
    Player(Option<&'a str>),
    /// Every culture the game has text in.
    All,
}

/// The cultures the game has text in, as its `Volta.locmeta` names them: what a track's `translations` are keyed by.
pub fn cultures(stock: &dyn Stock) -> Result<Vec<String>> {
    Ok(LocMeta::parse(&stock.file(&format!("{TARGET}/Volta.locmeta"))?)?.cultures)
}

/// A culture's `Volta.locres`, below the pak mount root.
pub fn path(culture: &str) -> String {
    format!("{TARGET}/{culture}/Volta.locres")
}

/// The `Volta.locres` of `cultures` with the built slots' names, by culture. A culture the record has no text for
/// takes its English; a country or city the record leaves out is the base track's in that culture. A culture without
/// one of the keys gets it with the native culture's hashes; a key no culture has (a slot past the stock tracks) is a
/// copy of the base's with its own key and key hash. Each derived file is kept in `cache` by what it was
/// made from, so a build that changes nothing it reads takes it from there.
pub fn localized(
    tracks: &[Named],
    stock: &dyn Stock,
    cultures: Cultures,
    cache: &Path,
) -> Result<Vec<(String, Vec<u8>)>> {
    let meta = LocMeta::parse(&stock.file(&format!("{TARGET}/Volta.locmeta"))?)?;
    let native_bytes = stock.file(&format!("{TARGET}/{}", meta.native_locres))?;
    let player = match cultures {
        Cultures::Player(Some(player)) => {
            let named = |name: &str| meta.cultures.iter().find(|c| c.eq_ignore_ascii_case(name));
            named(player).or_else(|| named(player.split('-').next()?))
        }
        _ => None,
    };
    let mut native = None;
    let mut out = Vec::new();
    for culture in &meta.cultures {
        let wanted = cultures == Cultures::All || *culture == meta.native_culture || player == Some(culture);
        if !wanted {
            continue;
        }
        let bytes = if *culture == meta.native_culture {
            native_bytes.clone()
        } else {
            stock.file(&path(culture))?
        };
        let cached = cache.join(format!(
            "{culture}-{}.locres",
            key(culture, &bytes, &native_bytes, tracks)
        ));
        if let Ok(done) = std::fs::read(&cached) {
            out.push((culture.clone(), done));
            continue;
        }
        if native.is_none() {
            native = Some(LocRes::parse(&native_bytes)?);
        }
        let Some(native) = &native else { continue };
        let mut res = LocRes::parse(&bytes)?;
        for (track, slot, base) in tracks {
            for (prefix, text) in track.keyed(culture) {
                let text = match text {
                    Some(text) => text,
                    None if slot != base => {
                        let from = format!("{prefix}_{base}");
                        match res.get("", &from).or_else(|| native.get("", &from)) {
                            Some(e) => e.text.clone(),
                            None => continue,
                        }
                    }
                    None => continue,
                };
                let key = format!("{prefix}_{slot}");
                if res.set("", &key, &text) {
                    continue;
                }
                let like = native.get("", &key).cloned().or_else(|| {
                    native.get("", &format!("{prefix}_{base}")).map(|e| Entry {
                        key_hash: key_hash(native.version, &key),
                        key: key.clone(),
                        ..e.clone()
                    })
                });
                if let Some(e) = like {
                    res.insert(Entry { text, ..e });
                }
            }
        }
        let done = res.to_bytes()?;
        keep(cache, culture, &cached, &done);
        out.push((culture.clone(), done));
    }
    Ok(out)
}

/// What a culture's derived file is made from: its stock file, the native one it falls back to, and the tracks' text.
fn key(culture: &str, bytes: &[u8], native: &[u8], tracks: &[Named]) -> String {
    let mut hash = Sha256::new();
    hash.update(format!("track text 1\n{culture}\n{}\n", bytes.len()));
    hash.update(bytes);
    hash.update(format!("\n{}\n", native.len()));
    hash.update(native);
    for (track, slot, base) in tracks {
        hash.update(format!("\n{slot} {base} {:?}", track.keyed(culture)));
    }
    crate::game_folder::baseline::hex(&hash.finalize())
}

/// Saves `bytes` as `culture`'s derived file in place of any older one. A cache that can't be written only makes the
/// next build slower.
fn keep(cache: &Path, culture: &str, file: &Path, bytes: &[u8]) {
    if let Ok(entries) = std::fs::read_dir(cache) {
        for e in entries.flatten() {
            let name = e.file_name();
            let older = name
                .to_str()
                .and_then(|n| n.strip_prefix(culture)?.strip_prefix('-'))
                .is_some_and(|rest| !rest.contains('-'));
            if older {
                std::fs::remove_file(e.path()).ok();
            }
        }
    }
    if std::fs::create_dir_all(cache).is_ok() {
        std::fs::write(file, bytes).ok();
    }
}
