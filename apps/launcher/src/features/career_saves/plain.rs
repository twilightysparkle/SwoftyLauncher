use std::path::Path;

use swofty_core::saves::plain::{Event, Plain, Source, inject, mode_of};
use swofty_core::stdlib::careers::{guid_of, unowned_mode};
use swofty_i18n::{tr, trf};

use super::state::Entry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Older {
    pub(super) generation: u64,
    pub(super) at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlainCareer {
    pub(super) mode: String,
    pub(super) container: String,
    pub(super) guid: String,
    pub(super) name: String,
    pub(super) place: Option<String>,
    pub(super) last_played: i64,
    pub(super) source: Source,
    /// The game registered the career's container, so the store lists the game's own careers.
    pub(super) registered: bool,
    pub(super) waiting: bool,
}

impl PlainCareer {
    pub(super) fn lives(&self) -> String {
        match self.source {
            Source::Game => trf!("In the game's save · {container}", container = self.container),
            Source::Kept => trf!("Kept by the launcher · {container}", container = self.container),
            Source::Injected => trf!(
                "Put back by the launcher · {container}",
                container = self.container
            ),
            Source::Other => self.container.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlainView {
    pub(super) source: String,
    pub(super) generation: u64,
    pub(super) written_at: i64,
    pub(super) event: Event,
    pub(super) careers: Vec<PlainCareer>,
    pub(super) modes: Vec<PlainMode>,
    pub(super) answers: Vec<inject::Answer>,
}

/// One mode: its two containers, `gm_<mode>` and `<mode>_SaveSlotGameModeComponent`, restore as a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlainMode {
    pub(super) mode: String,
    pub(super) containers: Vec<String>,
    pub(super) waiting: bool,
    /// A removal of the mode's kept containers waits for Play.
    pub(super) removing: bool,
    /// The newest generation holds both halves as containers no loaded mode claimed, and no installed addon gives
    /// the mode: the career can be removed from the launcher's keep.
    pub(super) unowned: bool,
    pub(super) older: Vec<Older>,
}

impl PlainView {
    /// Whether the store holds the game's own careers. On the EA build it never does, only the kept ones.
    pub(super) fn lists_the_game(&self) -> bool {
        self.careers.iter().any(|c| c.registered)
    }

    /// The careers of the core's index that go beside the store's: none when the store lists the game's own, else
    /// every one whose save slot the store doesn't show already.
    pub(super) fn beside<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        if self.lists_the_game() {
            return Vec::new();
        }
        let shown = |e: &Entry| {
            guid_of(&e.l.career).is_some_and(|g| {
                self.careers
                    .iter()
                    .any(|c| c.guid.trim_start_matches("0x").eq_ignore_ascii_case(g))
            })
        };
        entries.iter().filter(|e| !shown(e)).collect()
    }

    /// The careers of `mode` the page shows, by name and place.
    pub(super) fn names_of(&self, mode: &str) -> Vec<String> {
        self.careers
            .iter()
            .filter(|c| c.mode == mode)
            .map(|c| match &c.place {
                Some(place) => format!("{} ({place})", c.name),
                None => c.name.clone(),
            })
            .collect()
    }

    pub(super) fn answer_line(&self) -> Option<String> {
        let a = self.answers.last()?;
        Some(match a.ok {
            true => trf!("The game applied the last restore: {detail}", detail = a.detail),
            false => trf!(
                "The game could not apply the last restore: {detail}",
                detail = a.detail
            ),
        })
    }

    pub(super) fn waiting_line(&self) -> Option<&'static str> {
        self.modes
            .iter()
            .any(|m| m.waiting)
            .then(|| tr("A restore is waiting. The game applies it the next time you press Play."))
    }

    pub(super) fn removing_line(&self) -> Option<&'static str> {
        self.modes
            .iter()
            .any(|m| m.removing)
            .then(|| tr("A removal is waiting. The game applies it the next time you press Play."))
    }
}

fn place(season: Option<u32>, round: Option<u32>) -> Option<String> {
    match (season, round) {
        (Some(s), Some(r)) => Some(trf!("Season {season} · Round {round}", season = s, round = r)),
        (Some(s), None) => Some(trf!("Season {season}", season = s)),
        _ => None,
    }
}

impl Older {
    pub(super) fn stamp(&self) -> String {
        let t = swofty_core::social::clock::local(self.at);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} · #{}",
            t.year,
            t.month,
            t.day_of_month,
            t.hour,
            t.minute,
            self.at.rem_euclid(60),
            self.generation
        )
    }
}

pub(super) fn build_plain(root: &Path, source: &str, given: &[String]) -> Option<PlainView> {
    let plain = Plain::of_source(root, source);
    let gens = plain.generations();
    let newest = gens.first()?;
    let mut pending = plain.pending();
    pending.extend(plain.applying());
    let signature = |m: &swofty_core::saves::plain::Manifest, mode: &str| -> Option<String> {
        let halves: Vec<String> = m.halves(mode).map(|c| c.sha256.clone()).collect();
        (!halves.is_empty()).then(|| halves.join("+"))
    };
    let modes: Vec<PlainMode> = newest
        .modes()
        .into_iter()
        .map(|mode| {
            let mut seen: std::collections::HashSet<_> = signature(newest, &mode).into_iter().collect();
            let mut older = Vec::new();
            for m in gens.iter().skip(1) {
                let Some(sig) = signature(m, &mode) else {
                    continue;
                };
                if !seen.insert(sig) {
                    continue;
                }
                older.push(Older {
                    generation: m.generation,
                    at: m.written_at,
                });
            }
            let containers: Vec<String> = newest.halves(&mode).map(|c| c.name.clone()).collect();
            let kept = newest.halves(&mode).all(|c| c.source == Source::Kept);
            PlainMode {
                waiting: pending.iter().any(|r| !r.remove && mode_of(&r.container) == mode),
                removing: pending.iter().any(|r| r.remove && mode_of(&r.container) == mode),
                unowned: kept && unowned_mode(&mode, given),
                mode,
                containers,
                older,
            }
        })
        .collect();
    let careers = plain
        .careers()
        .into_iter()
        .map(|row| PlainCareer {
            waiting: pending
                .iter()
                .any(|r| !r.remove && mode_of(&r.container) == row.mode),
            place: place(row.slot.season, row.slot.round),
            last_played: row.slot.last_played,
            name: row.slot.name,
            guid: row.slot.guid,
            mode: row.mode,
            container: row.container,
            registered: row.registered,
            source: row.source,
        })
        .collect();
    Some(PlainView {
        source: source.to_owned(),
        generation: newest.generation,
        written_at: newest.written_at,
        event: newest.event,
        careers,
        modes,
        answers: plain.answers(),
    })
}
