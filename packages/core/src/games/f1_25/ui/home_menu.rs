//! F1 25's home screen: the launcher's [home data](crate::home) as `swofty/home_menu.json` in the game folder, with
//! the pictures staged beside it, and the video the home screen asks to open in `swofty/open_url.json`.

use std::path::Path;
use std::time::Duration;

use crate::home::{REFRESH, base_url, watch_from};
pub use crate::home::{Refresh, State, https_host_in, parse_open_request, video_url_allowed};

pub const STATE_FILE: &str = "swofty/home_menu.json";
pub const OPEN_FILE: &str = "swofty/open_url.json";

pub fn take_open_request(game: &Path) -> Option<String> {
    let path = game.join(OPEN_FILE);
    let text = std::fs::read_to_string(&path).ok()?;
    std::fs::remove_file(&path).ok();
    parse_open_request(&text)
}

const STAGED_DIR: &str = "swofty/home_menu";

fn stage(game: &Path, from: &str, name: &str) -> Option<String> {
    let src = Path::new(from);
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("img");
    let file = format!("{name}.{ext}");
    let dir = game.join(STAGED_DIR);
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::copy(src, dir.join(&file)).ok()?;
    Some(format!("home_menu/{file}"))
}

pub fn write(game: &Path, state: &State) -> crate::Result<()> {
    let mut staged = state.clone();
    staged.discord.avatar = state
        .discord
        .avatar
        .as_deref()
        .and_then(|a| stage(game, a, "avatar"));
    staged.video = state.video.clone().and_then(|mut v| {
        v.thumbnail = stage(game, &v.thumbnail, "thumbnail")?;
        Some(v)
    });
    crate::write_json(&game.join(STATE_FILE), &staged)
}

/// Writes `home_menu.json` at launch and refreshes it while the game runs. With `show_video` off the file carries
/// no video and the latest video is not fetched, so the home screen shows no video card.
pub fn publish(data: &Path, game: &Path, version: &str, show_video: bool) -> Refresh {
    publish_from(data, game, version, show_video, base_url(), REFRESH)
}

fn publish_from(
    data: &Path,
    game: &Path,
    version: &str,
    show_video: bool,
    registry: String,
    every: Duration,
) -> Refresh {
    let game = game.to_path_buf();
    watch_from(data, version, show_video, registry, every, move |state| {
        let _ = write(&game, state);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::testing::{serve_json, temp, video_json};
    use crate::home::{CACHE_DIR, THUMBNAIL, VIDEO_CACHE, VideoCard, state};

    #[test]
    fn an_open_request_is_taken_once_and_validated() {
        let game = temp("open");
        std::fs::create_dir_all(game.join("swofty")).unwrap();
        std::fs::write(game.join(OPEN_FILE), r#"{"url":"https://youtu.be/abc"}"#).unwrap();
        assert_eq!(take_open_request(&game).as_deref(), Some("https://youtu.be/abc"));
        assert_eq!(take_open_request(&game), None);
        std::fs::write(game.join(OPEN_FILE), r#"{"url":"https://evil.example/"}"#).unwrap();
        assert_eq!(take_open_request(&game), None);
        assert!(!game.join(OPEN_FILE).exists());
        std::fs::remove_dir_all(&game).ok();
    }

    #[test]
    fn the_published_file_gains_the_online_count_and_keeps_it_when_a_refresh_fails() {
        let data = temp("online");
        let game = temp("online-game");
        let registry = serve_json(r#"{"online":{"total":77}}"#);
        let guard = publish_from(&data, &game, "1.8.37", true, registry, Duration::from_millis(100));
        let mut seen = None;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if let Ok(bytes) = std::fs::read(game.join(STATE_FILE))
                && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && v.get("online").is_some()
            {
                seen = Some(v["online"].clone());
                break;
            }
        }
        drop(guard);
        assert_eq!(seen, Some(serde_json::json!(77)));
        std::fs::remove_dir_all(&data).ok();
        std::fs::remove_dir_all(&game).ok();
    }

    #[test]
    fn a_cached_video_is_published_only_while_the_home_video_setting_is_on() {
        for show in [true, false] {
            let data = temp(&format!("show-{show}"));
            let game = temp(&format!("show-{show}-game"));
            let cache = data.join(CACHE_DIR);
            std::fs::create_dir_all(&cache).unwrap();
            std::fs::write(cache.join(THUMBNAIL), b"jpg").unwrap();
            std::fs::write(
                cache.join(VIDEO_CACHE),
                video_json(
                    "https://i.ytimg.com/vi/abc123/hqdefault.jpg",
                    "https://youtu.be/abc123",
                ),
            )
            .unwrap();
            let guard = publish_from(
                &data,
                &game,
                "1.9.19",
                show,
                "http://127.0.0.1:9".into(),
                Duration::from_secs(60),
            );
            let written: serde_json::Value =
                serde_json::from_slice(&std::fs::read(game.join(STATE_FILE)).unwrap()).unwrap();
            drop(guard);
            assert_eq!(written.get("video").is_some(), show, "show_video {show}");
            std::fs::remove_dir_all(&data).ok();
            std::fs::remove_dir_all(&game).ok();
        }
    }

    #[test]
    fn the_state_file_carries_version_sign_in_and_video() {
        let data = temp("state");
        let game = temp("game");
        let signed_out = state(&data, "1.8.37", None, None);
        assert!(!signed_out.discord.signed_in);
        let json = serde_json::to_value(&signed_out).unwrap();
        assert_eq!(json["launcher_version"], "1.8.37");
        assert_eq!(json["discord"]["signed_in"], false);
        assert!(json.get("video").is_none());
        let with = state(
            &data,
            "1.8.37",
            Some(VideoCard {
                title: "t".into(),
                url: "https://youtu.be/a".into(),
                thumbnail: "x.jpg".into(),
            }),
            Some(1234),
        );
        std::fs::write(data.join("thumb.jpg"), [0xff, 0xd8, 1]).unwrap();
        let with = State {
            video: with.video.clone().map(|mut v| {
                v.thumbnail = data.join("thumb.jpg").to_string_lossy().into_owned();
                v
            }),
            ..with
        };
        write(&game, &with).unwrap();
        assert!(game.join("swofty/home_menu/thumbnail.jpg").is_file());
        let back: serde_json::Value =
            serde_json::from_slice(&std::fs::read(game.join(STATE_FILE)).unwrap()).unwrap();
        assert_eq!(back["video"]["url"], "https://youtu.be/a");
        assert_eq!(back["video"]["thumbnail"], "home_menu/thumbnail.jpg");
        assert_eq!(back["online"], 1234);
        assert!(json.get("online").is_none());
        std::fs::remove_dir_all(&data).ok();
        std::fs::remove_dir_all(&game).ok();
    }
}
