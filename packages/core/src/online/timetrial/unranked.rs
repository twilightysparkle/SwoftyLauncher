//! A profile can opt out of recording for one launch without editing the player's preferences.
use std::path::Path;

use crate::manifest::{AddonManifest, TimeTrial};
use crate::profile::Profile;
use crate::store::Store;

pub(super) const SESSION_KEY: &str = "tt_unranked";

/// In profile order, for both the launcher's Time Trial page and the game.
pub fn enabled<'a>(profile: &Profile, manifest: impl Fn(&str) -> Option<&'a AddonManifest>) -> Vec<String> {
    profile
        .enabled()
        .filter_map(manifest)
        .filter(|m| m.time_trial == Some(TimeTrial::Unranked))
        .map(|m| {
            let name = m.name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() { m.id.clone() } else { name }
        })
        .collect()
}

pub fn for_store(store: &Store, profile: &str) -> crate::Result<Vec<String>> {
    let profile = store.profile(profile)?;
    if profile.is_vanilla() {
        return Ok(Vec::new());
    }
    let installed = store.addons()?;
    Ok(enabled(&profile, |id| installed.get(id)))
}

pub fn warning(names: &[String]) -> Option<String> {
    (!names.is_empty()).then(|| format!("Time Trial laps won't count with {} enabled.", names.join(", ")))
}

const ENGINE_LINE: &str = "Time Trial laps don't count while a car in this profile is missing its engine. \
                           The warning before Play says what to turn back on.";

/// Why the laps of a launch of `profile` don't count, from `names` and the profile's last build.
pub fn launch_line(store: &Store, profile: &str, names: &[String]) -> Option<String> {
    let missing = store.profile(profile).is_ok_and(|p| {
        !p.is_vanilla()
            && crate::profile::conflicts::last(store, profile)
                .is_some_and(|r| r.is_current(&p) && r.missing_engines.iter().any(|m| !m.car_data))
    });
    match missing {
        true => Some(ENGINE_LINE.to_owned()),
        false => warning(names),
    }
}

/// Replace any stale recording keys and the notice together under the same lock as nonce retries.
/// An empty list only removes our notice. It cannot turn recording on.
pub fn write_session(game: &Path, names: &[String]) -> std::io::Result<()> {
    write_line(game, warning(names))
}

pub fn write_line(game: &Path, line: Option<String>) -> std::io::Result<()> {
    super::edit_session(game, |doc| {
        if let Some(line) = line {
            for key in super::KEYS {
                doc.remove(key);
            }
            doc.insert(SESSION_KEY.into(), line.into());
        } else {
            doc.remove(SESSION_KEY);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::timetrial::{self, SESSION_FILE};
    use serde_json::json;

    #[test]
    fn only_enabled_addons_opt_out_in_profile_order() {
        let root = std::env::temp_dir().join(format!("swofty-unranked-addons-{}", std::process::id()));
        let store = Store::new(root.clone());
        let mut p = Profile::new("practice");
        for (id, name, opt_out) in [
            ("test.mouse", "Mouse Steering", true),
            ("test.other", "Other\nAddon", true),
            ("test.normal", "Normal", false),
        ] {
            let dir = store.addons_dir().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let mut m = json!({"schema_version":1,"id":id,"name":name,"version":"1.0.0","author":"Test"});
            if opt_out {
                m["time_trial"] = json!("unranked");
            }
            std::fs::write(dir.join("swofty.json"), m.to_string()).unwrap();
            p.set_enabled(id, !opt_out).unwrap();
        }
        let check = |p: &Profile| {
            store.save_profile(p).unwrap();
            for_store(&store, "practice").unwrap()
        };
        assert!(check(&p).is_empty());
        p.set_enabled("test.other", true).unwrap();
        assert_eq!(check(&p), ["Other Addon"]);
        p.set_enabled("test.mouse", true).unwrap();
        assert_eq!(check(&p), ["Mouse Steering", "Other Addon"]);
        p.set_enabled("test.mouse", false).unwrap();
        p.set_enabled("test.other", false).unwrap();
        assert!(check(&p).is_empty());
        assert!(!store.config_path().exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unranked_replaces_recording_keys_and_expires_at_exit() {
        let game = std::env::temp_dir().join(format!("swofty-unranked-keys-{}", std::process::id()));
        let mut n = timetrial::tests::nonce("old");
        n.challenge = Some(json!({"value":1}));
        let read = || {
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(game.join(SESSION_FILE)).unwrap())
                .unwrap()
        };
        timetrial::write_session_keys(&game, Some(&n), true).unwrap();
        timetrial::edit_session(&game, |doc| {
            doc.insert("other".into(), json!(42));
        })
        .unwrap();
        let ranked = read();
        write_session(&game, &[]).unwrap();
        assert_eq!(read(), ranked);
        write_session(&game, &["Mouse Steering".into(), "Other".into()]).unwrap();
        let practice = json!({"tt_unranked":"Time Trial laps won't count with Mouse Steering, Other enabled.","other":42});
        assert_eq!(read(), practice);
        assert!(timetrial::write_session_keys(&game, Some(&n), true).is_err());
        assert_eq!(read(), practice);
        write_session(&game, &[]).unwrap();
        assert_eq!(read(), json!({"other":42}));
        timetrial::write_session_keys(&game, Some(&n), true).unwrap();
        assert_eq!(read(), ranked);
        std::fs::remove_dir_all(game).unwrap();
    }
}
