//! The registry's publishers: the Discord accounts that publish addons. The
//! catalog groups by them, not by the free-text manifest author, which anyone
//! can set to anything.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{
    Addon, CACHE_DIR, CATALOG_LIMIT, Publisher, PublisherKind, TIMEOUT, Trouble, base_url, get, or_default,
};

pub const CREATORS_FILE: &str = "publishers.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Link {
    #[serde(default, deserialize_with = "or_default")]
    pub label: String,
    #[serde(default, deserialize_with = "or_default")]
    pub url: String,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Totals {
    #[serde(default)]
    pub addons: u64,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub downloads_30d: u64,
    #[serde(default)]
    pub stars: u64,
}

/// A publisher as the registry lists them, with their totals.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Creator {
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub bio: String,
    #[serde(default, deserialize_with = "or_default")]
    pub joined: String,
    #[serde(default)]
    pub addons: u64,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub downloads_30d: u64,
    #[serde(default)]
    pub stars: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub kind: PublisherKind,
    /// Who is in a group, its owner first.
    #[serde(default, deserialize_with = "or_default")]
    pub members: Vec<Publisher>,
}

fn avatars_of(people: &[Publisher]) -> impl Iterator<Item = &String> {
    people.iter().filter_map(|p| p.avatar.as_ref())
}

impl Creator {
    /// Every picture the entry names.
    pub fn pictures(&self) -> impl Iterator<Item = &String> {
        self.avatar.iter().chain(avatars_of(&self.members))
    }

    pub fn totals(&self) -> Totals {
        Totals {
            addons: self.addons,
            downloads: self.downloads,
            downloads_30d: self.downloads_30d,
            stars: self.stars,
        }
    }
}

/// A publisher's profile and the listed addons they publish.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub bio: String,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, deserialize_with = "or_default")]
    pub joined: String,
    #[serde(default)]
    pub totals: Totals,
    #[serde(default)]
    pub addons: Vec<Addon>,
    #[serde(default, deserialize_with = "or_default")]
    pub kind: PublisherKind,
    /// Who is in a group, its owner first.
    #[serde(default, deserialize_with = "or_default")]
    pub members: Vec<Publisher>,
    /// The groups a person is in.
    #[serde(default, deserialize_with = "or_default")]
    pub groups: Vec<Publisher>,
}

impl Profile {
    /// Every picture the profile names.
    pub fn pictures(&self) -> impl Iterator<Item = &String> {
        self.avatar
            .iter()
            .chain(avatars_of(&self.members))
            .chain(avatars_of(&self.groups))
    }
}

impl Addon {
    /// Who owns it: its first publisher.
    pub fn owner(&self) -> Option<&Publisher> {
        self.publisher.as_ref().or(self.publishers.first())
    }

    /// Everyone who publishes it, the owner first, then in the registry's order.
    pub fn everyone(&self) -> Vec<&Publisher> {
        let mut out: Vec<&Publisher> = Vec::new();
        for p in self.owner().into_iter().chain(&self.publishers) {
            if out.iter().all(|seen| seen.id != p.id) {
                out.push(p);
            }
        }
        out
    }

    /// Whether more than one person publishes it, without collecting them.
    pub fn shared(&self) -> bool {
        self.owner()
            .is_some_and(|o| self.publishers.iter().any(|p| p.id != o.id))
    }

    pub fn published_by(&self, id: &str) -> bool {
        self.owner().is_some_and(|o| o.id == id) || self.publishers.iter().any(|p| p.id == id)
    }

    /// Whether `account` publishes it, as themself or as a member of a group that does; `creators` says who is
    /// in a group.
    pub fn published_by_account(&self, account: &str, creators: &[Creator]) -> bool {
        self.published_by(account)
            || creators.iter().any(|c| {
                c.kind == PublisherKind::Group
                    && self.published_by(&c.id)
                    && c.members.iter().any(|m| m.id == account)
            })
    }

    /// The manifest's author when it names none of the publishers.
    pub fn credit(&self) -> Option<&str> {
        let author = self.author.trim();
        if author.is_empty() {
            return None;
        }
        let mut named = false;
        for p in self.owner().into_iter().chain(&self.publishers) {
            let name = p.name.trim();
            if author.eq_ignore_ascii_case(name) {
                return None;
            }
            named |= !name.is_empty();
        }
        named.then_some(author)
    }
}

/// The publishers of `addons` with how many each publishes, most first.
pub fn by_publisher(addons: &[Addon]) -> Vec<(Publisher, usize)> {
    let mut out: Vec<(Publisher, usize)> = Vec::new();
    for publisher in addons.iter().flat_map(Addon::everyone) {
        match out.iter_mut().find(|(p, _)| p.id == publisher.id) {
            Some((_, n)) => *n += 1,
            None => out.push((publisher.clone(), 1)),
        }
    }
    out.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()))
    });
    out
}

/// Up to `limit` of the other listed addons any of `a`'s publishers publishes, most starred first.
pub fn more_from<'a>(addons: &'a [Addon], a: &Addon, limit: usize) -> Vec<&'a Addon> {
    let theirs = a.everyone();
    let mut out: Vec<&Addon> = addons
        .iter()
        .filter(|x| x.id != a.id && theirs.iter().any(|p| x.published_by(&p.id)))
        .collect();
    out.sort_by(|x, y| {
        y.stars
            .cmp(&x.stars)
            .then_with(|| y.downloads.cmp(&x.downloads))
            .then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase()))
    });
    out.truncate(limit);
    out
}

/// The publishers of `addons` with totals summed from the catalog, most
/// downloaded first, for when the registry's list isn't at hand.
pub fn from_catalog(addons: &[Addon]) -> Vec<Creator> {
    let mut out: Vec<Creator> = Vec::new();
    for a in addons {
        for p in a.everyone() {
            let i = match out.iter().position(|c| c.id == p.id) {
                Some(i) => i,
                None => {
                    out.push(Creator {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        avatar: p.avatar.clone(),
                        kind: p.kind,
                        ..Creator::default()
                    });
                    out.len() - 1
                }
            };
            let c = &mut out[i];
            c.addons += 1;
            c.downloads += a.downloads;
            c.downloads_30d += a.downloads_30d;
            c.stars += a.stars;
        }
    }
    sort(&mut out);
    out
}

fn sort(creators: &mut [Creator]) {
    creators.sort_by(|a, b| {
        b.downloads
            .cmp(&a.downloads)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

#[derive(Deserialize, Serialize)]
struct Creators {
    publishers: Vec<Creator>,
}

pub fn parse(text: &str) -> Option<Vec<Creator>> {
    serde_json::from_str::<Creators>(text).ok().map(|c| c.publishers)
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(CACHE_DIR).join(CREATORS_FILE)
}

pub fn cached(root: &Path) -> Option<Vec<Creator>> {
    std::fs::read_to_string(cache_path(root))
        .ok()
        .and_then(|t| parse(&t))
}

fn read(url: &str) -> Result<String, Trouble> {
    get(url, TIMEOUT)?
        .with_config()
        .limit(CATALOG_LIMIT)
        .read_to_string()
        .map_err(|e| Trouble::Failed(format!("{url}: {e}")))
}

/// The publishers from the registry, most downloaded first, saved for the next start.
pub fn fetch(root: &Path) -> Result<Vec<Creator>, Trouble> {
    let url = format!("{}/v1/publishers", base_url());
    let text = read(&url)?;
    let mut creators = parse(&text).ok_or_else(|| Trouble::Failed(format!("{url}: not a publisher list")))?;
    sort(&mut creators);
    let path = cache_path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("swofty-core: could not save the publishers: {e}");
    }
    Ok(creators)
}

pub fn fetch_profile(id: &str) -> Result<Profile, Trouble> {
    let url = format!("{}/v1/publishers/{id}", base_url());
    let text = read(&url)?;
    serde_json::from_str(&text).map_err(|e| Trouble::Failed(format!("{url}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publisher(id: &str, name: &str) -> Publisher {
        Publisher {
            id: id.into(),
            name: name.into(),
            ..Publisher::default()
        }
    }

    fn addon(id: &str, author: &str, owner: Option<Publisher>, stars: u64) -> Addon {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "author": author,
            "publisher": owner,
            "publishers": owner.iter().collect::<Vec<_>>(),
            "stars": stars,
            "downloads": stars * 10,
        }))
        .unwrap()
    }

    fn catalog() -> Vec<Addon> {
        let grid = publisher("1", "Retro Grid");
        let jane = publisher("2", "Jane");
        let mut shared = addon("shared", "Retro Grid", Some(jane.clone()), 3);
        shared.publishers.push(grid.clone());
        vec![
            addon("liveries", "Retro Grid", Some(grid.clone()), 9),
            addon("season", "Jane D.", Some(grid.clone()), 4),
            addon("helmets", "Retro Grid", Some(grid.clone()), 7),
            addon("grids", "Retro Grid", Some(grid), 1),
            addon("tracks", "Jane", Some(jane), 2),
            shared,
            addon("legacy", "Somebody", None, 50),
        ]
    }

    #[test]
    fn groups_by_publisher_not_manifest_author() {
        let groups = by_publisher(&catalog());
        let named: Vec<(&str, &str, usize)> = groups
            .iter()
            .map(|(p, n)| (p.id.as_str(), p.name.as_str(), *n))
            .collect();
        assert_eq!(named, [("1", "Retro Grid", 5), ("2", "Jane", 2)]);
    }

    #[test]
    fn credits_a_manifest_author_who_is_not_the_owner() {
        let c = catalog();
        assert_eq!(c[0].credit(), None);
        assert_eq!(c[1].credit(), Some("Jane D."));
        assert_eq!(c[5].credit(), None, "a co-publisher is not credited apart");
        assert_eq!(c[6].credit(), None);
        let mut lower = c[0].clone();
        lower.author = "retro grid".into();
        assert_eq!(lower.credit(), None);
        let mut old = c[4].clone();
        old.publisher = None;
        assert_eq!(old.owner().map(|o| o.id.as_str()), Some("2"));
    }

    #[test]
    fn picks_more_from_the_same_publisher() {
        let c = catalog();
        let ids = |a: &Addon, n| {
            more_from(&c, a, n)
                .iter()
                .map(|x| x.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&c[0], 4), ["helmets", "season", "shared", "grids"]);
        assert_eq!(ids(&c[0], 2), ["helmets", "season"]);
        assert_eq!(ids(&c[4], 4), ["shared"]);
        assert_eq!(
            ids(&c[5], 9),
            ["liveries", "helmets", "season", "tracks", "grids"],
            "from every publisher, each addon once"
        );
        assert!(ids(&c[6], 4).is_empty());
        let alone = vec![c[4].clone()];
        assert!(more_from(&alone, &c[4], 4).is_empty());
    }

    #[test]
    fn lists_every_publisher_once_with_the_first_in_front() {
        let mut a: Addon = serde_json::from_value(serde_json::json!({
            "id": "x", "name": "X", "later": true,
            "publisher": {"id": "2", "name": "B", "later": 1},
            "publishers": [{"id": "2", "name": "B"}, {"id": "3", "name": "C"}, {"id": "1", "name": "A"},
                {"id": "3", "name": "C"}],
        }))
        .unwrap();
        let ids = |a: &Addon| a.everyone().iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&a), ["2", "3", "1"]);
        assert!(a.shared());
        assert!(!catalog()[0].shared() && !catalog()[6].shared());
        assert!(["1", "2", "3"].iter().all(|id| a.published_by(id)));
        assert_eq!(by_publisher(std::slice::from_ref(&a)).len(), 3);
        assert!(
            from_catalog(std::slice::from_ref(&a))
                .iter()
                .all(|c| c.addons == 1)
        );
        a.publisher = None;
        assert_eq!(ids(&a), ["2", "3", "1"], "a server that only lists them");
    }

    #[test]
    fn a_group_and_a_person_publish_one_addon_together() {
        let a: Addon = serde_json::from_value(serde_json::json!({
            "id": "x", "name": "X",
            "publisher": {"id": "group:1", "name": "Venturi Studios", "kind": "group"},
            "publishers": [{"id": "group:1", "name": "Venturi Studios", "kind": "group"},
                {"id": "2", "name": "Swofty"}],
        }))
        .unwrap();
        let named: Vec<(&str, PublisherKind)> =
            a.everyone().iter().map(|p| (p.id.as_str(), p.kind)).collect();
        assert_eq!(
            named,
            [("group:1", PublisherKind::Group), ("2", PublisherKind::Person)]
        );
        assert!(a.shared() && a.published_by("group:1") && a.published_by("2"));
        let kinds: Vec<PublisherKind> = from_catalog(std::slice::from_ref(&a))
            .iter()
            .map(|c| c.kind)
            .collect();
        assert!(kinds.contains(&PublisherKind::Group) && kinds.contains(&PublisherKind::Person));
    }

    #[test]
    fn a_member_publishes_what_their_group_does() {
        let creators = parse(
            r#"{"publishers":[{"id":"group:1","kind":"group","members":[{"id":"7"}]},
            {"id":"group:2","kind":"group","members":[{"id":"8"}]}]}"#,
        )
        .unwrap();
        let mut a = addon("x", "X", Some(publisher("2", "Jane")), 0);
        a.publishers.push(publisher("group:1", "Venturi"));
        assert!(a.published_by_account("2", &creators), "as themself");
        assert!(a.published_by_account("group:1", &creators));
        assert!(a.published_by_account("7", &creators), "as a member");
        assert!(!a.published_by_account("8", &creators), "another group's member");
        assert!(
            !a.published_by_account("7", &[]),
            "the list doesn't say who is in it"
        );
    }

    #[test]
    fn sums_creators_from_the_catalog() {
        let creators = from_catalog(&catalog());
        let totals: Vec<(&str, u64, u64)> = creators
            .iter()
            .map(|c| (c.name.as_str(), c.addons, c.stars))
            .collect();
        assert_eq!(totals, [("Retro Grid", 5, 24), ("Jane", 2, 5)]);
    }

    #[test]
    fn reads_publishers_and_profiles() {
        let list = r#"{"publishers":[{"id":"9","name":"Lumen","avatar":null,"bio":null,"addons":2,
            "downloads":581,"downloads_30d":237,"stars":16,"joined":"2026-04-07T13:13:04Z"},
            {"id":"8","name":"Aero","addons":1,"downloads":900}]}"#;
        let creators = parse(list).unwrap();
        assert_eq!(creators[0].bio, "");
        assert_eq!(creators[0].totals().downloads_30d, 237);
        assert_eq!(creators[1].joined, "");
        let profile: Profile = serde_json::from_str(
            r#"{"id":"9","name":"Lumen","avatar":"http://x/v1/publishers/9/avatar","bio":"a\nb",
            "links":[{"label":"YouTube","url":"https://youtube.com/@l"}],"joined":"2026-04-07T13:13:04Z",
            "totals":{"addons":2,"downloads":581,"downloads_30d":237,"stars":16},
            "addons":[{"id":"x","name":"X","publisher":{"id":"9","name":"Lumen","avatar":null}}]}"#,
        )
        .unwrap();
        assert_eq!(profile.links[0].label, "YouTube");
        assert_eq!(profile.totals.stars, 16);
        assert!(profile.addons[0].published_by("9"));
        assert!(parse("{}").is_none());
    }

    #[test]
    fn reads_groups_and_their_members_from_new_and_old_servers() {
        let creators = parse(
            r#"{"publishers":[{"id":"group:1","name":"Venturi","kind":"group",
            "members":[{"id":"9","name":"Lumen","avatar":"http://x/9"},{"id":"8","name":null}]},
            {"id":"9","kind":null,"members":null},{"id":"8","kind":"later_kind"},{"id":"7"}]}"#,
        )
        .unwrap();
        assert_eq!(creators[0].kind, PublisherKind::Group);
        assert_eq!(creators[0].members[0].kind, PublisherKind::Person);
        assert_eq!(creators[0].members[1].name, "");
        assert_eq!(creators[0].pictures().collect::<Vec<_>>(), ["http://x/9"]);
        assert!(
            creators[1..]
                .iter()
                .all(|c| c.kind == PublisherKind::Person && c.members.is_empty())
        );
        let person: Profile = serde_json::from_str(
            r#"{"id":"9","joined":null,"members":null,
            "groups":[{"id":"group:1","name":"Venturi","avatar":"http://x/g","kind":"group"}]}"#,
        )
        .unwrap();
        assert_eq!(person.groups[0].kind, PublisherKind::Group);
        assert_eq!(person.pictures().collect::<Vec<_>>(), ["http://x/g"]);
        let old: Profile = serde_json::from_str(r#"{"id":"9","groups":null}"#).unwrap();
        assert!(old.groups.is_empty() && old.members.is_empty());
        let saved = serde_json::to_string(&creators[0]).unwrap();
        assert_eq!(serde_json::from_str::<Creator>(&saved).unwrap(), creators[0]);
    }
}
