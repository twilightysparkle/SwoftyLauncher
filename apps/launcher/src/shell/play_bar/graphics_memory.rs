use std::collections::BTreeSet;

use gpui_kit::*;
use swofty_core::diagnostics::gpu_memory::{Dismissed, GpuMemory};
use swofty_core::game::GameId;
use swofty_core::manifest::Category;
use swofty_core::session::SessionRecord;
use swofty_i18n::{tr, trf, trn};

use crate::services::library::Source;
use crate::shell::Shell;

/// What to say before Play after a session that ran out of graphics memory and ended badly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub headline: String,
    pub help: String,
    /// Whether to link to the Library, where the imported cars and liveries are.
    pub library: bool,
}

fn gigabytes(mib: u64) -> String {
    format!("{:.1}", mib as f64 / 1024.0)
}

fn words(memory: &GpuMemory, imported: usize) -> Notice {
    let headline = trf!(
        "Your last session needed more graphics memory than your card could give it ({used} GB of {given} GB).",
        used = gigabytes(memory.used_mib),
        given = gigabytes(memory.budget_mib)
    );
    let help = match imported {
        0 => tr("Turn off cars and liveries you don't use, or lower the texture quality.").to_owned(),
        n => trn(
            n,
            "{count} imported car or livery add-on is on. Turn off the ones you don't use, or lower the texture quality.",
            "{count} imported car and livery add-ons are on. Turn off the ones you don't use, or lower the texture quality.",
        ),
    };
    Notice {
        headline,
        help,
        library: imported > 0,
    }
}

/// `on` is the add-ons turned on now, `imported` how many of them are imported cars or liveries.
pub(crate) fn notice(
    session: &SessionRecord,
    on: &BTreeSet<String>,
    imported: usize,
    dismissed: Option<&Dismissed>,
) -> Option<Notice> {
    let memory = session.gpu_memory.as_ref()?;
    if !memory.warns(session.end.as_ref()?) {
        return None;
    }
    let closed = dismissed.is_some_and(|d| d.session == session.dir.to_string_lossy() || &d.addons == on);
    (!closed).then(|| words(memory, imported))
}

impl Shell {
    fn addons_on(&self) -> BTreeSet<String> {
        self.library
            .addons
            .iter()
            .filter(|a| a.enabled)
            .map(|a| a.manifest.id.clone())
            .collect()
    }

    pub(super) fn graphics_memory_notice(&self) -> Option<Notice> {
        if self.games.active != GameId::F1_25 {
            return None;
        }
        let imported = self
            .library
            .addons
            .iter()
            .filter(|a| a.enabled && a.source == Source::Importer && a.category() == Some(Category::Cars))
            .count();
        notice(
            self.game.session.as_ref()?,
            &self.addons_on(),
            imported,
            self.prefs.graphics_memory_dismissed.as_ref(),
        )
    }

    pub(super) fn dismiss_graphics_memory(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.game.session.as_ref() else {
            return;
        };
        let dismissed = Dismissed {
            session: session.dir.to_string_lossy().into_owned(),
            addons: self.addons_on(),
        };
        let mut config = self.store.config();
        config.graphics_memory_dismissed = Some(dismissed.clone());
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
        }
        self.prefs.graphics_memory_dismissed = Some(dismissed);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use swofty_core::diagnostics::gpu_memory::{Dismissed, GpuMemory};
    use swofty_core::session::{Ending, SessionEnd, SessionRecord};

    use super::notice;

    fn session(dir: &str, end: Ending) -> SessionRecord {
        SessionRecord {
            dir: dir.into(),
            request_id: None,
            started: None,
            ended: None,
            exit_code: None,
            end: Some(SessionEnd {
                end,
                exit_code: None,
                crash_code: None,
                fault: None,
                reason: String::new(),
            }),
            gpu_memory: Some(GpuMemory {
                used_mib: 12657,
                budget_mib: 6908,
                seconds_over: 600,
                hung: false,
            }),
        }
    }

    fn on(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_crash_over_the_limit_is_told_with_the_figures() {
        let n = notice(&session("one", Ending::Crash), &on(&["a.b"]), 0, None).unwrap();
        assert_eq!(
            n.headline,
            "Your last session needed more graphics memory than your card could give it (12.4 GB of 6.7 GB)."
        );
        assert_eq!(
            n.help,
            "Turn off cars and liveries you don't use, or lower the texture quality."
        );
        assert!(!n.library);
        assert_eq!(notice(&session("one", Ending::Quit), &on(&[]), 0, None), None);
    }

    #[test]
    fn imported_cars_and_liveries_are_counted_and_linked() {
        let n = notice(&session("one", Ending::Crash), &on(&["a.b"]), 15, None).unwrap();
        assert_eq!(
            n.help,
            "15 imported car and livery add-ons are on. Turn off the ones you don't use, or lower the texture quality."
        );
        assert!(n.library);
    }

    #[test]
    fn a_closed_notice_stays_closed_for_its_session_and_its_add_ons() {
        let closed = Dismissed {
            session: "one".into(),
            addons: on(&["a.b"]),
        };
        let shows =
            |dir, ids: &[&str]| notice(&session(dir, Ending::Crash), &on(ids), 0, Some(&closed)).is_some();
        assert!(!shows("one", &["c.d"]));
        assert!(!shows("two", &["a.b"]));
        assert!(shows("two", &["a.b", "c.d"]));
    }
}
