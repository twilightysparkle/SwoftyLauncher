//! Job files (`<data>/render/jobs/<addon>/<job>.json`), written by the core and read here as untrusted input.

use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Paths;

pub const MAX_BYTES: u64 = 64 * 1024;
/// The longest path inside an add-on the page may ask for.
pub const MAX_PATH: usize = 1024;
pub const MAX_ADDON: usize = 128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    addon: String,
    job: String,
    page: String,
    input: serde_json::Value,
}

/// A job that passed every check: its page is a file inside its add-on's installed folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub addon: String,
    pub id: String,
    /// The page, relative to `root`, `/`-separated.
    pub page: String,
    /// The add-on's folder, with symlinks resolved.
    pub root: PathBuf,
    pub input: serde_json::Value,
}

/// A job file found in the jobs folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub addon: String,
    pub id: String,
    pub file: PathBuf,
    pub requested: SystemTime,
}

/// `[a-z0-9]{32}`.
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// An add-on id that is safe as one path component: letters, digits, `.`, `-` and `_`, not starting with `.`.
pub fn valid_addon(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ADDON
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// The longest page path the core writes.
pub const MAX_PAGE: usize = 240;

/// A page path as the core writes it: at most 240 bytes of `[A-Za-z0-9._/-]`, and a [`valid_relative`] path.
pub fn valid_page(page: &str) -> bool {
    page.len() <= MAX_PAGE
        && page
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
        && valid_relative(page)
}

/// A relative, `/`-separated path with no `..`, `.`, empty part, backslash, colon or NUL, and not absolute.
pub fn valid_relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The file `relative` names inside `root`, symlinks resolved, or `None` when it is missing, not a file, or
/// resolves outside `root`. `root` must already be canonical.
pub fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    if !valid_relative(relative) {
        return None;
    }
    let path = std::fs::canonicalize(join(root, relative)).ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

/// `root` with `relative`'s `/`-separated parts pushed one by one, as a Windows verbatim (`\\?\`) root needs.
pub fn join(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(relative.split('/'));
    path
}

/// Every job file under the jobs folder whose add-on folder and file name are valid. Other files (the core's
/// `.json.part`, state files) are skipped.
pub fn scan(paths: &Paths) -> Vec<Found> {
    let mut found = Vec::new();
    let Ok(addons) = std::fs::read_dir(paths.jobs()) else {
        return found;
    };
    for addon in addons.flatten() {
        let Some(name) = addon.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid_addon(&name) || !addon.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(addon.path()) else {
            continue;
        };
        for file in files.flatten() {
            let Some(id) = file
                .file_name()
                .to_str()
                .and_then(|f| f.strip_suffix(".json"))
                .map(str::to_owned)
            else {
                continue;
            };
            if !valid_id(&id) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(file.path()) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            found.push(Found {
                addon: name.clone(),
                id,
                file: file.path(),
                requested: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    found.sort_by(|a, b| (a.requested, &a.addon, &a.id).cmp(&(b.requested, &b.addon, &b.id)));
    found
}

/// Reads and checks the job in `found`. `addons` gives the folder of an add-on that is installed and enabled in
/// the running profile. The error is the short reason the state file gives.
pub fn load(found: &Found, addons: &dyn Fn(&str) -> Option<PathBuf>) -> Result<Job, String> {
    let meta = std::fs::symlink_metadata(&found.file).map_err(|e| format!("can't read the job file: {e}"))?;
    if !meta.is_file() {
        return Err("the job file is not a file".into());
    }
    if meta.len() > MAX_BYTES {
        return Err("the job file is over 64 KiB".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&found.file)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("can't read the job file: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("the job file is over 64 KiB".into());
    }
    let file: File = serde_json::from_slice(&bytes).map_err(|e| short(&format!("bad job file: {e}")))?;
    if file.version != 1 {
        return Err(format!("job version {} is not supported", file.version));
    }
    if file.job != found.id {
        return Err("the job id differs from its file name".into());
    }
    if file.addon != found.addon {
        return Err("the add-on differs from its folder".into());
    }
    if !valid_page(&file.page) {
        return Err("the page path is not allowed".into());
    }
    let folder = addons(&file.addon).ok_or("the add-on is not installed and enabled")?;
    let root = std::fs::canonicalize(folder).map_err(|_| "the add-on's folder is missing")?;
    let page_path = std::fs::canonicalize(join(&root, &file.page)).map_err(|_| "the page is missing")?;
    if !page_path.starts_with(&root) {
        return Err("the page is outside the add-on's folder".into());
    }
    if !page_path.is_file() {
        return Err("the page is not a file".into());
    }
    Ok(Job {
        addon: file.addon,
        id: file.job,
        page: file.page,
        root,
        input: file.input,
    })
}

/// `text` cut to 200 characters.
pub fn short(text: &str) -> String {
    match text.char_indices().nth(200) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::collections::HashMap;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const ADDON: &str = "swofty.f1-broadcast-overlay";

    struct Fixture {
        dir: TempDir,
        paths: Paths,
        addons: HashMap<String, PathBuf>,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = TempDir::new(name);
            let paths = Paths::new(dir.path().join("data"));
            let addon = paths.data.join("addons").join(ADDON);
            std::fs::create_dir_all(addon.join("web/f1tools")).unwrap();
            std::fs::write(addon.join("web/f1tools/index.html"), "<!doctype html>").unwrap();
            std::fs::create_dir_all(paths.job_dir(ADDON)).unwrap();
            let addons = HashMap::from([(ADDON.to_owned(), addon)]);
            Self { dir, paths, addons }
        }

        fn write(&self, text: &str) -> Found {
            let file = self.paths.job_file(ADDON, ID);
            std::fs::write(&file, text).unwrap();
            scan(&self.paths).into_iter().find(|f| f.file == file).unwrap()
        }

        fn job(&self, page: &str) -> String {
            serde_json::json!({"version": 1, "addon": ADDON, "job": ID, "page": page, "input": {"a": [1, 2]}})
                .to_string()
        }

        fn load(&self, found: &Found) -> Result<Job, String> {
            load(found, &|id| self.addons.get(id).cloned())
        }
    }

    #[test]
    fn a_good_job_loads_with_its_resolved_folder() {
        let f = Fixture::new("job-good");
        let found = f.write(&f.job("web/f1tools/index.html"));
        let job = f.load(&found).unwrap();
        assert_eq!(job.page, "web/f1tools/index.html");
        assert_eq!(job.input, serde_json::json!({"a": [1, 2]}));
        assert_eq!(job.root, std::fs::canonicalize(&f.addons[ADDON]).unwrap());
    }

    #[test]
    fn ids_are_32_lowercase_letters_or_digits() {
        assert!(valid_id(ID));
        assert!(valid_id("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"));
        for bad in [
            "",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789ABCDEF0123456789abcdef",
            "../456789abcdef0123456789abcdef0",
            "0123456789abcdef0123456789abcd.f",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn addon_ids_are_one_safe_path_component() {
        assert!(valid_addon(ADDON));
        assert!(valid_addon("jonno.adelaide_street-circuit"));
        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "a/b",
            "a\\b",
            "c:x",
            "a b",
            &"x".repeat(129),
        ] {
            assert!(!valid_addon(bad), "{bad}");
        }
    }

    #[test]
    fn page_paths_stay_relative_and_inside() {
        for good in ["index.html", "web/f1tools/index.html", "a.b/c..d/e"] {
            assert!(valid_relative(good), "{good}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "web/../../x",
            "web/./index.html",
            "web//index.html",
            "web/",
            "web\\index.html",
            "C:/Windows/win.ini",
            "C:index.html",
            "index.html:stream",
            "a\0b",
            "..",
            ".",
        ] {
            assert!(!valid_relative(bad), "{bad:?}");
        }
        assert!(!valid_relative(&"a/".repeat(600)));
    }

    #[test]
    fn a_page_path_is_what_the_core_writes() {
        assert!(valid_page("web/f1tools/index-2_b.html"));
        let longest = format!("{}.html", "a".repeat(MAX_PAGE - 5));
        assert!(valid_page(&longest));
        assert!(!valid_page(&format!("a{longest}")));
        for bad in [
            "web/a b.html",
            "web/a%2e.html",
            "web/a?.html",
            "web/a#b",
            "web/ä.html",
            "../a.html",
            "a//b",
        ] {
            assert!(!valid_page(bad), "{bad:?}");
        }
    }

    #[test]
    fn traversal_and_absolute_pages_are_refused() {
        let f = Fixture::new("job-traversal");
        std::fs::write(f.paths.data.join("addons/secret.txt"), "no").unwrap();
        for page in [
            "../secret.txt",
            "web/../../secret.txt",
            "/etc/hosts",
            "web\\f1tools\\index.html",
            "C:/Windows/win.ini",
            "web/f1tools/index.html?x=1",
            "web/f1 tools/index.html",
            "web/f1tools/índex.html",
        ] {
            let found = f.write(&f.job(page));
            assert_eq!(
                f.load(&found),
                Err("the page path is not allowed".into()),
                "{page}"
            );
        }
        let found = f.write(&f.job("web/f1tools/missing.html"));
        assert_eq!(f.load(&found), Err("the page is missing".into()));
        let found = f.write(&f.job("web/f1tools"));
        assert_eq!(f.load(&found), Err("the page is not a file".into()));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_addon_is_refused() {
        let f = Fixture::new("job-symlink");
        let outside = f.dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("page.html"), "x").unwrap();
        let web = f.addons[ADDON].join("web");
        std::os::unix::fs::symlink(outside.join("page.html"), web.join("file-link.html")).unwrap();
        std::os::unix::fs::symlink(outside, web.join("dir-link")).unwrap();
        for page in ["web/file-link.html", "web/dir-link/page.html"] {
            let found = f.write(&f.job(page));
            assert_eq!(
                f.load(&found),
                Err("the page is outside the add-on's folder".into()),
                "{page}"
            );
        }
        let root = std::fs::canonicalize(&f.addons[ADDON]).unwrap();
        assert_eq!(inside(&root, "web/dir-link/page.html"), None);
        assert_eq!(inside(&root, "web/file-link.html"), None);
        std::os::unix::fs::symlink(web.join("f1tools/index.html"), web.join("inner.html")).unwrap();
        let found = f.write(&f.job("web/inner.html"));
        assert!(
            f.load(&found).is_ok(),
            "a link that stays inside the add-on is fine"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_symlink_out_of_the_addon_is_refused_where_symlinks_can_be_made() {
        let f = Fixture::new("job-symlink");
        let outside = f.dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("page.html"), "x").unwrap();
        let web = f.addons[ADDON].join("web");
        if std::os::windows::fs::symlink_dir(outside, web.join("dir-link")).is_err() {
            eprintln!("this account can't make symlinks; skipped");
            return;
        }
        let found = f.write(&f.job("web/dir-link/page.html"));
        assert_eq!(
            f.load(&found),
            Err("the page is outside the add-on's folder".into())
        );
    }

    /// Any account can make a junction, so this one never skips.
    #[cfg(windows)]
    #[test]
    fn a_junction_out_of_the_addon_is_refused() {
        let f = Fixture::new("job-junction");
        let outside = f.dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("page.html"), "x").unwrap();
        let web = f.addons[ADDON].join("web");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(web.join("junction"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(web.join("junction/page.html").is_file(), "the junction works");
        let found = f.write(&f.job("web/junction/page.html"));
        assert_eq!(
            f.load(&found),
            Err("the page is outside the add-on's folder".into())
        );
        let root = std::fs::canonicalize(&f.addons[ADDON]).unwrap();
        assert_eq!(inside(&root, "web/junction/page.html"), None);
    }

    #[test]
    fn an_addon_that_is_not_enabled_or_another_addons_name_is_refused() {
        let f = Fixture::new("job-addon");
        let found = f.write(&f.job("web/f1tools/index.html"));
        assert_eq!(
            load(&found, &|_| None),
            Err("the add-on is not installed and enabled".into())
        );
        let other = serde_json::json!({"version": 1, "addon": "someone.else", "job": ID, "page": "index.html", "input": {}});
        let found = f.write(&other.to_string());
        assert_eq!(f.load(&found), Err("the add-on differs from its folder".into()));
    }

    #[test]
    fn unknown_fields_bad_versions_and_wrong_ids_are_refused() {
        let f = Fixture::new("job-fields");
        let extra = serde_json::json!({"version": 1, "addon": ADDON, "job": ID, "page": "web/f1tools/index.html", "input": {}, "root": "/"});
        let found = f.write(&extra.to_string());
        assert!(
            f.load(&found)
                .unwrap_err()
                .starts_with("bad job file: unknown field `root`")
        );
        let v2 = serde_json::json!({"version": 2, "addon": ADDON, "job": ID, "page": "web/f1tools/index.html", "input": {}});
        let found = f.write(&v2.to_string());
        assert_eq!(f.load(&found), Err("job version 2 is not supported".into()));
        let other_id = serde_json::json!({"version": 1, "addon": ADDON, "job": "f".repeat(32), "page": "web/f1tools/index.html", "input": {}});
        let found = f.write(&other_id.to_string());
        assert_eq!(
            f.load(&found),
            Err("the job id differs from its file name".into())
        );
        let found = f.write("{\"version\": 1");
        assert!(f.load(&found).unwrap_err().starts_with("bad job file"));
    }

    #[test]
    fn a_job_over_64_kib_is_refused() {
        let f = Fixture::new("job-size");
        let pad = "x".repeat(MAX_BYTES as usize);
        let big = serde_json::json!({"version": 1, "addon": ADDON, "job": ID, "page": "web/f1tools/index.html", "input": pad});
        let found = f.write(&big.to_string());
        assert_eq!(f.load(&found), Err("the job file is over 64 KiB".into()));
        let fits = serde_json::json!({"version": 1, "addon": ADDON, "job": ID, "page": "web/f1tools/index.html", "input": "x".repeat(60_000)});
        let found = f.write(&fits.to_string());
        assert!(f.load(&found).is_ok());
    }

    #[test]
    fn the_scan_skips_bad_names_and_part_files_and_sorts_oldest_first() {
        let f = Fixture::new("job-scan");
        let dir = f.paths.job_dir(ADDON);
        std::fs::write(dir.join(format!("{ID}.json.part")), "{}").unwrap();
        std::fs::write(dir.join(format!("{ID}.state")), "{}").unwrap();
        std::fs::write(dir.join("BAD.json"), "{}").unwrap();
        std::fs::create_dir_all(f.paths.jobs().join(".hidden")).unwrap();
        std::fs::write(f.paths.jobs().join(".hidden").join(format!("{ID}.json")), "{}").unwrap();
        assert!(scan(&f.paths).is_empty());
        let second = "1".repeat(32);
        std::fs::write(dir.join(format!("{second}.json")), "{}").unwrap();
        std::fs::write(dir.join(format!("{ID}.json")), "{}").unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(dir.join(format!("{second}.json")))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let ids: Vec<String> = scan(&f.paths).into_iter().map(|f| f.id).collect();
        assert_eq!(ids, [second, ID.to_owned()]);
    }

    #[test]
    fn short_cuts_long_reasons() {
        assert_eq!(short("abc"), "abc");
        let long = "é".repeat(300);
        assert_eq!(short(&long).chars().count(), 201);
    }
}
