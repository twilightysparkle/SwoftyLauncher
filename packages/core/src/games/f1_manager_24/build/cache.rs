//! What a build depends on, hashed, so a Play whose inputs haven't changed places the last build again: the
//! launcher version, the game's base containers, the core's files, the registries' schemas, the player's picks and
//! each addon on with its version, options, native capabilities, folder and files.

use std::path::Path;

use sha2::{Digest, Sha256};

use super::addons::OnAddon;

/// Raised when the build's output changes for the same inputs.
const SCHEMA: u32 = 7;

fn files(hash: &mut Sha256, dir: &Path) {
    for (rel, path) in super::ui::files_under(dir) {
        let meta = std::fs::metadata(&path).ok();
        let size = meta.as_ref().map_or(0, |m| m.len());
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        hash.update(format!("{rel}\0{size}\0{modified}\n"));
    }
}

/// The hash of a build's inputs; `extra` is what else the std lib brings, such as its schemas and the player's picks.
pub fn inputs(stock: &str, core: Option<&Path>, extra: &str, on: &[OnAddon]) -> String {
    let mut hash = Sha256::new();
    hash.update(format!(
        "schema {SCHEMA}\nlauncher {}\n",
        env!("CARGO_PKG_VERSION")
    ));
    hash.update(format!("stock {stock}\n"));
    match core {
        Some(dir) => {
            hash.update("core\n");
            files(&mut hash, dir);
        }
        None => hash.update("no core\n"),
    }
    hash.update(format!("std {extra}\n"));
    for a in on {
        hash.update(format!(
            "addon {}\0{}\0{:?}\0{:?}\0{}\0{}\0{:?}\n",
            a.id,
            a.version,
            a.kinds,
            a.entry,
            serde_json::Value::Array(a.option_list.clone()),
            serde_json::Value::Object(a.saved.clone()),
            a.native
        ));
        hash.update(format!("in {}\n", a.dir.display()));
        files(&mut hash, &a.dir);
    }
    crate::game_folder::baseline::hex(&hash.finalize())
}
