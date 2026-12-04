use std::thread::{self, JoinHandle};
use std::time::Duration;

use presenceforge::ActivityBuilder;
use presenceforge::async_io::tokio::client::TokioDiscordIpcClient;
use swofty_core::game::GameId;
use swofty_i18n::tr;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until, timeout};

const IPC_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);
const REFRESH: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Activity {
    pub(crate) game: Option<GameId>,
    pub(crate) since: u64,
}

impl Activity {
    fn payload(self) -> presenceforge::activity::Activity {
        let launcher = tr("Swofty Launcher");
        let (details, image, hover) = match self.game {
            Some(game) => (game.info().name, game.id(), game.info().name),
            None => (tr("In the launcher"), "launcher", launcher),
        };
        let mut builder = ActivityBuilder::new()
            .details(details)
            .start_timestamp(self.since)
            .large_image(image)
            .large_text(hover)
            .button(tr("Join the Discord"), crate::ui::discord::INVITE);
        if self.game.is_some() {
            builder = builder.small_image("launcher").small_text(launcher);
        }
        builder.build()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Off,
    On(Activity),
    Shutdown,
}

#[derive(Clone)]
pub(crate) struct Presence {
    updates: Option<watch::Sender<Status>>,
    started: u64,
}

impl Presence {
    pub(crate) fn start() -> (Self, Option<JoinHandle<()>>) {
        let id = std::env::var("SWOFTY_DISCORD_APP_ID")
            .ok()
            .or_else(|| option_env!("SWOFTY_DISCORD_APP_ID").map(str::to_owned))
            .and_then(|id| id.trim().parse::<std::num::NonZeroU64>().ok());
        let (send, receive) = watch::channel(Status::Off);
        let worker = id.and_then(|id| {
            thread::Builder::new()
                .name("discord-presence".into())
                .spawn(
                    move || match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                        Ok(runtime) => runtime.block_on(run(
                            receive,
                            Ipc {
                                id: id.to_string(),
                                client: None,
                            },
                        )),
                        Err(e) => crate::app::app_log::note(&format!("discord presence: {e}")),
                    },
                )
                .map_err(|e| crate::app::app_log::note(&format!("discord presence: {e}")))
                .ok()
        });
        let presence = Self {
            updates: worker.as_ref().map(|_| send),
            started: super::game::now_secs() as u64,
        };
        (presence, worker)
    }

    pub(crate) fn available(&self) -> bool {
        self.updates.as_ref().is_some_and(|updates| !updates.is_closed())
    }

    pub(crate) fn update(&self, enabled: bool, game: Option<Activity>) {
        let Some(updates) = &self.updates else { return };
        let status = if enabled {
            Status::On(game.unwrap_or(Activity {
                game: None,
                since: self.started,
            }))
        } else {
            Status::Off
        };
        updates.send_if_modified(|current| {
            if *current == status || *current == Status::Shutdown {
                return false;
            }
            *current = status;
            true
        });
    }

    // The event loop has already returned. Give the worker its bounded IPC cleanup before the process exits.
    pub(crate) fn shutdown(self, worker: Option<JoinHandle<()>>) {
        if let Some(updates) = self.updates {
            updates.send_replace(Status::Shutdown);
        }
        if let Some(worker) = worker {
            worker.join().ok();
        }
    }
}

trait Discord {
    async fn publish(&mut self, activity: Activity) -> bool;
    async fn clear(&mut self);
    fn disconnect(&mut self);
}

struct Ipc {
    id: String,
    client: Option<TokioDiscordIpcClient>,
}

impl Discord for Ipc {
    async fn publish(&mut self, activity: Activity) -> bool {
        let client = match &mut self.client {
            Some(client) => client,
            None => {
                let Ok(mut client) = TokioDiscordIpcClient::new(&self.id).await else {
                    return false;
                };
                if client.connect().await.is_err() {
                    return false;
                }
                self.client.insert(client)
            }
        };
        client.set_activity(&activity.payload()).await.is_ok()
    }

    async fn clear(&mut self) {
        if let Some(mut client) = self.client.take() {
            client.clear_activity().await.ok();
        }
    }

    fn disconnect(&mut self) {
        self.client = None;
    }
}

async fn run(mut updates: watch::Receiver<Status>, mut discord: impl Discord) {
    let mut retry = RETRY_FIRST;
    let mut retry_at = Instant::now();
    loop {
        let status = if updates.has_changed().is_err() {
            Status::Shutdown
        } else {
            *updates.borrow_and_update()
        };
        let Status::On(activity) = status else {
            timeout(IPC_TIMEOUT, discord.clear()).await.ok();
            if status == Status::Shutdown || updates.changed().await.is_err() {
                return;
            }
            retry = RETRY_FIRST;
            retry_at = Instant::now();
            continue;
        };
        if retry_at > Instant::now() {
            tokio::select! {
                _ = sleep_until(retry_at) => {}
                _ = updates.changed() => {}
            }
            continue;
        }
        if timeout(IPC_TIMEOUT, discord.publish(activity)).await == Ok(true) {
            retry = RETRY_FIRST;
            // A quiet connection can disappear when Discord restarts. Refresh without resetting the timer.
            tokio::select! {
                _ = sleep(REFRESH) => {}
                _ = updates.changed() => {}
            }
        } else {
            discord.disconnect();
            retry_at = Instant::now() + retry;
            retry = (retry * 2).min(RETRY_MAX);
        }
    }
}

#[cfg(test)]
mod tests;
