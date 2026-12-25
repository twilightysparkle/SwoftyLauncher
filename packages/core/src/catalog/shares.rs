//! Shared profiles: a profile's Addon Browser addons in their load order with their settings, and the settings of the
//! built-in addons, kept by the server under a short code. `https://launcher.swofty.net/p/?<code>` shows one and
//! opens `swofty://profile/<code>` in the launcher. The account that shared a profile updates the code's copy from
//! that profile; anyone else adds it as a profile of their own, and opening the link again brings that one up to date.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::addons::builtin::CORE_ID;
use crate::manifest::{AddonOption, OptionType};
use crate::online::server::api::{Api, ApiError};
use crate::profile::{Profile, ProfileAddon, ShareLink};

pub const SCHEME: &str = "swofty";
pub const PAGE: &str = "https://launcher.swofty.net/p/?";
pub const CODE_LEN: usize = 8;
const ALPHABET: &str = "23456789abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ";
pub const TITLE_MAX: usize = 64;
/// The longest text a shared profile carries as an option's value.
pub const TEXT_MAX: usize = 64;

pub type Options = BTreeMap<String, BTreeMap<String, Value>>;

fn yes() -> bool {
    true
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One addon of a shared profile. `name`, `size` and `listed` come only from the server's copy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub builtin: bool,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing)]
    pub listed: Option<bool>,
    #[serde(default, skip_serializing)]
    pub name: Option<String>,
    #[serde(default, skip_serializing)]
    pub size: Option<u64>,
}

impl Entry {
    fn shared(id: &str, builtin: bool, on: bool, version: Option<String>) -> Self {
        Self {
            id: id.to_owned(),
            builtin,
            on,
            version,
            listed: None,
            name: None,
            size: None,
        }
    }

    /// An Addon Browser addon the server no longer lists, so it can't be downloaded.
    pub fn gone(&self) -> bool {
        !self.builtin && self.listed == Some(false)
    }
}

/// What the launcher sends to share a profile, or to update the shared copy.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub game: String,
    pub title: String,
    pub addons: Vec<Entry>,
    pub options: Options,
    pub shader: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// A shared profile as the server keeps it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Shared {
    pub code: String,
    #[serde(default)]
    pub url: String,
    pub game: String,
    pub title: String,
    #[serde(default)]
    pub owner: Person,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub installs: u64,
    #[serde(default)]
    pub addons: Vec<Entry>,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub shader: Option<String>,
}

impl Shared {
    pub fn link(&self) -> String {
        match self.url.is_empty() {
            true => page_url(&self.code),
            false => self.url.clone(),
        }
    }

    /// The Addon Browser addons of the profile, without the built-in ones.
    pub fn browser_addons(&self) -> impl Iterator<Item = &Entry> {
        self.addons.iter().filter(|e| !e.builtin)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
struct Mine {
    #[serde(default)]
    shares: Vec<Shared>,
}

pub fn page_url(code: &str) -> String {
    format!("{PAGE}{code}")
}

pub fn valid_code(code: &str) -> bool {
    code.len() == CODE_LEN && code.chars().all(|c| ALPHABET.contains(c))
}

fn valid_addon_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    (2..=64).contains(&id.len())
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

/// What the profile `p` shares: its addons that are on, in its load order, and their settings. `builtin` says
/// whether an addon comes with the launcher, which shares its setting whether on or off; `listed` whether the Addon
/// Browser lists an addon for the game; `version` the installed copy's version. The addons that are on but aren't on
/// the Addon Browser are left out, and come back in the second list.
pub fn snapshot<'a>(
    p: &Profile,
    game: &str,
    title: &str,
    builtin: impl Fn(&str) -> bool,
    listed: impl Fn(&str) -> bool,
    version: impl Fn(&str) -> Option<String>,
    declared: impl Fn(&str) -> Option<&'a [AddonOption]>,
) -> (Snapshot, Vec<String>) {
    let mut addons = Vec::new();
    let mut left_out = Vec::new();
    for a in &p.addons {
        if a.id == crate::updates::managed::ID || addons.iter().any(|e: &Entry| e.id == a.id) {
            continue;
        }
        if a.id == CORE_ID || builtin(&a.id) {
            addons.push(Entry::shared(&a.id, true, a.enabled || a.id == CORE_ID, None));
        } else if !a.enabled {
            continue;
        } else if listed(&a.id) {
            addons.push(Entry::shared(&a.id, false, true, version(&a.id)));
        } else {
            left_out.push(a.id.clone());
        }
    }
    let options = addons
        .iter()
        .filter_map(|e| {
            let values = shareable_values(p.options.get(&e.id)?, declared(&e.id));
            (!values.is_empty()).then(|| (e.id.clone(), values))
        })
        .collect();
    let shader = p
        .shader
        .clone()
        .filter(|s| shader_addon(s).is_some_and(|id| addons.iter().any(|e| !e.builtin && e.id == id)));
    let snapshot = Snapshot {
        game: game.to_owned(),
        title: title_of(title),
        addons,
        options,
        shader,
    };
    (snapshot, left_out)
}

/// Whether the value `value` of an addon's option `key` goes into a shared profile, or comes from one: an option not
/// named like a secret, with a value a player picks. With the addon's manifest options, `declared`, only an option the
/// manifest declares and doesn't hide (a hidden one holds state, such as a room's address), with a value of its type:
/// a toggle's true or false, a slider's number, one of a choice's values or a short text. Without them, as for an addon
/// still to download, any true or false, number or short text; the server checks those against the addon's latest
/// manifest. A short text holds no path, which could name the player's user folder.
pub fn shareable(key: &str, value: &Value, declared: Option<&[AddonOption]>) -> bool {
    if crate::diagnostics::send_logs::secret_name(key) {
        return false;
    }
    let Some(spec) = declared else {
        return match value {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(s) => short_text(s),
            _ => false,
        };
    };
    spec.iter().find(|o| o.id == key).is_some_and(|o| {
        !o.hidden
            && match (o.kind, value) {
                (OptionType::Toggle, Value::Bool(_)) | (OptionType::Slider, Value::Number(_)) => true,
                (OptionType::Choice, Value::String(s)) => o.values.iter().any(|c| c.value == *s),
                (OptionType::Text, Value::String(s)) => short_text(s),
                _ => false,
            }
    })
}

fn short_text(s: &str) -> bool {
    s.chars().count() <= TEXT_MAX && !s.chars().any(|c| c.is_control() || c == '/' || c == '\\')
}

fn shareable_values(
    values: &BTreeMap<String, Value>,
    declared: Option<&[AddonOption]>,
) -> BTreeMap<String, Value> {
    values
        .iter()
        .filter(|(k, v)| shareable(k, v, declared))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn shader_addon(shader: &str) -> Option<&str> {
    shader.strip_prefix("addon:")?.split_once('/').map(|(id, _)| id)
}

/// `title` as the server keeps it: one space between words, at most [`TITLE_MAX`] characters.
pub fn title_of(title: &str) -> String {
    let joined = title.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(TITLE_MAX).collect()
}

/// Whether a snapshot holds anything the server takes: at least one addon.
pub fn worth_sharing(s: &Snapshot) -> bool {
    s.addons.iter().any(|e| !e.builtin)
}

/// Gives `p` the shared profile: its addons on in its order after the core, with its settings and shader, and every
/// other addon `p` lists off after them, keeping its own settings. `builtin` says whether an addon comes with this
/// launcher: a built-in one of the share that this launcher doesn't have is left out. An Addon Browser addon the
/// server no longer lists goes in only when `installed` has it. Only the settings [`shareable`] takes come in, checked
/// against `declared`, the manifest options of an addon installed here; a shareable setting the share leaves out goes
/// back to its default, and the player's own settings that are never shared, such as a key or a room's state, stay.
pub fn apply<'a>(
    p: &mut Profile,
    shared: &Shared,
    builtin: impl Fn(&str) -> bool,
    installed: impl Fn(&str) -> bool,
    declared: impl Fn(&str) -> Option<&'a [AddonOption]>,
) {
    let taken: Vec<&Entry> = shared
        .addons
        .iter()
        .filter(|e| e.id != crate::updates::managed::ID && valid_addon_id(&e.id))
        .filter(|e| match e.builtin {
            true => e.id == CORE_ID || builtin(&e.id),
            false => !e.gone() || installed(&e.id),
        })
        .collect();
    let mut addons: Vec<ProfileAddon> = Vec::new();
    for e in &taken {
        if addons.iter().any(|a| a.id == e.id) {
            continue;
        }
        let unknown = p
            .addons
            .iter()
            .find(|a| a.id == e.id)
            .map(|a| a.unknown.clone())
            .unwrap_or_default();
        addons.push(ProfileAddon {
            id: e.id.clone(),
            enabled: e.on || e.id == CORE_ID,
            unknown,
        });
    }
    for a in p.addons.drain(..) {
        if addons.iter().any(|b| b.id == a.id) {
            continue;
        }
        let keep = a.id == CORE_ID || builtin(&a.id) || a.id == crate::updates::managed::ID;
        addons.push(ProfileAddon {
            enabled: a.enabled && keep,
            ..a
        });
    }
    p.addons = addons;
    for e in &taken {
        let spec = declared(&e.id);
        let mut values: BTreeMap<String, Value> = p
            .options
            .remove(&e.id)
            .unwrap_or_default()
            .into_iter()
            .filter(|(k, v)| !shareable(k, v, spec))
            .collect();
        if let Some(from) = shared.options.get(&e.id) {
            values.extend(shareable_values(from, spec));
        }
        if !values.is_empty() {
            p.options.insert(e.id.clone(), values);
        }
    }
    p.shader = shared
        .shader
        .clone()
        .filter(|s| shader_addon(s).is_some_and(|id| taken.iter().any(|e| !e.builtin && e.id == id)));
    p.share = Some(ShareLink {
        code: shared.code.clone(),
        mine: false,
        title: shared.title.clone(),
    });
    p.normalise();
}

/// A profile name for `title` that `taken` doesn't hold: its letters and digits, words joined by `-`.
pub fn profile_name(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut base = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let mut base: String = base.trim_end_matches('-').chars().take(32).collect();
    base = base.trim_end_matches('-').to_owned();
    if base.is_empty() || base == crate::profile::VANILLA {
        base = "shared".to_owned();
    }
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken(name))
        .expect("an unused number")
}

/// The page a `swofty://` link asks the launcher to open, as `--open=` names pages: `share:<code>` for
/// `swofty://profile/<code>`, `addon:<id>` for `swofty://addon/<id>`, and `game-addon:<game>:<id>` for one with
/// `?game=<game>`. Anything else opens nothing.
pub fn page_of_link(link: &str) -> Option<String> {
    let link = link.trim();
    let (scheme, rest) = link.split_once(':')?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let rest = rest.split('#').next().unwrap_or_default().trim_end_matches('/');
    let game = query
        .split('#')
        .next()
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("game="))
        .and_then(crate::game::GameId::parse);
    let (kind, value) = rest.split_once('/')?;
    match kind.to_ascii_lowercase().as_str() {
        "profile" | "p" if valid_code(value) => Some(format!("share:{value}")),
        "addon" if valid_addon_id(value) => Some(match game {
            Some(game) => format!("game-addon:{}:{value}", game.id()),
            None => format!("addon:{value}"),
        }),
        _ => None,
    }
}

/// Whether the program was started with a `swofty:` link, even one that opens nothing.
pub fn has_link(args: &[String]) -> bool {
    args.iter().any(|a| is_link(a))
}

/// Whether `arg` is a `swofty:` link, even one that opens nothing.
pub fn is_link(arg: &str) -> bool {
    arg.trim()
        .split_once(':')
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case(SCHEME))
}

/// The page of the last `swofty://` link among the program's arguments.
pub fn link_arg(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter().filter_map(|a| page_of_link(&a)).last()
}

fn path(code: &str) -> String {
    format!("/v1/shares/{code}")
}

/// The shared profile `code`, with the signed-in `token` when there is one.
pub fn fetch(code: &str, token: Option<&str>) -> Result<Shared, ApiError> {
    if !valid_code(code) {
        return Err(ApiError::network(format!("{code} is not a shared profile code")));
    }
    Api::new(token.unwrap_or_default()).get_json(&path(code))
}

pub fn create(token: &str, snapshot: &Snapshot) -> Result<Shared, ApiError> {
    let body = serde_json::to_value(snapshot).map_err(|e| ApiError::network(e.to_string()))?;
    Api::new(token).call_json("POST", "/v1/shares", Some(&body))
}

pub fn replace(token: &str, code: &str, snapshot: &Snapshot) -> Result<Shared, ApiError> {
    let body = serde_json::to_value(snapshot).map_err(|e| ApiError::network(e.to_string()))?;
    Api::new(token).call_json("PUT", &path(code), Some(&body))
}

pub fn remove(token: &str, code: &str) -> Result<(), ApiError> {
    Api::new(token)
        .call_json::<Value>("DELETE", &path(code), None)
        .map(drop)
}

/// The profiles the signed-in account shares.
pub fn mine(token: &str) -> Result<Vec<Shared>, ApiError> {
    Api::new(token).get_json::<Mine>("/v1/shares").map(|m| m.shares)
}

/// Counts this install of the shared profile `code` once per connection.
pub fn installed(code: &str) -> Result<(), ApiError> {
    Api::new("")
        .call_json::<Value>("POST", &format!("{}/installed", path(code)), None)
        .map(drop)
}

#[cfg(test)]
#[path = "shares_tests.rs"]
mod tests;
