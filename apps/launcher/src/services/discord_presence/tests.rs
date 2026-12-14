use std::collections::VecDeque;

use tokio::sync::mpsc;
use tokio::time::advance;

use super::*;

const HOME: Activity = Activity {
    game: None,
    since: 20,
};
const F1: Activity = Activity {
    game: Some(GameId::F1_25),
    since: 30,
};
const OVERCOOKED: Activity = Activity {
    game: Some(GameId::Overcooked2),
    since: 40,
};
const F1_MANAGER: Activity = Activity {
    game: Some(GameId::F1Manager24),
    since: 50,
};

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Publish(Activity),
    Clear,
    Disconnect,
}

struct Fake {
    connected: bool,
    answers: VecDeque<Option<bool>>,
    calls: mpsc::UnboundedSender<Call>,
}

impl Discord for Fake {
    async fn publish(&mut self, activity: Activity) -> bool {
        self.calls.send(Call::Publish(activity)).unwrap();
        match self.answers.pop_front().unwrap_or(Some(true)) {
            Some(ok) => {
                self.connected |= ok;
                ok
            }
            None => std::future::pending().await,
        }
    }

    async fn clear(&mut self) {
        if self.connected {
            self.calls.send(Call::Clear).unwrap();
            self.connected = false;
        }
    }

    fn disconnect(&mut self) {
        self.calls.send(Call::Disconnect).unwrap();
        self.connected = false;
    }
}

fn start(
    answers: impl IntoIterator<Item = Option<bool>>,
) -> (
    watch::Sender<Status>,
    tokio::task::JoinHandle<()>,
    mpsc::UnboundedReceiver<Call>,
) {
    let (calls, observed) = mpsc::unbounded_channel();
    let (send, receive) = watch::channel(Status::Off);
    let worker = tokio::spawn(run(
        receive,
        Fake {
            answers: answers.into_iter().collect(),
            calls,
            connected: false,
        },
    ));
    (send, worker, observed)
}

async fn next(calls: &mut mpsc::UnboundedReceiver<Call>) -> Call {
    timeout(REFRESH + IPC_TIMEOUT + RETRY_MAX, calls.recv())
        .await
        .expect("worker did not make an IPC call")
        .expect("worker stopped")
}

#[tokio::test(start_paused = true)]
async fn shares_launcher_and_game_sessions_then_clears_on_disable_and_quit() {
    let (updates, worker, mut calls) = start([]);
    tokio::task::yield_now().await;
    assert!(calls.try_recv().is_err());
    for (status, call) in [
        (Status::On(HOME), Call::Publish(HOME)),
        (Status::On(F1), Call::Publish(F1)),
        (Status::On(HOME), Call::Publish(HOME)),
        (Status::Off, Call::Clear),
    ] {
        updates.send_replace(status);
        assert_eq!(next(&mut calls).await, call);
    }
    advance(REFRESH * 2).await;
    updates.send_replace(Status::On(OVERCOOKED));
    assert_eq!(next(&mut calls).await, Call::Publish(OVERCOOKED));
    updates.send_replace(Status::Shutdown);
    worker.await.unwrap();
    assert_eq!(calls.recv().await, Some(Call::Clear));
    assert_eq!(calls.recv().await, None);
}

#[tokio::test(start_paused = true)]
async fn backs_off_when_discord_is_unavailable_and_resends_the_latest_activity() {
    let (updates, worker, mut calls) = start([Some(false), None, Some(true), Some(false)]);
    updates.send_replace(Status::On(HOME));
    assert_eq!(next(&mut calls).await, Call::Publish(HOME));
    assert_eq!(next(&mut calls).await, Call::Disconnect);
    let offline = Instant::now();
    updates.send_replace(Status::On(F1));
    assert_eq!(next(&mut calls).await, Call::Publish(F1));
    assert!(offline.elapsed() >= RETRY_FIRST);

    let stalled = Instant::now();
    updates.send_replace(Status::On(HOME));
    updates.send_replace(Status::On(OVERCOOKED));
    assert_eq!(next(&mut calls).await, Call::Disconnect);
    assert!(stalled.elapsed() >= IPC_TIMEOUT);
    let timed_out = Instant::now();
    assert_eq!(next(&mut calls).await, Call::Publish(OVERCOOKED));
    assert!(timed_out.elapsed() >= RETRY_FIRST * 2);

    let connected = Instant::now();
    assert_eq!(next(&mut calls).await, Call::Publish(OVERCOOKED));
    assert!(connected.elapsed() >= REFRESH);
    assert_eq!(next(&mut calls).await, Call::Disconnect);
    let closed = Instant::now();
    assert_eq!(next(&mut calls).await, Call::Publish(OVERCOOKED));
    assert!(closed.elapsed() >= RETRY_FIRST);
    drop(updates);
    worker.await.unwrap();
    assert_eq!(calls.recv().await, Some(Call::Clear));
}

#[test]
fn activities_include_elapsed_time_artwork_and_the_community_button() {
    for (activity, image) in [
        (HOME, "launcher"),
        (F1, "f1_25"),
        (OVERCOOKED, "overcooked_2"),
        (F1_MANAGER, "f1_manager_24"),
    ] {
        let payload = serde_json::to_value(activity.payload()).unwrap();
        assert_eq!(payload["timestamps"]["start"], activity.since);
        assert_eq!(payload["assets"]["large_image"], image);
        assert_eq!(payload["buttons"][0]["url"], crate::ui::discord::INVITE);
    }
}
