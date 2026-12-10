use std::io::{self, BufRead, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use swofty_core::online::{multiplayer, server::sign_in};
use swofty_core::tools::online::{self, Account, ListedLobby, Lobby, Snapshot};

use super::failure;

const SNAPSHOT_MAX_AGE: Duration = Duration::from_secs(3);
const LIST_REFRESH: Duration = Duration::from_secs(10);

type RoomList = Result<Vec<ListedLobby>, String>;

pub(super) struct Online {
    binding: Option<String>,
    launcher: Arc<Mutex<Option<(Instant, Snapshot)>>>,
    listed: Option<(Instant, RoomList)>,
}

impl Online {
    pub fn new(data: &Path, use_account: bool, launcher_lobby: bool) -> Self {
        let binding = use_account
            .then(|| sign_in::load(data))
            .flatten()
            .map(|s| online::binding(&s.token));
        let launcher = Arc::new(Mutex::new(None));
        if launcher_lobby {
            let launcher = launcher.clone();
            std::thread::spawn(move || {
                let mut stdin = io::stdin().lock();
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match stdin
                        .by_ref()
                        .take(online::MAX_SNAPSHOT + 1)
                        .read_until(b'\n', &mut line)
                    {
                        Ok(n) if n > 0 && n as u64 <= online::MAX_SNAPSHOT => {
                            let snapshot = serde_json::from_slice(&line).ok().map(|s| (Instant::now(), s));
                            *launcher.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
                        }
                        _ => break,
                    }
                }
                *launcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
            });
        }
        Self {
            binding,
            launcher,
            listed: None,
        }
    }

    fn session(&self, data: &Path) -> Option<sign_in::Session> {
        let expected = self.binding.as_ref()?;
        sign_in::load(data).filter(|s| &online::binding(&s.token) == expected)
    }

    pub fn account(&self, data: &Path) -> Option<Account> {
        self.session(data).map(Account::from)
    }

    pub fn current(&self, data: &Path) -> Result<Option<Lobby>> {
        let session = self
            .session(data)
            .ok_or_else(|| failure("signed_out", "sign in and reopen the Tool"))?;
        if !session.allowed && !session.coop {
            return Err(failure(
                "permission_denied",
                "the signed-in account has no room access",
            ));
        }
        Ok(self
            .launcher
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(when, s)| when.elapsed() < SNAPSHOT_MAX_AGE && s.binding == self.binding)
            .and_then(|(_, s)| s.lobby.clone()))
    }

    pub fn list(&mut self, data: &Path) -> Result<&[ListedLobby]> {
        let session = self
            .session(data)
            .ok_or_else(|| failure("signed_out", "sign in and reopen the Tool"))?;
        if !session.allowed {
            return Err(failure(
                "permission_denied",
                "the signed-in account has no Multiplayer access",
            ));
        }
        if self
            .listed
            .as_ref()
            .is_none_or(|(when, _)| when.elapsed() >= LIST_REFRESH)
        {
            let result = multiplayer::client::load(data, Some(&session.token))
                .map_err(|_| "the Multiplayer module is unavailable".to_owned())
                .and_then(|()| {
                    multiplayer::client::rooms(&session.token)
                        .map_err(|_| "the Multiplayer lobby list is unavailable".to_owned())
                });
            let result = result.map(|items| {
                items
                    .into_iter()
                    .filter(|item| item.mode.is_race())
                    .map(ListedLobby::from)
                    .collect()
            });
            self.listed = Some((Instant::now(), result));
        }
        if self.session(data).is_none() {
            return Err(failure("signed_out", "sign in and reopen the Tool"));
        }
        let (_, result) = self.listed.as_ref().expect("cached lobby response");
        result
            .as_deref()
            .map_err(|message| failure("online_unavailable", message))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use swofty_core::online::multiplayer::types::{Phase, SessionState};

    use super::*;

    #[test]
    fn online_data_is_sanitized_and_bound_to_the_granted_sign_in() {
        let dir = std::env::temp_dir().join(format!(
            "swofty-tool-online-{}",
            swofty_core::tools::nonce().unwrap()
        ));
        let path = dir.join("multiplayer/session.json");
        let session = |token: &str| {
            json!({
                "token": token, "id": "player-1", "name": "Painter", "allowed": false, "coop": true,
                "email": "private@example.test", "admin": true,
            })
        };
        swofty_core::write_json(&path, &session("first-token")).unwrap();
        let mut online = Online::new(&dir, true, false);
        let account = serde_json::to_value(online.account(&dir)).unwrap();
        assert_eq!(
            account,
            json!({
                "id": "player-1", "display_name": "Painter", "avatar_url": null, "multiplayer": false, "coop": true
            })
        );
        assert!(matches!(online.list(&dir), Err(e) if e.to_string().starts_with("permission_denied")));
        assert!(online.current(&dir).unwrap().is_none());

        let mut state = SessionState::new(true);
        state.phase = Phase::Racing;
        state.room = Some(
            serde_json::from_value(json!({
                "code": "private-code", "name": "Paint test", "public": false, "category": "f1_25",
                "max_members": 2, "started": true, "host": "player-1", "mode": "career"
            }))
            .unwrap(),
        );
        state.members.push(
            serde_json::from_value(json!({
                "id": "player-1", "name": "Painter", "avatar": null, "number": 1,
                "ip": "192.0.2.7", "host": true, "me": true, "connected": true,
                "fingerprint": "matches", "relay": "ready"
            }))
            .unwrap(),
        );

        let snap = Snapshot {
            binding: Some(online::binding("first-token")),
            lobby: Lobby::of(&state),
        };
        *online.launcher.lock().unwrap() = Some((Instant::now(), snap.clone()));
        let current = serde_json::to_value(online.current(&dir).unwrap()).unwrap();
        assert_eq!(current["phase"], "racing");
        assert_eq!(current["members"][0]["display_name"], "Painter");
        assert!(current["code"].is_null());
        assert!(!current.to_string().contains("private-code"));
        assert!(!current.to_string().contains("192.0.2.7"));

        *online.launcher.lock().unwrap() = Some((Instant::now() - SNAPSHOT_MAX_AGE, snap));
        assert!(online.current(&dir).unwrap().is_none());
        swofty_core::write_json(&path, &session("second-token")).unwrap();
        assert!(online.account(&dir).is_none());
        assert!(matches!(online.current(&dir), Err(e) if e.to_string().starts_with("signed_out")));
        fs::remove_dir_all(dir).unwrap();
    }
}
