//! Addon comments: reading a thread and its replies, posting, editing, deleting, likes and pins
//! (`/v1/addons/{id}/comments`, `/v1/comments/*`). Reading works signed out; the rest needs the launcher session.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::client::{self, SocialError};
use super::{Comment, Comments};
use crate::online::server::api::{Api, ApiError};
use crate::online::server::http;

const READ_TIMEOUT: Duration = Duration::from_secs(15);
const READ_LIMIT: u64 = 4 * 1024 * 1024;

/// The most characters a comment may have.
pub const MAX_BODY: usize = 2000;

/// How a thread is ordered: most liked first, or newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Top,
    New,
}

impl Sort {
    fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::New => "new",
        }
    }
}

/// A comment's likes after liking or unliking it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Liked {
    #[serde(default)]
    pub likes: u32,
    #[serde(default)]
    pub liked: bool,
}

#[derive(Deserialize)]
struct Posted {
    comment: Comment,
}

/// Whether `e` means the server has no comments to give: it is unreachable, or too old to have them.
pub fn unavailable(e: &ApiError) -> bool {
    e.status == 0 || e.status == 404
}

/// The path of a page of `addon`'s comments, sorted by `sort`, after `cursor`.
pub fn list_path(addon: &str, sort: Sort, cursor: Option<&str>) -> String {
    let mut path = format!("/v1/addons/{}/comments?sort={}", encode(addon), sort.key());
    if let Some(cursor) = cursor {
        path.push_str(&format!("&cursor={}", encode(cursor)));
    }
    path
}

/// The path of the replies to the comment `id` after `cursor`.
pub fn replies_path(id: &str, cursor: Option<&str>) -> String {
    let mut path = format!("/v1/comments/{}/replies", encode(id));
    if let Some(cursor) = cursor {
        path.push_str(&format!("?cursor={}", encode(cursor)));
    }
    path
}

fn comment_path(id: &str) -> String {
    format!("/v1/comments/{}", encode(id))
}

/// `text` with every byte but the unreserved ones percent-encoded, for a path segment or a query value.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A page of `addon`'s comments. With a `token`, `liked` says what the signed-in player liked.
pub fn list(
    token: Option<&str>,
    addon: &str,
    sort: Sort,
    cursor: Option<&str>,
) -> Result<Comments, ApiError> {
    read(token, &list_path(addon, sort, cursor))
}

/// The replies to the comment `id`, oldest first.
pub fn replies(token: Option<&str>, id: &str, cursor: Option<&str>) -> Result<Comments, ApiError> {
    read(token, &replies_path(id, cursor))
}

fn read<T: serde::de::DeserializeOwned>(token: Option<&str>, path: &str) -> Result<T, ApiError> {
    if let Some(token) = token {
        return Api::new(token).get_json(path);
    }
    let url = format!("{}{path}", crate::catalog::base_url().trim_end_matches('/'));
    let answer = http::call("GET", &url, None, None, READ_TIMEOUT, READ_LIMIT).map_err(ApiError::network)?;
    if !answer.ok() {
        return Err(ApiError::from_body(
            answer.status,
            &String::from_utf8_lossy(&answer.body),
        ));
    }
    serde_json::from_slice(&answer.body).map_err(|e| ApiError {
        status: answer.status,
        message: format!("the server's answer to GET {path} is not valid: {e}"),
        retry_after: None,
        offline: false,
    })
}

/// Posts `body` on `addon`, as a reply to `parent` when there is one. The screening and a speaking ban come back
/// as their own errors.
pub fn post(token: &str, addon: &str, body: &str, parent: Option<&str>) -> Result<Comment, SocialError> {
    let sent = json!({ "body": body, "parent": parent });
    let path = format!("/v1/addons/{}/comments", encode(addon));
    client::answer::<Posted>(&Api::new(token), "POST", &path, Some(&sent)).map(|p| p.comment)
}

/// Changes the text of the player's own comment `id`, refused the same ways as [`post`].
pub fn edit(token: &str, id: &str, body: &str) -> Result<Comment, SocialError> {
    let sent = json!({ "body": body });
    client::answer::<Posted>(&Api::new(token), "PATCH", &comment_path(id), Some(&sent)).map(|p| p.comment)
}

/// Deletes the comment `id`: the player's own, or any on an addon they publish, or any for staff.
pub fn delete(token: &str, id: &str) -> Result<(), ApiError> {
    Api::new(token)
        .call_json::<Value>("DELETE", &comment_path(id), None)
        .map(|_| ())
}

/// Likes the comment `id`, or unlikes it when `on` is false.
pub fn like(token: &str, id: &str, on: bool) -> Result<Liked, ApiError> {
    let path = format!("{}/like", comment_path(id));
    Api::new(token).call_json(if on { "PUT" } else { "DELETE" }, &path, None)
}

/// Pins the comment `id` to the top of its addon's thread, or unpins it when `on` is false.
pub fn pin(token: &str, id: &str, on: bool) -> Result<(), ApiError> {
    let path = format!("{}/pin", comment_path(id));
    Api::new(token)
        .call_json::<Value>(if on { "PUT" } else { "DELETE" }, &path, None)
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_name_the_sort_and_encode_ids_and_cursors() {
        assert_eq!(
            list_path("swofty.f1-1990", Sort::Top, None),
            "/v1/addons/swofty.f1-1990/comments?sort=top"
        );
        assert_eq!(
            list_path("a b/c", Sort::New, Some("k_9&x=1")),
            "/v1/addons/a%20b%2Fc/comments?sort=new&cursor=k_9%26x%3D1"
        );
        assert_eq!(replies_path("k_1", None), "/v1/comments/k_1/replies");
        assert_eq!(
            replies_path("k_1", Some("k_7")),
            "/v1/comments/k_1/replies?cursor=k_7"
        );
    }

    #[test]
    fn only_an_unreachable_or_older_server_is_unavailable() {
        assert!(unavailable(&ApiError::network("offline")));
        assert!(unavailable(&ApiError::from_body(404, "")));
        assert!(!unavailable(&ApiError::from_body(
            403,
            r#"{"error":"muted","message":"You are muted."}"#
        )));
        assert!(!unavailable(&ApiError::from_body(500, "")));
    }

    #[test]
    fn answers_read_with_missing_fields() {
        let liked: Liked = serde_json::from_str(r#"{"likes":3}"#).unwrap();
        assert_eq!(
            liked,
            Liked {
                likes: 3,
                liked: false
            }
        );
        let posted: Posted =
            serde_json::from_str(r#"{"comment":{"id":"k_1","author":{"id":"9"},"body":"hi","extra":1}}"#)
                .unwrap();
        assert_eq!(posted.comment.body, "hi");
        assert!(posted.comment.first_replies.is_empty());
        let page: Comments = serde_json::from_str(
            r#"{"comments":[{"id":"k_2","author":{"id":"1","role":"publisher"},"replies":4,
            "first_replies":[{"id":"k_3","author":{"id":"2"},"parent":"k_2"}]}],"next":"k_2","count":5,"pinned":null}"#,
        )
        .unwrap();
        assert_eq!(page.count, 5);
        assert_eq!(page.comments[0].author.role.as_deref(), Some("publisher"));
        assert_eq!(page.comments[0].first_replies[0].parent.as_deref(), Some("k_2"));
    }
}
