//! Changing a game's Steam launch options for every Steam user of a Steam install. Steam keeps its settings in
//! memory and writes them back when it exits, so a running Steam is closed for the change and started again after.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{LaunchOptionsChange, client};
use crate::games::Note;
use crate::platform::ClientNote;
use crate::{Error, Result};

/// How long Steam gets to close when asked.
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(60);

/// The Steam client a launch option change closes and starts again.
pub trait Client {
    fn running(&mut self) -> bool;
    /// Why Steam mustn't close now, when it mustn't: a game it started is running, or it runs the session.
    fn busy(&mut self) -> Option<String>;
    fn shut_down(&mut self) -> Result<()>;
    /// Starts Steam and waits until it is signed in.
    fn start(&mut self, note: Note<'_>) -> Result<()>;
}

/// The game whose launch options change: its Steam app id, its name for messages, and the pid of a copy of it
/// running now, when one is.
#[derive(Clone, Copy)]
pub struct App {
    pub id: u32,
    pub name: &'static str,
    pub running: fn() -> Option<u32>,
}

/// The Steam client of the Steam install at `steam_root` on this computer, closing for a change to `app`'s launch
/// options.
pub struct HereClient {
    pub steam_root: PathBuf,
    pub app: App,
}

impl Client for HereClient {
    fn running(&mut self) -> bool {
        client::status().state != client::State::Stopped
    }

    fn busy(&mut self) -> Option<String> {
        let name = self.app.name;
        let close = |what: String| {
            format!("Steam has to close to change {name}'s launch option, and {what}: close it and try again")
        };
        if client::steam_session() {
            return Some(format!(
                "Steam runs this session (Steam Deck Game Mode) and can't close to change {name}'s launch option; \
                 change it in Steam instead"
            ));
        }
        if let Some(pid) = (self.app.running)() {
            return Some(close(format!("{name} is running (pid {pid})")));
        }
        if crate::platform::process::game_running() {
            return Some(close("F1 25 is running".into()));
        }
        client::running_app().map(|app| close(format!("a game Steam started is running (app {app})")))
    }

    fn shut_down(&mut self) -> Result<()> {
        let starter = client::starter(&[&self.steam_root])
            .ok_or_else(|| Error::Other("Steam was not found on this computer".into()))?;
        client::shut_down(
            client::status,
            || starter.spawn(&["-shutdown"]),
            client::Wait {
                timeout: SHUTDOWN_TIMEOUT,
                poll: client::POLL_INTERVAL,
            },
        )
        .map_err(|e| Error::Other(e.to_string()))
    }

    fn start(&mut self, note: Note<'_>) -> Result<()> {
        crate::platform::Steam
            .start_client(Some(&self.steam_root), note)
            .map(|_| ())
            .map_err(Error::Other)
    }
}

/// Sets every Steam user's launch options for `app` to what `change` makes of them. Every user's new options are
/// put together and checked before anything else, so a file that doesn't read or options `change` refuses leave
/// Steam as it was; so does a Steam that is [`Client::busy`]. A running Steam is closed for the change and started
/// again after, signed in, even when the change failed. Nothing happens when no user's options change.
pub fn change_options(
    steam_root: &Path,
    app: &App,
    client: &mut dyn Client,
    note: Note<'_>,
    change: impl Fn(&str) -> Result<String>,
) -> Result<Vec<LaunchOptionsChange>> {
    let planned = super::plan_launch_options(steam_root, app.id, &change)?;
    if planned.iter().all(|c| c.before == c.after) {
        return Ok(planned);
    }
    let running = client.running();
    if running {
        if let Some(why) = client.busy() {
            return Err(Error::Other(why));
        }
        note(ClientNote::Stage("Closing Steam…"));
        note(ClientNote::Log(
            "closing Steam: it writes its settings back when it exits, so launch options only change while it is closed"
                .into(),
        ));
        client.shut_down()?;
    }
    let changed = super::set_launch_options(steam_root, app.id, &change);
    if let Ok(changed) = &changed {
        for c in changed.iter().filter(|c| c.before != c.after) {
            note(ClientNote::Log(format!(
                "{}'s launch options for Steam user {}: {:?} -> {:?} (the file from before the launcher first \
                 changed it is {})",
                app.name,
                c.user,
                c.before,
                c.after,
                c.backup.as_deref().unwrap_or(&c.file).display()
            )));
        }
    }
    if running {
        note(ClientNote::Stage("Starting Steam…"));
        client.start(note)?;
    }
    changed
}
