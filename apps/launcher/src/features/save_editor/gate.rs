//! The DB Editor while F1 Manager 2024 runs. The game keeps the career it loaded and writes it back at its next save,
//! so the editor only reads until the game closes. If the game saved over the open career meanwhile, the editor reads
//! it again and never writes over the game's save. A multiplayer room's
//! career is the host's to edit: on a player's launcher the editor only reads it, and on the host's launcher saving
//! the room's save sends the edit to the players.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::assets::IconName;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::Career;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, RoomCareer};
use swofty_i18n::{tr, trf};

use super::Opened;
use super::autosave::Autosave;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::Callout;
use crate::ui::scale::px;
use crate::ui::tokens::space::GUTTER;

/// The banner's text while the game runs; a write gives the same refusal when it finds the game running.
pub(crate) fn running_text() -> &'static str {
    tr(
        "F1 Manager 2024 is running. Close the game to edit careers: it keeps the loaded career and its next save would replace your changes.",
    )
}

/// Why the save at `path` of the career `key` can't be written now; None when it can. The save of a room this launcher
/// is in is written only when the edit also goes to the room (`sent`), even while the room isn't on the page yet.
pub(crate) fn refusal(running: bool, sent: bool, root: &Path, key: &str, path: &Path) -> Option<String> {
    if running {
        return Some(running_text().to_owned());
    }
    let code = mp::room_of_save(root, key, path).filter(|_| !sent)?;
    Some(trf!(
        "This is the career of room {code}. Its host edits it from the room's page under Multiplayer.",
        code = code
    ))
}

/// What holds the editor to reading only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gate {
    /// F1 Manager 2024 is running.
    pub(crate) game: bool,
    /// What the open save is to the multiplayer room this launcher is in.
    pub(crate) room: RoomCareer,
}

impl Gate {
    /// Why nothing can be changed now, short enough for a button's tooltip; None when edits can be made.
    pub(crate) fn why(&self) -> Option<&'static str> {
        match (self.game, self.room) {
            (true, _) => Some(tr("Close F1 Manager 2024 to edit")),
            (false, RoomCareer::Member) => Some(tr("Only the host can edit a room career")),
            (false, RoomCareer::Copy) => Some(tr("Open the room's own save to edit this career")),
            (false, _) => None,
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.why().is_none()
    }
}

/// What the open save becomes to the room: from `was`, with the save of the career key and path `open` and the room
/// `room` this launcher is in now. Gives the new mode and whether the module is told the host's editor now holds the
/// room's save (`Some(true)`) or has let it go (`Some(false)`); None when nothing changes, or while a save is being
/// written (`saving`), after which the check runs again.
pub(crate) fn regate(
    was: RoomCareer,
    saving: bool,
    open: Option<(&str, &Path)>,
    room: Option<&mp::Room>,
) -> Option<(RoomCareer, Option<bool>)> {
    if saving {
        return None;
    }
    let now = open.map_or(RoomCareer::Not, |(key, path)| RoomCareer::of(room, key, path));
    if now == was {
        return None;
    }
    let host = |r: RoomCareer| r == RoomCareer::Host;
    Some((now, (host(was) != host(now)).then_some(host(now))))
}

/// How often the host's launcher renews the DB Editor's hold on the room's career while the editor has it open. The
/// module lets a hold lapse three minutes after the last renewal, so a launcher that stopped holds nothing for long.
pub(crate) const RENEW: Duration = Duration::from_secs(60);

/// The DB Editor's lease on the room's career, as this launcher keeps it.
#[derive(Debug, Default)]
pub(crate) struct Lease {
    /// When the module was last told the editor holds the room's career; None once it was told it let go.
    pub(crate) renewed: Option<Instant>,
    /// Whether this launcher has looked at its room since it started.
    pub(crate) seen: bool,
}

/// Whether the room `room` records a hold of the host's DB Editor on its career, for the lease; None outside a room
/// or with a module that doesn't take the host's edits ([`mp::Room::host_edits`]), which gets no lease calls.
pub(crate) fn lease_room(room: Option<&mp::Room>) -> Option<bool> {
    room.filter(|r| r.host_edits)
        .map(|r| r.host && r.editing.is_some())
}

/// What the host's launcher tells the module of the DB Editor's hold at `now`: renew it (`Some(true)`) while the
/// editor holds the room's career (`holds`) and [`RENEW`] has passed since `renewed`; let go (`Some(false)`) on this
/// launcher's `first` look at the room when the room records a hold (`recorded`) the editor doesn't have, one a
/// launcher that stopped left behind. None when there is nothing to say.
pub(crate) fn lease(
    holds: bool,
    renewed: Option<Instant>,
    first: bool,
    recorded: bool,
    now: Instant,
) -> Option<bool> {
    if holds {
        return renewed
            .is_none_or(|at| now.saturating_duration_since(at) >= RENEW)
            .then_some(true);
    }
    (first && recorded).then_some(false)
}

/// Whether edits can be made: a career is open, it isn't being written and nothing in `gate` holds it.
pub(crate) fn editable(saving: bool, gate: Gate, open: bool) -> bool {
    open && !saving && gate.open()
}

/// Whether the score buttons take clicks: an open career that can be edited, or one that is away being written, whose
/// clicks wait for it. A career that is here while `saving` is being put back as it was, and one that is `reading`
/// is about to be replaced; a click on either would be lost, or written over the file just restored.
pub(crate) fn steppable(saving: bool, reading: bool, gate: Gate, open: bool, here: bool) -> bool {
    open && !reading && saving != here && gate.open()
}

/// What happens to the open career when the game closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnClose {
    /// The game didn't write the save: editing carries on, and edits that waited are written.
    Carry,
    /// The game wrote it: it is read again, and edits that waited are dropped rather than written over it.
    Reload,
}

pub(crate) fn on_close(written: bool) -> OnClose {
    match written {
        false => OnClose::Carry,
        true => OnClose::Reload,
    }
}

/// When a file was last written and how long it is, to tell whether anything wrote it since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    pub(crate) fn of(path: &Path) -> Option<Stamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Stamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

impl Opened {
    /// Whether something other than the editor wrote the save since it was read or last saved.
    pub(crate) fn written_elsewhere(&self) -> bool {
        self.career
            .as_ref()
            .is_some_and(|c| Stamp::of(&c.path) != self.stamp)
    }
}

impl Shell {
    /// Follows F1 Manager 2024 starting and closing, as the game probe sees it.
    pub(crate) fn career_game_running(&mut self, running: bool, cx: &mut Context<Self>) {
        let e = &mut self.save_editor;
        if e.gate.game == running {
            return;
        }
        e.gate.game = running;
        e.cell = None;
        e.bulk = None;
        cx.notify();
        if running {
            return;
        }
        let Some(open) = e.open.as_ref() else {
            self.list_career_saves(cx);
            return;
        };
        if e.saving {
            return;
        }
        match on_close(open.written_elsewhere()) {
            OnClose::Carry => self.career_save(cx),
            OnClose::Reload => self.career_reread(true, cx),
        }
    }

    /// Reads the open career again from its save, at the same place, dropping edits not saved; `told` says so in a
    /// notice.
    pub(crate) fn career_reread(&mut self, told: bool, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_ref() else {
            return;
        };
        let Some(path) = open.career.as_ref().map(|c| c.path.clone()) else {
            return;
        };
        if self.save_editor.opening.is_some() {
            return;
        }
        self.save_editor.opening = Some(path.clone());
        let started = Instant::now();
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { Career::open_dressed(&path, &root).map_err(|e| e.to_string()) }
                })
                .await;
            this.update(cx, |this, cx| {
                this.save_editor.opening = None;
                this.career_reread_done(path, read, told, started, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn career_reread_done(
        &mut self,
        path: PathBuf,
        read: Result<Career, String>,
        told: bool,
        started: Instant,
        cx: &mut Context<Self>,
    ) {
        let career = match read {
            Ok(career) => career,
            Err(_) if !path.is_file() => {
                crate::app::app_log::note(&format!(
                    "db editor: {} is gone, back to the list",
                    path.display()
                ));
                self.close_career_now(cx);
                return;
            }
            Err(e) => {
                crate::app::app_log::action("read a career again").failed(&e);
                if let Some(open) = self
                    .save_editor
                    .open
                    .as_mut()
                    .filter(|o| o.career.as_ref().is_some_and(|c| c.path == path))
                {
                    open.auto.failed(e.clone());
                }
                post(Notification::error(e), cx);
                return;
            }
        };
        let Some(open) = self
            .save_editor
            .open
            .as_mut()
            .filter(|o| o.career.as_ref().is_some_and(|c| c.path == path))
        else {
            return;
        };
        crate::app::app_log::note(&format!(
            "db editor: read {} again in {} ms",
            path.display(),
            started.elapsed().as_millis()
        ));
        let lost = open.dirty();
        open.career = Some(career);
        open.auto = Autosave::default();
        open.stamp = Stamp::of(&path);
        open.found = None;
        open.person = None;
        open.inbox.letter = None;
        self.save_editor.cell = None;
        self.save_editor.bulk = None;
        if told {
            let text = match lost {
                true => trf!(
                    "F1 Manager 2024 saved {name} while it was open, so the editor read it again. Edits the editor hadn't written yet were dropped.",
                    name = open.name
                ),
                false => trf!(
                    "F1 Manager 2024 saved {name} while it was open, so the editor read it again.",
                    name = open.name
                ),
            };
            post(Notification::info(text), cx);
        }
        self.career_reload(cx);
    }

    /// Sets what the open save is to the room this launcher is in, and tells the module when the host's editor opens
    /// or closes the room's save, so players' copies wait meanwhile. It runs when a save opens or closes, whenever the
    /// room changes (a join, a leave, the room closing, a new host) and when a write ends, since nothing changes while
    /// a save is being written.
    pub(crate) fn career_room_check(&mut self, cx: &mut Context<Self>) {
        let e = &self.save_editor;
        let room = self.manager.view.room.as_ref();
        let open = e
            .open
            .as_ref()
            .and_then(|o| o.career.as_ref())
            .filter(|_| room.is_some())
            .and_then(|c| c.meta().map(|m| (m.career_id, c.path.clone())));
        let Some((now, editing)) = regate(
            e.gate.room,
            e.saving,
            open.as_ref().map(|(k, p)| (k.as_str(), p.as_path())),
            room,
        ) else {
            return;
        };
        self.save_editor.gate.room = now;
        if let Some(on) = editing {
            self.career_hold(on, cx);
        }
        cx.notify();
    }

    /// Keeps the DB Editor's hold on the room's career as a lease: renewed every [`RENEW`] while the editor has the
    /// room's save open on the host's launcher, and a hold this launcher left from before it started let go on its
    /// first look at the room. Runs each second with the Multiplayer page's tick.
    pub(crate) fn career_lease(&mut self, cx: &mut Context<Self>) {
        let Some(recorded) = lease_room(self.manager.view.room.as_ref()) else {
            return;
        };
        let e = &mut self.save_editor;
        let first = !std::mem::replace(&mut e.lease.seen, true);
        let holds = e.gate.room == RoomCareer::Host;
        if let Some(on) = lease(holds, e.lease.renewed, first, recorded, Instant::now()) {
            self.career_hold(on, cx);
        }
    }

    /// Tells the module the DB Editor holds the room's career (`on`, which also renews the lease) or let it go.
    fn career_hold(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_editor.lease.renewed = on.then(Instant::now);
        if let Some(client) = mp::loaded() {
            cx.background_executor()
                .spawn(async move { client.career_editing(on).ok() })
                .detach();
        }
    }

    /// The banner at the top of the DB Editor while the game holds it, or nothing.
    pub(crate) fn career_gate_banner(&self) -> Option<AnyElement> {
        let gate = self.save_editor.gate;
        let callout = if gate.game {
            Callout::warning(running_text()).icon(IconName::Gamepad2)
        } else if self.save_editor.open.is_some()
            && let Some(text) = self.career_room_text()
        {
            Callout::info(text).icon(IconName::Users)
        } else {
            return None;
        };
        Some(
            div()
                .px(px(GUTTER))
                .pb(px(14.))
                .flex_shrink_0()
                .child(callout)
                .into_any_element(),
        )
    }
}

impl Shell {
    fn career_room_text(&self) -> Option<String> {
        let code = self
            .manager
            .view
            .room
            .as_ref()
            .map(|r| r.code.clone())
            .unwrap_or_default();
        Some(match self.save_editor.gate.room {
            RoomCareer::Not => return None,
            RoomCareer::Host => trf!(
                "This is the career of room {code}. Each edit is saved and sent to the players, who take it before their next session; their changes wait while it is open here.",
                code = code
            ),
            RoomCareer::Member => trf!(
                "Only the host can edit a room career. This is the career of room {code}; the host's edits reach you with the room's next version.",
                code = code
            ),
            RoomCareer::Copy => trf!(
                "This is another save of room {code}'s career. Only the room's own save reaches the players: open that one to edit.",
                code = code
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn score_clicks_wait_for_a_write_and_stop_while_a_save_is_put_back() {
        let free = Gate::default();
        let running = Gate {
            game: true,
            ..Gate::default()
        };
        assert!(steppable(false, false, free, true, true));
        assert!(
            steppable(true, false, free, true, false),
            "written: the click waits"
        );
        assert!(!steppable(true, false, free, true, true), "being put back");
        assert!(!steppable(false, true, free, true, true), "being read again");
        assert!(!steppable(false, false, running, true, true));
        assert!(!steppable(true, false, running, true, false));
        assert!(!steppable(false, false, free, false, false));
    }

    #[test]
    fn nothing_changes_while_the_game_runs() {
        let free = Gate::default();
        let running = Gate {
            game: true,
            ..Gate::default()
        };
        assert!(editable(false, free, true));
        assert!(!editable(false, running, true));
        assert!(!editable(true, free, true));
        assert!(!editable(false, free, false));
        assert_eq!(free.why(), None);
        assert!(running.why().is_some());
        let both = Gate {
            game: true,
            room: RoomCareer::Member,
        };
        assert_eq!(both.why(), running.why());
    }

    #[test]
    fn an_open_save_is_gated_again_as_the_room_changes() {
        let slot = Path::new("/saves/save1.sav");
        let room = |host| mp::Room {
            code: "F1-ABC123".into(),
            host,
            slot: Some(slot.to_path_buf()),
            career_key: Some("K1".into()),
            host_edits: true,
            ..mp::Room::default()
        };
        let open = Some(("K1", slot));
        let (member, host) = (room(false), room(true));
        assert_eq!(
            regate(RoomCareer::Not, false, open, Some(&member)),
            Some((RoomCareer::Member, None)),
            "a member who joins with the room's save open reads it only"
        );
        assert_eq!(regate(RoomCareer::Member, false, open, Some(&member)), None);
        assert_eq!(
            regate(RoomCareer::Member, false, open, Some(&host)),
            Some((RoomCareer::Host, Some(true))),
            "the room handed to this player: its editor holds the save"
        );
        assert_eq!(
            regate(RoomCareer::Host, false, open, None),
            Some((RoomCareer::Not, Some(false))),
            "the room left or closed: the hold goes"
        );
        assert_eq!(
            regate(RoomCareer::Member, false, None, Some(&member)),
            Some((RoomCareer::Not, None)),
            "the save closed"
        );
        assert_eq!(
            regate(RoomCareer::Not, true, open, Some(&member)),
            None,
            "nothing while a save is written"
        );
        assert_eq!(
            regate(RoomCareer::Not, false, open, Some(&member)),
            Some((RoomCareer::Member, None)),
            "and the check after the write sees the room"
        );
        let first = |host| mp::Room {
            host_edits: false,
            ..room(host)
        };
        for r in [first(true), first(false)] {
            assert_eq!(
                regate(RoomCareer::Not, false, open, Some(&r)),
                None,
                "a module without the host's edits leaves the editor as it was and tells it nothing"
            );
        }
    }

    #[test]
    fn a_room_from_the_first_published_module_gets_no_lease_calls() {
        let first: mp::Room = serde_json::from_value(serde_json::json!({
            "code": "F1-ABC123", "name": "Room", "host": true, "user": "100", "career": "c1",
            "career_key": "K1", "slot": "/saves/save1.sav", "team": 2, "version": 3, "members": [],
        }))
        .unwrap();
        assert_eq!(lease_room(Some(&first)), None);
        assert_eq!(lease_room(None), None);
        let now = mp::Room {
            host_edits: true,
            editing: Some(1),
            ..first
        };
        assert_eq!(lease_room(Some(&now)), Some(true));
    }

    #[test]
    fn the_hosts_editor_renews_its_hold_each_minute_and_a_restart_lets_go_of_an_old_one() {
        let t = Instant::now();
        let later = |secs| t + Duration::from_secs(secs);
        assert_eq!(lease(true, None, false, false, t), Some(true));
        assert_eq!(lease(true, Some(t), false, true, later(59)), None);
        assert_eq!(lease(true, Some(t), false, true, later(60)), Some(true));
        assert_eq!(
            lease(true, Some(t), true, true, later(1)),
            None,
            "a hold the editor has now is kept on the first look"
        );
        assert_eq!(
            lease(false, None, true, true, t),
            Some(false),
            "a launcher that starts lets go of the hold it left"
        );
        assert_eq!(lease(false, None, false, true, t), None, "only on the first look");
        assert_eq!(
            lease(false, None, true, false, t),
            None,
            "no hold, nothing to say"
        );
        assert!(
            RENEW.as_secs() * 3 <= 180,
            "renewed well inside the module's lease"
        );
    }

    #[test]
    fn a_room_career_is_read_only_but_on_the_hosts_own_save() {
        let room = |room| Gate {
            room,
            ..Gate::default()
        };
        assert!(editable(false, room(RoomCareer::Host), true));
        assert!(editable(false, room(RoomCareer::Not), true));
        assert!(!editable(false, room(RoomCareer::Member), true));
        assert!(!editable(false, room(RoomCareer::Copy), true));
        assert_eq!(
            room(RoomCareer::Member).why(),
            Some("Only the host can edit a room career")
        );
        assert_ne!(room(RoomCareer::Copy).why(), room(RoomCareer::Member).why());
    }

    #[test]
    fn a_save_of_the_room_is_never_written_without_the_room() {
        let root = std::env::temp_dir().join(format!("swofty-gate-room-{}", std::process::id()));
        let mp = root.join("games/f1_manager_24/mp");
        std::fs::create_dir_all(&mp).unwrap();
        let slot = root.join("save4.sav");
        std::fs::write(
            mp.join("room.json"),
            serde_json::json!({ "code": "F1-ABC123", "slot": slot, "career_key": "K1" }).to_string(),
        )
        .unwrap();
        let why = |running, sent, path: &Path| refusal(running, sent, &root, "K1", path);
        assert!(why(false, false, &slot).is_some_and(|w| w.contains("F1-ABC123")));
        assert_eq!(why(false, true, &slot), None, "the host's edit goes to the room");
        assert_eq!(why(true, true, &slot).as_deref(), Some(running_text()));
        assert_eq!(refusal(false, false, &root, "K2", &root.join("save5.sav")), None);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(why(false, false, &slot), None, "the room was left");
    }

    #[test]
    fn a_closed_game_that_saved_is_read_again_and_one_that_did_not_lets_edits_be_written() {
        assert_eq!(on_close(false), OnClose::Carry);
        assert_eq!(on_close(true), OnClose::Reload);
    }

    #[test]
    fn a_stamp_changes_when_the_file_is_written_again() {
        let dir = std::env::temp_dir().join(format!("swofty-gate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("save0.sav");
        std::fs::write(&file, b"one").unwrap();
        let first = Stamp::of(&file);
        assert!(first.is_some());
        assert_eq!(Stamp::of(&file), first);
        std::fs::write(&file, b"longer").unwrap();
        assert_ne!(Stamp::of(&file), first);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(Stamp::of(&file), None);
    }
}
