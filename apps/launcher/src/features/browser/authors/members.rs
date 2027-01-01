//! Who a publisher's page links to: a group's members, or the groups a person is in.

use std::collections::HashMap;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use swofty_core::catalog::Publisher;
use swofty_core::catalog::publishers::{Creator, Profile};
use swofty_i18n::tr;

use crate::features::browser::*;
use crate::shell::Shell;
use crate::ui::kit::DisplayText;
use crate::ui::scale::px;
use crate::ui::theme::Palette;

/// The entry a member list or a group list names `id` with, for those the publisher list doesn't have.
pub(super) fn named_entry<'a>(
    profiles: &'a HashMap<String, Profile>,
    creators: &'a [Creator],
    id: &str,
) -> Option<&'a Publisher> {
    let profiled = profiles
        .values()
        .flat_map(|pr| pr.members.iter().chain(&pr.groups));
    let listed = creators.iter().flat_map(|c| &c.members);
    profiled.chain(listed).find(|p| p.id == id)
}

/// The heading and people of `id`'s page; the publisher list has a group's members before its profile loads.
fn connections<'a>(
    profiles: &'a HashMap<String, Profile>,
    creators: &'a [Creator],
    id: &str,
) -> Option<(&'static str, &'a [Publisher])> {
    let profile = profiles.get(id);
    let members = match profile {
        Some(pr) => Some(&pr.members),
        None => creators.iter().find(|c| c.id == id).map(|c| &c.members),
    };
    if let Some(members) = members.filter(|m| !m.is_empty()) {
        return Some((tr("Members"), members.as_slice()));
    }
    profile
        .filter(|pr| !pr.groups.is_empty())
        .map(|pr| (tr("Member of"), pr.groups.as_slice()))
}

impl Shell {
    pub(super) fn author_connections(&self, id: &str, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let b = &self.browser;
        let (heading, people) = connections(&b.profiles, &b.creators, id)?;
        let tiles: Vec<AnyElement> = people
            .iter()
            .map(|who| {
                let name = div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(who.name.clone());
                self.publisher_tile(format!("browser-connection-{}", who.id), who, name, None, p, cx)
            })
            .collect();
        Some(
            v_flex()
                .flex_shrink_0()
                .pt(px(6.))
                .gap(px(10.))
                .child(div().display_bold(28.).child(heading))
                .child(h_flex().flex_wrap().gap(px(GAP)).children(tiles)),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use swofty_core::catalog::publishers::{Creator, Profile};

    use super::{connections, named_entry};

    fn read<T: serde::de::DeserializeOwned>(json: serde_json::Value) -> T {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn a_group_lists_its_members_and_a_person_their_groups() {
        let creators: Vec<Creator> = vec![read(serde_json::json!(
            {"id": "group:1", "kind": "group", "members": [{"id": "9", "name": "Lumen"}]}
        ))];
        let mut profiles: HashMap<String, Profile> = HashMap::new();
        let names = |found: Option<(&str, &[swofty_core::catalog::Publisher])>| {
            found.map(|(heading, people)| {
                let ids: Vec<String> = people.iter().map(|p| p.id.clone()).collect();
                (heading.to_owned(), ids)
            })
        };
        assert_eq!(
            names(connections(&profiles, &creators, "group:1")),
            Some(("Members".into(), vec!["9".into()]))
        );
        assert!(connections(&profiles, &creators, "9").is_none());
        assert_eq!(named_entry(&profiles, &creators, "9").unwrap().name, "Lumen");
        profiles.insert(
            "9".into(),
            read(serde_json::json!({"id": "9", "groups": [{"id": "group:2", "name": "Venturi", "kind": "group"}]})),
        );
        assert_eq!(
            names(connections(&profiles, &creators, "9")),
            Some(("Member of".into(), vec!["group:2".into()]))
        );
        assert_eq!(
            named_entry(&profiles, &creators, "group:2").unwrap().name,
            "Venturi"
        );
        assert!(named_entry(&profiles, &creators, "7").is_none());
    }
}
