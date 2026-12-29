use swofty_core::game::GameId;
use swofty_core::session::SessionRecord;

use crate::services::discord_presence::Activity;

use super::Shell;

impl Shell {
    pub(super) fn update_discord_presence(&self) {
        if !self.discord_presence.available() || !self.prefs.discord_rich_presence {
            self.discord_presence.update(false, None);
            return;
        }
        let f1 = f1_activity(
            self.launching.launch.as_ref().map(|launch| launch.at),
            self.game.session.as_ref(),
            !self.game.processes.is_empty(),
        );
        let sides = self.games.sides.iter().filter_map(|side| {
            let run = side.run.as_ref()?;
            Some(Activity {
                game: Some(side.game()),
                since: run.at,
            })
        });
        let game = f1.into_iter().chain(sides).max_by_key(|activity| activity.since);
        self.discord_presence.update(true, game);
    }
}

fn f1_activity(launch_at: Option<f64>, session: Option<&SessionRecord>, running: bool) -> Option<Activity> {
    let launch_at = launch_at?;
    let session = session?;
    let started = session.started?;
    (running && session.ended.is_none() && started >= launch_at).then_some(Activity {
        game: Some(GameId::F1_25),
        since: started as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_running_game_from_this_launch_is_shared() {
        let mut session = SessionRecord {
            dir: "session".into(),
            request_id: None,
            started: None,
            ended: None,
            exit_code: None,
            end: None,
            gpu_memory: None,
        };
        assert_eq!(f1_activity(Some(100.0), Some(&session), true), None);
        session.started = Some(99.0);
        assert_eq!(f1_activity(Some(100.0), Some(&session), true), None);
        session.started = Some(105.5);
        assert_eq!(f1_activity(None, Some(&session), true), None);
        assert_eq!(
            f1_activity(Some(100.0), Some(&session), true),
            Some(Activity {
                game: Some(GameId::F1_25),
                since: 105
            })
        );
        assert_eq!(f1_activity(Some(100.0), Some(&session), false), None);
        session.ended = Some(125.0);
        assert_eq!(f1_activity(Some(100.0), Some(&session), true), None);
    }
}
