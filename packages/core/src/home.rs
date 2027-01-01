//! What a game's main menu shows of the launcher, as F1 25's home screen does: the player signed in (Discord name and
//! avatar), the latest Swofty video with its thumbnail, and how many players are online. The launcher fetches it at
//! launch and every few minutes while the game runs; each game delivers it its own way (F1 25 through a file in the
//! game folder, F1 Manager 2024 through its options bridge). A video opens in the browser only from YouTube.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub(crate) const CACHE_DIR: &str = "cache/home_menu";
pub(crate) const VIDEO_CACHE: &str = "video.json";
pub(crate) const THUMBNAIL: &str = "thumbnail.jpg";
pub(crate) const AVATAR: &str = "multiplayer/avatar.png";
pub(crate) const VIDEO_ROUTE: &str = "/v1/video/latest";
const STATS_ROUTE: &str = "/v1/stats";
pub(crate) const REFRESH: Duration = Duration::from_secs(300);
/// The latest video is asked for with one in this many refreshes.
const VIDEO_EVERY: u32 = 6;
const THUMBNAIL_LIMIT: u64 = 2 * 1024 * 1024;
pub(crate) const IMAGE_HOSTS: [&str; 1] = ["i.ytimg.com"];
pub(crate) const AVATAR_HOSTS: [&str; 1] = ["cdn.discordapp.com"];
const AVATAR_LIMIT: u64 = 1024 * 1024;
const HOSTS: [&str; 3] = ["www.youtube.com", "youtube.com", "youtu.be"];
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub url: String,
    pub thumbnail_url: String,
    #[serde(default)]
    pub published_at: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VideoCard {
    pub title: String,
    pub url: String,
    pub thumbnail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Discord {
    pub signed_in: bool,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    pub schema: u32,
    pub launcher_version: String,
    pub discord: Discord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoCard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct Stats {
    online: StatsOnline,
}

#[derive(Debug, Deserialize)]
struct StatsOnline {
    total: u64,
}

pub fn fetch_online(registry: &str) -> Option<u64> {
    let text = get(&format!("{registry}{STATS_ROUTE}"))?
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .ok()?;
    serde_json::from_str::<Stats>(&text).ok().map(|s| s.online.total)
}

#[derive(Debug, Deserialize)]
struct OpenRequest {
    url: String,
}

pub fn video_url_allowed(url: &str) -> bool {
    https_host_in(url, &HOSTS)
}

pub fn https_host_in(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.contains('@')
        && !authority.contains(':')
        && hosts.contains(&authority.to_ascii_lowercase().as_str())
}

pub fn parse_open_request(text: &str) -> Option<String> {
    let request: OpenRequest = serde_json::from_str(text).ok()?;
    video_url_allowed(&request.url).then_some(request.url)
}

pub(crate) fn base_url() -> String {
    if cfg!(test) {
        return "http://127.0.0.1:9".to_owned();
    }
    std::env::var(crate::catalog::URL_ENV)
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::catalog::DEFAULT_URL.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

fn get(url: &str) -> Option<ureq::Body> {
    let response = crate::online::server::pool::get(url)
        .header("User-Agent", crate::catalog::agent_name())
        .config()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .call()
        .ok()?;
    response.status().is_success().then(|| response.into_body())
}

fn fetch_video(registry: &str) -> Option<Video> {
    let text = get(&format!("{registry}{VIDEO_ROUTE}"))?
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .ok()?;
    let video: Video = serde_json::from_str(&text).ok()?;
    (video_url_allowed(&video.url) && !video.id.is_empty() && !video.thumbnail_url.is_empty())
        .then_some(video)
}

fn fetch_image(url: &str, to: &Path, limit: u64) -> bool {
    let Some(mut body) = get(url) else {
        return false;
    };
    let Ok(bytes) = body.with_config().limit(limit).read_to_vec() else {
        return false;
    };
    let looks_like_image = bytes.starts_with(&[0xff, 0xd8]) || bytes.starts_with(b"\x89PNG");
    if !looks_like_image {
        return false;
    }
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).is_ok()
        && std::fs::write(to, bytes).is_ok()
}

fn cached_video(data: &Path) -> Option<Video> {
    let dir = data.join(CACHE_DIR);
    let video: Video = serde_json::from_slice(&std::fs::read(dir.join(VIDEO_CACHE)).ok()?).ok()?;
    (video_url_allowed(&video.url) && dir.join(THUMBNAIL).is_file()).then_some(video)
}

pub fn latest_video(data: &Path, registry: &str) -> Option<VideoCard> {
    latest_video_from(data, registry, &|url| https_host_in(url, &IMAGE_HOSTS))
}

pub fn fetch_avatar(data: &Path) -> bool {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let why = |text: &str| {
        if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("home menu: no Discord avatar for the main menu: {text}");
        }
        false
    };
    let Some(mut session) = crate::online::server::sign_in::load(data) else {
        return why("not signed in");
    };
    if session.avatar.is_none()
        && let Some(fresh) = crate::online::server::sign_in::refresh(data, &session)
    {
        session = fresh;
    }
    let Some(url) = session.avatar else {
        return why(
            "the account has no avatar (the server's /v1/auth/launcher/me returned no user.avatar, and the launcher keeps no avatar picture on disk)",
        );
    };
    if !https_host_in(&url, &AVATAR_HOSTS) {
        return why("the avatar link is not on Discord's CDN");
    }
    if fetch_image(&url, &data.join(AVATAR), AVATAR_LIMIT) {
        true
    } else {
        why("downloading the avatar failed")
    }
}

pub(crate) fn latest_video_from(
    data: &Path,
    registry: &str,
    trusted: &dyn Fn(&str) -> bool,
) -> Option<VideoCard> {
    let dir = data.join(CACHE_DIR);
    let fresh = fetch_video(registry).filter(|v| {
        trusted(&v.thumbnail_url) && fetch_image(&v.thumbnail_url, &dir.join(THUMBNAIL), THUMBNAIL_LIMIT)
    });
    if let Some(video) = &fresh {
        std::fs::write(dir.join(VIDEO_CACHE), serde_json::to_vec(video).ok()?).ok()?;
    }
    let video = fresh.or_else(|| cached_video(data))?;
    Some(VideoCard {
        title: video.title,
        url: video.url,
        thumbnail: dir.join(THUMBNAIL).to_string_lossy().into_owned(),
    })
}

/// Keep the public social name for the home menu and Time Trial bridge.
/// The account id prevents a previous player's name being used after switching accounts.
pub fn remember_profile_name(data: &Path, id: &str, name: &str) {
    let path = data.join(CACHE_DIR).join("profile-name.json");
    let pair = (id, name.trim());
    if profile_name(data).as_ref().map(|(i, n)| (i.as_str(), n.as_str())) != Some(pair) {
        let _ = crate::write_json_shared(&path, &pair);
    }
}

fn profile_name(data: &Path) -> Option<(String, String)> {
    serde_json::from_slice(&std::fs::read(data.join(CACHE_DIR).join("profile-name.json")).ok()?).ok()
}

pub fn discord(data: &Path) -> Discord {
    match crate::online::server::sign_in::load(data) {
        Some(session) => {
            let avatar: PathBuf = data.join(AVATAR);
            Discord {
                signed_in: true,
                name: profile_name(data)
                    .filter(|(id, name)| {
                        !id.is_empty() && Some(id) == session.id.as_ref() && !name.is_empty()
                    })
                    .map_or(session.name, |(_, name)| name),
                avatar: avatar.is_file().then(|| avatar.to_string_lossy().into_owned()),
            }
        }
        None => Discord {
            signed_in: false,
            name: String::new(),
            avatar: None,
        },
    }
}

pub fn state(data: &Path, version: &str, video: Option<VideoCard>, online: Option<u64>) -> State {
    State {
        schema: 1,
        launcher_version: version.to_owned(),
        discord: discord(data),
        video,
        online,
    }
}

#[derive(Debug)]
pub struct Refresh(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for Refresh {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The latest video the launcher has cached, while `show_video`.
pub fn cached_card(data: &Path, show_video: bool) -> Option<VideoCard> {
    cached_video(data)
        .filter(|_| show_video)
        .map(|v| card_of(data, v))
}

fn card_of(data: &Path, video: Video) -> VideoCard {
    VideoCard {
        title: video.title,
        url: video.url,
        thumbnail: data
            .join(CACHE_DIR)
            .join(THUMBNAIL)
            .to_string_lossy()
            .into_owned(),
    }
}

/// Gives `on` the home data now, from what the launcher has cached, then again every few minutes with what it fetched,
/// until the [`Refresh`] is dropped. With `show_video` off the data carries no video and none is fetched.
pub fn watch(data: &Path, version: &str, show_video: bool, on: impl Fn(&State) + Send + 'static) -> Refresh {
    watch_from(data, version, show_video, base_url(), REFRESH, on)
}

pub(crate) fn watch_from(
    data: &Path,
    version: &str,
    show_video: bool,
    registry: String,
    every: Duration,
    on: impl Fn(&State) + Send + 'static,
) -> Refresh {
    on(&state(data, version, cached_card(data, show_video), None));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = stop.clone();
    let (data, version) = (data.to_path_buf(), version.to_owned());
    std::thread::spawn(move || {
        let mut online: Option<u64> = None;
        let mut card = cached_card(&data, show_video);
        let mut round = 0u32;
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            if round == 0 {
                fetch_avatar(&data);
            }
            if show_video
                && (card.is_none() || round.is_multiple_of(VIDEO_EVERY))
                && let Some(fresh) = latest_video(&data, &registry)
            {
                card = Some(fresh);
            }
            if let Some(n) = fetch_online(&registry) {
                online = Some(n);
            }
            on(&state(&data, &version, card.clone(), online));
            round = round.wrapping_add(1);
            let until = std::time::Instant::now() + crate::online::server::pool::spread(every);
            while std::time::Instant::now() < until && !flag.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
    Refresh(stop)
}

/// Opens `url` in the player's browser.
pub fn open_in_browser(url: &str) -> std::io::Result<()> {
    let (opener, lead): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32.exe", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    std::process::Command::new(opener)
        .args(lead)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
}

#[cfg(test)]
pub(crate) mod testing {
    use std::io::{Read, Write};
    use std::path::PathBuf;

    pub(crate) fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("swofty-home-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn video_json(thumb: &str, url: &str) -> Vec<u8> {
        format!(
            r#"{{"id":"abc123","title":"Latest","url":"{url}","thumbnail_url":"{thumb}","published_at":"2026-11-09T10:00:00Z"}}"#
        )
        .into_bytes()
    }

    pub(crate) fn serve_json(body: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).ok();
            }
        });
        url
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{serve_json, temp, video_json};
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn only_youtube_hosts_over_https_are_opened() {
        assert!(video_url_allowed("https://www.youtube.com/watch?v=abc"));
        assert!(video_url_allowed("https://youtu.be/abc"));
        assert!(video_url_allowed("https://YOUTUBE.com/watch?v=abc"));
        assert!(!video_url_allowed("http://www.youtube.com/watch?v=abc"));
        assert!(!video_url_allowed("https://www.youtube.com.evil.example/watch"));
        assert!(!video_url_allowed(
            "https://evil.example/https://www.youtube.com/"
        ));
        assert!(!video_url_allowed("https://www.youtube.com@evil.example/"));
        assert!(!video_url_allowed("https://www.youtube.com:8443/"));
        assert!(!video_url_allowed("file:///etc/passwd"));
        assert!(!video_url_allowed(""));
    }

    #[test]
    fn a_fetch_saves_the_thumbnail_and_a_dead_server_falls_back_to_the_cache() {
        let data = temp("cache");
        let jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 9, 9];
        let registry = serve(jpeg.clone(), "https://youtu.be/abc");
        let card = latest_video_from(&data, &registry, &|_| true).expect("fresh card");
        assert_eq!(card.url, "https://youtu.be/abc");
        assert_eq!(std::fs::read(&card.thumbnail).unwrap(), jpeg);
        let dead = "http://127.0.0.1:9";
        let again = latest_video_from(&data, dead, &|_| true).expect("cached card");
        assert_eq!(again, card);
        let empty = temp("none");
        assert!(latest_video_from(&empty, dead, &|_| true).is_none());
        std::fs::remove_dir_all(&data).ok();
        std::fs::remove_dir_all(&empty).ok();
    }

    fn serve(jpeg: Vec<u8>, url: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let registry = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let thumb = format!("{registry}/t.jpg");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let (kind, body) = if head.contains(VIDEO_ROUTE) {
                    ("application/json", video_json(&thumb, url))
                } else {
                    ("image/jpeg", jpeg.clone())
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).ok();
                stream.write_all(&body).ok();
            }
        });
        registry
    }

    #[test]
    fn a_numeric_published_date_parses() {
        let text = r#"{"id":"abc","title":"T","url":"https://www.youtube.com/watch?v=abc","thumbnail_url":"https://i.ytimg.com/vi/abc/hqdefault.jpg","published_at":1794210804}"#;
        let video: Video = serde_json::from_str(text).unwrap();
        assert_eq!(video.id, "abc");
    }

    #[test]
    fn a_video_with_a_foreign_url_is_refused() {
        let data = temp("foreign");
        let registry = serve(vec![0xff, 0xd8, 1], "https://evil.example/x");
        assert!(latest_video_from(&data, &registry, &|_| true).is_none());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn images_come_only_from_the_expected_cdns() {
        assert!(https_host_in(
            "https://i.ytimg.com/vi/abc/hqdefault.jpg",
            &IMAGE_HOSTS
        ));
        assert!(!https_host_in(
            "https://i.ytimg.com.evil.example/x.jpg",
            &IMAGE_HOSTS
        ));
        assert!(!https_host_in("http://i.ytimg.com/x.jpg", &IMAGE_HOSTS));
        assert!(https_host_in(
            "https://cdn.discordapp.com/avatars/1/a.png?size=128",
            &AVATAR_HOSTS
        ));
        assert!(!https_host_in("https://i.ytimg.com/x.png", &AVATAR_HOSTS));
        let data = temp("untrusted");
        let registry = serve(vec![0xff, 0xd8, 1], "https://youtu.be/abc");
        assert!(
            latest_video(&data, &registry).is_none(),
            "a loopback thumbnail host is refused"
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn the_online_count_is_the_stats_total_and_a_dead_server_gives_none() {
        let registry = serve_json(r#"{"online":{"total":1234,"in_game":56},"other":1}"#);
        assert_eq!(fetch_online(&registry), Some(1234));
        let odd = serve_json(r#"{"online":{"in_game":56}}"#);
        assert_eq!(fetch_online(&odd), None);
        assert_eq!(fetch_online("http://127.0.0.1:9"), None);
    }
}

#[cfg(test)]
mod regression_profile_name {
    use super::*;

    #[test]
    fn time_trial_uses_only_the_signed_in_accounts_display_name() {
        let dir = testing::temp("profile-name");
        std::fs::create_dir_all(dir.join("multiplayer")).unwrap();
        std::fs::write(
            dir.join("multiplayer/session.json"),
            r#"{"token":"test","name":"login","id":"email:1","allowed":false}"#,
        )
        .unwrap();
        remember_profile_name(&dir, "email:2", "Other");
        assert_eq!(discord(&dir).name, "login");
        remember_profile_name(&dir, "email:1", " Driver ");
        assert_eq!(state(&dir, "test", None, None).discord.name, "Driver");
        remember_profile_name(&dir, "email:1", "");
        assert_eq!(discord(&dir).name, "login");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
