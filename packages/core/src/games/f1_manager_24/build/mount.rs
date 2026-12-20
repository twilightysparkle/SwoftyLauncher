//! The order the game mounts pak files in, as F1Manager24.exe (Steam 1.11.0, Unreal 5.1) works it out: of two paks
//! that hold the same file, the one with the higher order wins.
//!
//! `FPakPlatformFile::GetPakOrderFromPakFilePath` (exe+0x3d6c9e0) gives the folder's base: 4 for a pak in
//! `Content/Paks/` named `F1Manager24-*`, 3 for any other pak under `Content/Paks/`, 2 for the engine's content, 1 for
//! `Saved/Paks/`. `FPakPlatformFile::Mount` (the `_P.pak` test at exe+0x3d73198) adds 100 times the chunk version to a
//! name that ends in `_P.pak`: one more than the number between its last two `_` when that number is 1 or more, else 1.
//! So `x_P.pak` in `Saved/Paks/` is 101 and the same name in `Content/Paks/` is 103: a player's pak in the game folder
//! wins over ours in `Saved/Paks/` unless ours has a higher chunk version. Two paks with the same order mount in
//! descending path order, so the greater path wins.

use std::cmp::Ordering;

/// The folder a pak is in, which gives its base order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Folder {
    /// `Paks/` in the game's own `Saved` folder.
    Saved,
    /// `F1Manager24/Content/Paks/` in the game folder, with its subfolders such as `~mods/`.
    Content,
}

/// The project name the game gives the paks of its own that come first.
const PROJECT_PREFIX: &str = "f1manager24-";
/// The ending of a patch pak, which goes up the order by its chunk version.
const PATCH: &str = "_p.pak";

impl Folder {
    /// The base order of the pak at `rel` below this folder.
    fn base(self, rel: &str) -> u64 {
        match self {
            Folder::Saved => 1,
            Folder::Content if rel.to_ascii_lowercase().starts_with(PROJECT_PREFIX) => 4,
            Folder::Content => 3,
        }
    }

    /// Where the player finds the folder.
    pub fn label(self) -> &'static str {
        match self {
            Folder::Saved => "Saved/Paks",
            Folder::Content => "Content/Paks",
        }
    }
}

/// Whether `s` is a number to the engine's `FString::IsNumeric`: a sign, then digits with at most one `.`.
fn numeric(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    digits.chars().filter(|&c| c == '.').count() <= 1
        && digits.chars().all(|c| c == '.' || c.is_ascii_digit())
}

/// The leading integer of `s`, as `atoi` reads it, saturated.
fn atoi(s: &str) -> i64 {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let mut n: i64 = 0;
    for c in digits.chars().take_while(char::is_ascii_digit) {
        n = (n * 10 + i64::from(c as u8 - b'0')).min(i64::from(i32::MAX));
    }
    sign * n
}

/// The chunk version of a pak named `name` that ends in `_P.pak`: the number between its last two `_` plus one when
/// that number is 1 or more, else 1.
pub fn chunk_version(name: &str) -> u64 {
    let stem = name
        .get(..name.len().saturating_sub(PATCH.len()))
        .unwrap_or_default();
    let Some((_, version)) = stem.rsplit_once('_') else {
        return 1;
    };
    match numeric(version) && atoi(version) >= 1 {
        true => atoi(version) as u64 + 1,
        false => 1,
    }
}

/// The mount order of the pak at `rel` (a `/`-separated path) below `folder`.
pub fn order(folder: Folder, rel: &str) -> u64 {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let patch = name.to_ascii_lowercase().ends_with(PATCH);
    folder.base(rel) + if patch { 100 * chunk_version(name) } else { 0 }
}

/// Of two paks at `a` and `b` with their orders, the one whose files win first: the higher order, then the greater
/// path, case aside.
pub fn wins(a: (u64, &str), b: (u64, &str)) -> Ordering {
    a.0.cmp(&b.0)
        .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
}
