//! The Comments tab under `SWOFTY_SOCIAL_MOCK`: the shared mock thread from `swofty_core::social::mock`, plus the
//! pages it points to, posting, and the content screening, all with no network.

use std::time::{SystemTime, UNIX_EPOCH};

use swofty_core::social::client::SocialError;
use swofty_core::social::comments::Sort;
use swofty_core::social::mock::{self as social_mock, card};
use swofty_core::social::{Comment, Comments};

use super::thread::Thread;

/// The fake signed-in player, the same one the rest of the social mock uses.
pub(super) use swofty_core::social::mock::ME;

/// Text containing this is refused as the server's screening would refuse a slur or a threat.
const BLOCKED_WORD: &str = "BLOCKME";
/// Text containing this meets a day-long speaking ban.
const MUTED_WORD: &str = "MUTEME";

pub(super) use swofty_core::time::now_secs as now;

fn comment(id: &str, addon: &str, who: &str, body: &str, ago: i64, parent: Option<&str>) -> Comment {
    Comment {
        id: id.to_owned(),
        addon: addon.to_owned(),
        author: card(who).unwrap_or_default(),
        body: body.to_owned(),
        at: now() - ago,
        parent: parent.map(str::to_owned),
        ..Comment::default()
    }
}

/// The thread on `addon`, sorted by `sort`.
pub(super) fn thread(addon: &str, sort: Sort) -> Thread {
    let mut page = swofty_core::social::mock::comments(addon, now());
    if sort == Sort::New {
        page.comments.sort_by_key(|c| std::cmp::Reverse(c.at));
    } else {
        page.comments
            .sort_by(|a, b| b.likes.cmp(&a.likes).then(b.at.cmp(&a.at)));
    }
    Thread::from_page(page)
}

/// The page after the first: three older comments, and no more after them.
pub(super) fn older(addon: &str) -> Comments {
    Comments {
        comments: vec![
            comment(
                "k_mock_20",
                addon,
                "hana_k",
                "Works on the EA app version too.",
                3 * 86_400,
                None,
            ),
            comment(
                "k_mock_21",
                addon,
                "theo",
                "Could the menus get a dark theme?",
                4 * 86_400,
                None,
            ),
            comment("k_mock_22", addon, "dani_m", "First!", 6 * 86_400, None),
        ],
        ..Comments::default()
    }
}

/// The replies past the first three to the comment `parent`.
pub(super) fn replies(parent: &str) -> Comments {
    Comments {
        comments: vec![
            comment(
                "k_mock_14",
                "",
                "rafa",
                "Fixed in 0.1.26 for me as well.",
                600,
                Some(parent),
            ),
            comment("k_mock_15", "", "kenji", "Same here.", 300, Some(parent)),
        ],
        ..Comments::default()
    }
}

/// Whether the screening or a speaking ban refuses `body`, and with what the server would say.
pub(super) fn screened(body: &str) -> Result<(), SocialError> {
    if body.contains(MUTED_WORD) {
        return Err(SocialError::Muted(social_mock::mute(now())));
    }
    if body.contains(BLOCKED_WORD) {
        return Err(SocialError::Blocked(social_mock::BLOCKED.into()));
    }
    Ok(())
}

/// The comment the server would send back for `body` posted by `me`.
pub(super) fn posted(addon: &str, me: Option<&str>, body: &str, parent: Option<String>) -> Comment {
    let id = format!(
        "k_new_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    Comment {
        parent,
        ..comment(&id, addon, me.unwrap_or(ME), body, 0, None)
    }
}

/// A made-up comment count for an addon whose thread isn't loaded, steady for each `addon`.
pub(super) fn count(addon: &str) -> u32 {
    addon.bytes().map(u32::from).sum::<u32>() % 48
}
