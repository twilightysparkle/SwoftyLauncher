//! SWOFTY_PIPELINE: a hash of the sources that decide what a profile build
//! writes, so a build made by one launcher release is reused by the next
//! when neither changed how builds are made. It covers this crate's sources
//! except the modules that never shape a build, the formats, addon API and
//! line thinning crates, the data files they embed, and the versions of every dependency
//! outside this workspace.

use std::path::{Path, PathBuf};

/// Paths under `src` that don't decide what a build writes. The build fails when one is gone, so the
/// list cannot drift from the tree.
const UNRELATED: &[&str] = &[
    "catalog",
    "diagnostics",
    "install",
    "online/modules",
    "online/timetrial",
    "session",
    "games/f1_25/loader_check",
    "games/f1_25/offline",
    "games/f1_25/testsuite",
];

/// Files outside the source trees that the build embeds.
const DATA: &[&str] = &[
    "../../addons/swoftymod/swofty.json",
    "../../addons/swoftymod/db/core.json",
    "../../addons/swoftymod/startup_intro/ops.json",
    "../../addons/swoftymod/startup_intro/cm_f1_sting.bk2",
    "../../tools/gamedb/catalog/keys.tsv.gz",
    "../../tools/gamedb/catalog/tables.tsv",
    "../../tools/uicatalog/catalog.json",
    "../../re/db/ui/loader_rules.json",
];

fn files(dir: &Path, skip: &[PathBuf], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if skip.contains(&path) {
            continue;
        }
        if path.is_dir() {
            files(&path, skip, out);
        } else {
            out.push(path);
        }
    }
}

const LIBRARY: &str = "../../addons/swoftymod/shaders";

fn library_table(root: &Path, paths: &[PathBuf]) -> String {
    let base = root.join(LIBRARY);
    let mut out = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for path in paths {
        let Ok(rel) = path.strip_prefix(&base) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let abs = path.canonicalize().unwrap_or_else(|_| path.clone());
        out.push_str(&format!(
            "    ({rel:?}, include_bytes!({:?})),\n",
            abs.to_string_lossy()
        ));
    }
    out.push_str("];\n");
    out
}

fn fnv(hash: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *hash ^= u64::from(*b);
        *hash = hash.wrapping_mul(0x100_0000_01b3);
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let mut paths = Vec::new();
    let skip: Vec<PathBuf> = UNRELATED.iter().map(|p| root.join("src").join(p)).collect();
    for p in &skip {
        assert!(
            p.exists(),
            "{} is listed as unrelated to builds and is gone",
            p.display()
        );
    }
    files(&root.join("src"), &skip, &mut paths);
    for krate in ["../formats/src", "../addon-api/src", "../line-thinning/src"] {
        files(&root.join(krate), &[], &mut paths);
    }
    paths.extend(DATA.iter().map(|d| root.join(d)));
    let mut library = Vec::new();
    files(&root.join(LIBRARY), &[], &mut library);
    library.sort();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    std::fs::write(out_dir.join("shader_library.rs"), library_table(&root, &library))
        .expect("writes the shader library table");
    paths.extend(library);
    paths.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for path in &paths {
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        fnv(&mut hash, rel.as_bytes());
        let text = std::fs::read(path).unwrap_or_default();
        let text = String::from_utf8(text.clone())
            .map(|t| t.replace("\r\n", "\n").into_bytes())
            .unwrap_or(text);
        fnv(&mut hash, &text);
    }
    let lock = std::fs::read_to_string(root.join("../../Cargo.lock")).unwrap_or_default();
    for block in lock.split("\n\n").filter(|b| !b.contains("name = \"swofty")) {
        fnv(&mut hash, block.as_bytes());
    }
    println!("cargo:rustc-env=SWOFTY_PIPELINE={hash:016x}");
    for dir in [
        "src",
        "../formats/src",
        "../addon-api/src",
        "../line-thinning/src",
        "../../Cargo.lock",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(dir).display());
    }
    for d in DATA.iter().chain(&[LIBRARY]) {
        println!("cargo:rerun-if-changed={}", root.join(d).display());
    }
}
