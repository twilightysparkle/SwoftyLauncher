use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{Image, ImageFormat};

const HOSTS: [&str; 1] = ["cdn.discordapp.com"];
const LIMIT: u64 = 1024 * 1024;

pub(crate) fn path(data: &Path) -> PathBuf {
    data.join("multiplayer").join("avatar.png")
}

pub(crate) fn trusted(url: &str) -> bool {
    trusted_with(url, &swofty_core::catalog::base_url())
}

fn origin(url: &str) -> Option<&str> {
    let scheme = url.find("://")? + 3;
    let end = url[scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| scheme + i);
    let authority = &url[scheme..end];
    (!authority.is_empty() && !authority.contains('@')).then_some(&url[..end])
}

fn trusted_with(url: &str, registry: &str) -> bool {
    let Some(from) = origin(url) else {
        return false;
    };
    if origin(registry).is_some_and(|r| r.eq_ignore_ascii_case(from)) && url.len() > from.len() {
        return true;
    }
    let Some(authority) = from.strip_prefix("https://") else {
        return false;
    };
    !authority.contains(':') && HOSTS.contains(&authority.to_ascii_lowercase().as_str())
}

pub(crate) fn forget(data: &Path) {
    let _ = std::fs::remove_file(path(data));
}

pub(crate) fn load(data: &Path) -> Option<Arc<Image>> {
    let bytes = std::fs::read(path(data)).ok()?;
    bytes
        .starts_with(b"\x89PNG")
        .then(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

pub(crate) fn download(url: &str) -> Option<Vec<u8>> {
    if !trusted(url) {
        return None;
    }
    let sent = ureq::get(url)
        .header("User-Agent", "swofty-launcher")
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .call();
    let Ok(mut response) = sent else {
        return None;
    };
    if !response.status().is_success() {
        return None;
    }
    let Ok(bytes) = response.body_mut().with_config().limit(LIMIT).read_to_vec() else {
        return None;
    };
    bytes.starts_with(b"\x89PNG").then_some(bytes)
}

pub(crate) fn cache(data: &Path, bytes: &[u8]) {
    let to = path(data);
    if to.parent().is_none_or(|d| std::fs::create_dir_all(d).is_ok()) {
        std::fs::write(to, bytes).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discords_cdn_and_the_launchers_server_are_trusted() {
        let server = "https://api.f1.swofty.net";
        assert!(trusted_with(
            "https://cdn.discordapp.com/avatars/1/a.png?size=128",
            server
        ));
        assert!(!trusted_with("http://cdn.discordapp.com/a.png", server));
        assert!(!trusted_with(
            "https://cdn.discordapp.com.evil.example/a.png",
            server
        ));
        assert!(!trusted_with("https://user@cdn.discordapp.com/a.png", server));
        assert!(!trusted_with("https://example.com/a.png", server));
        assert!(trusted_with(
            "https://api.f1.swofty.net/v1/avatars/abc.png",
            server
        ));
        assert!(!trusted_with(
            "http://api.f1.swofty.net/v1/avatars/abc.png",
            server
        ));
        assert!(!trusted_with(
            "https://api.f1.swofty.net.evil.example/a.png",
            server
        ));
        assert!(!trusted_with("https://x@api.f1.swofty.net/a.png", server));
        assert!(!trusted_with("https://api.f1.swofty.net", server));
        assert!(trusted_with(
            "http://127.0.0.1:18571/v1/avatars/abc.png",
            "http://127.0.0.1:18571"
        ));
        assert!(!trusted_with(
            "http://127.0.0.1:9999/v1/avatars/abc.png",
            "http://127.0.0.1:18571"
        ));
    }

    #[test]
    fn a_foreign_link_is_never_fetched() {
        let dir = std::env::temp_dir().join(format!("swofty-avatar-{}", std::process::id()));
        assert!(download("https://example.com/a.png").is_none());
        assert!(load(&dir).is_none());
    }
}
