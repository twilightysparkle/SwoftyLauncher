//! The launcher's [home data](crate::home) for F1 Manager 2024's main menu, which the in-game core shows as F1 25's
//! home screen does. A build puts what the launcher has cached in the registry as `home`, with the pictures in the
//! pak under `swofty/home/`; while Play runs, the options bridge serves the same JSON fresh at `…/home`, each
//! picture at `…/home/<name>`, and opens a video the menu asks for at `…/open`.

use serde_json::{Value, json};

use crate::home::State;

/// Where a build puts the pictures, under `UIGameface/`.
pub const DIR: &str = "swofty/home";

/// The home data with its pictures read: an avatar that is no PNG or JPEG is left out, and so is a video whose
/// thumbnail is none.
#[derive(Debug, Clone, PartialEq)]
pub struct Home {
    pub state: State,
    pub avatar: Option<Picture>,
    pub thumbnail: Option<Picture>,
}

/// A picture the menu shows: its file name by what it is (`avatar.png`, `thumbnail.jpg`) and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Picture {
    fn read(path: &str, stem: &str) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let ext = if bytes.starts_with(b"\x89PNG") {
            "png"
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            "jpg"
        } else {
            return None;
        };
        Some(Self {
            name: format!("{stem}.{ext}"),
            bytes,
        })
    }

    /// A short name for the bytes, which changes when the picture does.
    pub fn version(&self) -> String {
        crate::game_folder::baseline::sha256_bytes(&self.bytes)[..12].to_owned()
    }
}

impl Home {
    /// `state` with the pictures its paths name read in.
    pub fn read(state: State) -> Self {
        let avatar = state
            .discord
            .avatar
            .as_deref()
            .and_then(|p| Picture::read(p, "avatar"));
        let thumbnail = state
            .video
            .as_ref()
            .and_then(|v| Picture::read(&v.thumbnail, "thumbnail"));
        Self {
            state,
            avatar,
            thumbnail,
        }
    }

    /// What the launcher has cached now for the data folder `root`.
    pub fn cached(root: &std::path::Path) -> Self {
        let video = crate::home::cached_card(root, show_video(root));
        Self::read(crate::home::state(root, &version(), video, None))
    }

    /// The JSON the menu reads, F1 25's `home_menu.json`, with each picture at `at(picture)`.
    pub fn json(&self, at: impl Fn(&Picture) -> String) -> Value {
        let mut out = serde_json::to_value(&self.state).unwrap_or_else(|_| json!({}));
        match &self.avatar {
            Some(p) => out["discord"]["avatar"] = Value::String(at(p)),
            None => {
                if let Some(discord) = out["discord"].as_object_mut() {
                    discord.remove("avatar");
                }
            }
        }
        if let Some(o) = out.as_object_mut() {
            match &self.thumbnail {
                Some(p) if o.contains_key("video") => o["video"]["thumbnail"] = Value::String(at(p)),
                _ => {
                    o.remove("video");
                }
            }
        }
        out
    }

    /// The pictures, avatar first.
    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.avatar.iter().chain(&self.thumbnail)
    }
}

/// Whether the menu shows the latest video: the launcher's "latest video" setting.
pub fn show_video(root: &std::path::Path) -> bool {
    crate::store::Store::new(root).config().home_video
}

/// This launcher's version, as the menu names it.
pub fn version() -> String {
    crate::updates::release::current_version().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{Discord, VideoCard};

    fn state(dir: &std::path::Path, avatar: Option<&[u8]>, thumb: Option<&[u8]>) -> State {
        std::fs::create_dir_all(dir).unwrap();
        let file = |name: &str, bytes: Option<&[u8]>| {
            let path = dir.join(name);
            if let Some(b) = bytes {
                std::fs::write(&path, b).unwrap();
            }
            path.to_string_lossy().into_owned()
        };
        State {
            schema: 1,
            launcher_version: "1.11.7".into(),
            discord: Discord {
                signed_in: true,
                name: "swofty".into(),
                avatar: Some(file("a.png", avatar)),
            },
            video: Some(VideoCard {
                title: "Latest".into(),
                url: "https://youtu.be/abc".into(),
                thumbnail: file("t.jpg", thumb),
            }),
            online: Some(12),
        }
    }

    #[test]
    fn the_menu_gets_f1_25_s_json_with_each_picture_where_it_is_served() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-home-{}", std::process::id()));
        let home = Home::read(state(&dir, Some(b"\x89PNG\r\n"), Some(&[0xff, 0xd8, 1])));
        let json = home.json(|p| format!("swofty/home/{}", p.name));
        assert_eq!(json["schema"], 1);
        assert_eq!(json["launcher_version"], "1.11.7");
        assert_eq!(json["discord"]["name"], "swofty");
        assert_eq!(json["discord"]["avatar"], "swofty/home/avatar.png");
        assert_eq!(json["video"]["thumbnail"], "swofty/home/thumbnail.jpg");
        assert_eq!(json["video"]["url"], "https://youtu.be/abc");
        assert_eq!(json["online"], 12);
        assert_eq!(home.pictures().count(), 2);
        assert_ne!(
            home.avatar.as_ref().unwrap().version(),
            home.thumbnail.as_ref().unwrap().version()
        );

        std::fs::remove_dir_all(&dir).ok();
        let jpeg_avatar = Home::read(state(&dir, Some(&[0xff, 0xd8, 2]), None));
        let json = jpeg_avatar.json(|p| p.name.clone());
        assert_eq!(json["discord"]["avatar"], "avatar.jpg");
        assert!(json.get("video").is_none(), "{json}");

        std::fs::remove_dir_all(&dir).ok();
        let missing = Home::read(state(&dir, Some(b"GIF89a"), None));
        let json = missing.json(|p| p.name.clone());
        assert!(json["discord"].get("avatar").is_none(), "{json}");
        assert_eq!(json["discord"]["signed_in"], true);
        std::fs::remove_dir_all(&dir).ok();
    }
}
