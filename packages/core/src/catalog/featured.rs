//! The week's featured picks: the modpacks and addons the registry puts first on Discover until the week ends.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{CACHE_DIR, CATALOG_LIMIT, TIMEOUT, Trouble, base_url, epoch, get};

pub const FILE: &str = "featured.json";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Featured {
    /// When the week ends and new picks are made, in unix seconds.
    pub end: i64,
    pub modpacks: Vec<String>,
    pub addons: Vec<String>,
}

impl Featured {
    pub fn is_empty(&self) -> bool {
        self.modpacks.is_empty() && self.addons.is_empty()
    }
}

/// The ids of a list, each given as itself or as an object with an `id`; anything else is left out.
fn ids(list: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in list.and_then(Value::as_array).into_iter().flatten() {
        let id = v.as_str().or_else(|| v.get("id").and_then(Value::as_str));
        if let Some(id) = id.filter(|i| !i.is_empty())
            && !out.iter().any(|o| o == id)
        {
            out.push(id.to_owned());
        }
    }
    out
}

/// A `/v1/featured` answer; `None` when it doesn't say when its week ends.
pub fn parse(text: &str) -> Option<Featured> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(Featured {
        end: v.get("week")?.get("end")?.as_str().and_then(epoch)?,
        modpacks: ids(v.get("modpacks")),
        addons: ids(v.get("addons")),
    })
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(CACHE_DIR).join(FILE)
}

pub fn cached(root: &Path) -> Option<Featured> {
    std::fs::read_to_string(cache_path(root))
        .ok()
        .and_then(|t| parse(&t))
}

/// The registry's F1 25 picks of this week, saved for the next start.
pub fn fetch(root: &Path) -> Result<Featured, Trouble> {
    let url = format!("{}/v1/featured?game=f1_25", base_url());
    let text = get(&url, TIMEOUT)?
        .with_config()
        .limit(CATALOG_LIMIT)
        .read_to_string()
        .map_err(|e| Trouble::Failed(format!("{url}: {e}")))?;
    let featured = parse(&text).ok_or_else(|| Trouble::Failed(format!("{url}: not the featured picks")))?;
    let path = cache_path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("swofty-core: could not save the featured picks: {e}");
    }
    Ok(featured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ids_of_modpacks_and_addons_in_order() {
        let text = r#"{"week":{"start":"1970-01-01T00:00:00Z","end":"1970-01-02T00:00:00Z","new":1},
            "modpacks":["swofty-seasons","realistic-addons",7,"swofty-seasons"],
            "addons":[{"id":"a.one","name":"One"},{"name":"no id"},"a.two",null],
            "extra":true}"#;
        let f = parse(text).unwrap();
        assert_eq!(f.end, 86_400);
        assert_eq!(f.modpacks, ["swofty-seasons", "realistic-addons"]);
        assert_eq!(f.addons, ["a.one", "a.two"]);
    }

    #[test]
    fn missing_lists_are_empty_and_a_week_without_an_end_is_nothing() {
        let f = parse(r#"{"week":{"end":"2027-01-04T00:00:00Z"},"modpacks":null}"#).unwrap();
        assert!(f.is_empty());
        assert_eq!(parse(r#"{"modpacks":["a"]}"#), None);
        assert_eq!(parse(r#"{"week":{"end":3}}"#), None);
        assert_eq!(parse("nope"), None);
    }
}
