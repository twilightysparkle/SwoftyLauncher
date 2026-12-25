//! The career editor on the Co-op page: the player who started a career queues changes to its calendar and its
//! drivers' seats and numbers, over what the career's game last wrote of them. Both games make the changes the
//! next time the career loads. The model is [`swofty_core::online::multiplayer::edits`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;
use swofty_core::install::Game;
use swofty_core::online::multiplayer::client as diag;
use swofty_core::online::multiplayer::edits::{
    BatchOutcome, CalendarHold, CareerEdits, CareerReport, Draft, DraftDriver, DraftRound, EditBatch, EditOp,
    Refusal, TrackPick, read_report, track_picks, wrong_tracks,
};
use swofty_core::online::multiplayer::matching::CAREER_PROFILE;
use swofty_core::online::multiplayer::types::SetCandidate;
use swofty_core::store::Store;
use swofty_core::tracks::SetTracks;
use swofty_i18n::{tr, trf, trn};

use super::career::career_title;
use super::room_dialog::dialog_card;
use super::state::RoomDialog;
use crate::shell::Shell;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::Tone;
use crate::ui::{Callout, Pill, badge, label};

/// The editor open for one career.
pub(crate) struct CareerEditor {
    pub(super) career_id: String,
    /// The sign-in it was opened for: another account never sees it.
    account: String,
    /// The game's report: `None` while it is read, `Some(None)` when the game hasn't written one.
    report: Option<Option<CareerReport>>,
    draft: Draft,
    picks: Vec<TrackPick>,
    /// Why no modded track is among `picks`, when this career's own build can't name them.
    no_modded: Option<&'static str>,
    /// The career's tracks that can't be among `picks`, since only the game knows their ids.
    in_game: Vec<String>,
    /// The weekends still to come that hold another track id than their track has in this career's own build.
    wrong: Vec<String>,
    edits: Option<CareerEdits>,
    listing: bool,
    sending: bool,
    dropping: Option<u64>,
    error: Option<String>,
    notice: Option<String>,
    /// The driver picked first for a swap.
    swap_from: Option<u32>,
    /// A debug build's preview: nothing is read or sent, and a sent batch only joins the waiting ones.
    demo: bool,
}

impl CareerEditor {
    fn new(career_id: String, account: String) -> Self {
        Self {
            career_id,
            account,
            report: None,
            draft: Draft::default(),
            picks: Vec::new(),
            no_modded: None,
            in_game: Vec::new(),
            wrong: Vec::new(),
            edits: None,
            listing: false,
            sending: false,
            dropping: None,
            error: None,
            notice: None,
            swap_from: None,
            demo: false,
        }
    }

    fn took_local(&mut self, local: LocalCareer) {
        if self.draft.is_empty() {
            self.draft = local.report.as_ref().map(Draft::new).unwrap_or_default();
        }
        self.report = Some(local.report);
        self.took_tracks(local.tracks);
    }

    fn took_tracks(&mut self, tracks: LocalTracks) {
        self.picks = tracks.picks;
        self.no_modded = tracks.no_modded;
        self.in_game = tracks.in_game;
        self.wrong = tracks.wrong;
    }

    /// Whether `r` still has the wrong track id its game reported: a track the draft gives it has the right one.
    fn marks(&self, r: &DraftRound) -> bool {
        !r.retracked && self.wrong.contains(&r.weekend)
    }

    fn took_list(&mut self, result: Result<CareerEdits, String>) {
        self.listing = false;
        match result {
            Ok(edits) => self.edits = Some(edits),
            Err(e) => self.error = Some(e),
        }
    }

    /// Why the calendar takes no change now, `Some(None)` while the waiting changes aren't known.
    fn held(&self) -> Option<Option<CalendarHold>> {
        let report = self.report.as_ref()?.as_ref()?;
        match &self.edits {
            Some(edits) => edits.calendar_hold(report).map(Some),
            None => Some(None),
        }
    }

    fn move_round(&mut self, from: u32, to: u32) {
        if self.held().is_none() {
            let r = self.draft.move_round(from, to);
            self.refused(r);
        }
    }

    fn set_track(&mut self, was: u32, pick: TrackPick) {
        if self.held().is_none() {
            let r = self.draft.set_track(was, pick);
            self.refused(r);
        }
    }

    /// Whether the draft can go out: its calendar changes can't while others wait or may wait.
    fn sendable(&self) -> bool {
        !self.sending
            && !self.listing
            && !self.draft.is_empty()
            && !(self.draft.changes_calendar() && self.held().is_some())
    }

    fn refused(&mut self, result: Result<(), Refusal>) {
        self.notice = None;
        self.error = result.err().map(|r| refusal_text(r).to_owned());
    }

    /// A preview's send: the draft joins the waiting batches.
    fn demo_send(&mut self, base_version: u64) {
        let edits = self.edits.get_or_insert_with(CareerEdits::default);
        let seq = edits.batches.iter().map(|b| b.seq).max().unwrap_or(edits.applied) + 1;
        edits.batches.push(EditBatch {
            seq,
            base_version,
            ops: self.draft.ops(),
            by: None,
            at: None,
            applied_version: None,
        });
        self.draft.clear();
        self.swap_from = None;
        self.notice =
            Some(tr("Sent. Both games make these changes the next time the career loads.").to_owned());
    }
}

fn refusal_text(r: Refusal) -> &'static str {
    match r {
        Refusal::NotEditable => tr("Only rounds after the current one that haven't started can change."),
        Refusal::Duplicate => tr("That track is already in the calendar."),
        Refusal::Player => tr("Your seats, your partner's and your racing numbers stay as they are."),
        Refusal::Unknown => tr("That isn't in this career any more. Load it again and reopen the editor."),
        Refusal::Same => tr("That changes nothing."),
        Refusal::Full => tr("That's as many changes as one batch takes. Send these first."),
    }
}

/// What this PC knows of a career: its game's last report and the tracks a round can race instead.
#[derive(Default)]
struct LocalCareer {
    report: Option<CareerReport>,
    tracks: LocalTracks,
}

#[derive(Clone, Default)]
struct LocalTracks {
    picks: Vec<TrackPick>,
    no_modded: Option<&'static str>,
    in_game: Vec<String>,
    wrong: Vec<String>,
}

impl LocalTracks {
    /// These tracks while the room server doesn't have the ids the career's modded ones keep: the partner's PC may
    /// give them others.
    fn without_modded(mut self) -> Self {
        self.picks.retain(|t| !t.modded);
        self.no_modded = Some(tr(
            "Modded tracks aren't offered yet: the player who started this career has to host it once with its current addons, so its tracks have the same numbers on both PCs.",
        ));
        self
    }
}

fn season_of(report: &CareerReport) -> Vec<String> {
    let rounds = report.calendar.iter().flat_map(|c| &c.rounds);
    rounds.map(|r| r.weekend.clone()).collect()
}

/// Reads the career's report its game wrote last, and the game's own tracks its rounds can race. Nothing here waits
/// for the server.
fn read_local(data: &Path, dir: Option<PathBuf>, career_id: &str) -> LocalCareer {
    let Some(dir) = dir else {
        return LocalCareer::default();
    };
    let Some(report) = read_report(data, &dir, career_id) else {
        return LocalCareer::default();
    };
    let stock = Game::locate(data, dir)
        .ok()
        .and_then(|game| swofty_core::tracks::stock(data, &game).ok());
    LocalCareer {
        tracks: LocalTracks {
            picks: stock
                .map(|t| track_picks(&t.tracks, &season_of(&report)))
                .unwrap_or_default(),
            no_modded: Some(tr("Reading the career's modded tracks…")),
            ..Default::default()
        },
        report: Some(report),
    }
}

/// The tracks of the career's own build for its rounds, or why no modded one is offered. Asks the server for the
/// career's addons, which can take a while.
fn read_tracks(
    data: &Path,
    dir: PathBuf,
    token: &str,
    career_id: &str,
    report: &CareerReport,
) -> Result<LocalTracks, &'static str> {
    let game = Game::locate(data, dir)
        .map_err(|_| tr("Modded tracks aren't offered: the game folder couldn't be read."))?;
    let (set, fixed) = diag::career_addons(token, career_id).map_err(|e| {
        diag::line(format!(
            "launcher: couldn't read career {career_id}'s addons: {e}"
        ));
        tr("Modded tracks aren't offered now: the career's addons couldn't be read. Try again in a moment.")
    })?;
    let tracks = tracks_for(data, &game, set, report)?;
    Ok(match fixed {
        Some(false) => tracks.without_modded(),
        _ => tracks,
    })
}

/// The tracks a career with the addons in `set` can race by its game's `report` and the build on this PC.
fn tracks_for(
    data: &Path,
    game: &Game,
    set: Option<Vec<SetCandidate>>,
    report: &CareerReport,
) -> Result<LocalTracks, &'static str> {
    let set = career_tracks(data, game, set, report.at)?;
    let complete = set.in_game.is_empty();
    Ok(LocalTracks {
        picks: track_picks(&set.tracks, &season_of(report)),
        no_modded: None,
        wrong: report
            .calendar
            .as_ref()
            .map(|c| wrong_tracks(c, &set.tracks, complete))
            .unwrap_or_default(),
        in_game: set.in_game,
    })
}

/// The tracks of the build the career last ran in, which hold its addons' tracks at the ids its save uses, or why
/// that build can't be used. The profile's builds are shared by every career of this player, so it has to hold this
/// career's set, and the game has to have shown this career (`shown_at`, in Unix milliseconds) since.
fn career_tracks(
    data: &Path,
    game: &Game,
    set: Option<Vec<SetCandidate>>,
    shown_at: u64,
) -> Result<SetTracks, &'static str> {
    let set = set.ok_or_else(|| {
        tr("Modded tracks aren't offered: this career was made before careers kept their own addons.")
    })?;
    let addons: BTreeMap<String, String> = set
        .into_iter()
        .filter(|a| !a.builtin)
        .map(|a| (a.id, a.version))
        .collect();
    let played_since = swofty_core::profile::conflicts::last(&Store::new(data.to_path_buf()), CAREER_PROFILE)
        .is_some_and(|built| shown_since(shown_at, built.built_at));
    played_since
        .then(|| swofty_core::tracks::for_addons(data, game, CAREER_PROFILE, &addons).ok())
        .flatten()
        .flatten()
        .ok_or_else(|| {
            tr("Modded tracks aren't offered yet: play this career until Team HQ once with its current addons, then open this again.")
        })
}

/// Whether the game showed a career at `shown_at` (Unix milliseconds) after the build made at `built_at` (Unix
/// seconds).
fn shown_since(shown_at: u64, built_at: f64) -> bool {
    shown_at as f64 / 1000. >= built_at
}

impl Shell {
    /// Opens the editor on the career with `id`, which the signed-in player started.
    pub(super) fn career_edit_open(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(token) = self.room_token() else {
            return;
        };
        if self.rooms.busy() || self.rooms.careers.find(&id).is_none_or(|c| !c.owned) {
            return;
        }
        self.rooms.dialog = Some(RoomDialog::CareerEdits);
        self.rooms.error = None;
        self.rooms.editor = Some(CareerEditor::new(id, token));
        self.career_edit_read(cx);
        self.career_edit_list(cx);
        cx.notify();
    }

    fn career_edit_read(&mut self, cx: &mut Context<Self>) {
        let dir = self.game_dir();
        let Some(e) = self.rooms.editor.as_mut().filter(|e| !e.demo) else {
            return;
        };
        e.report = None;
        let id = e.career_id.clone();
        let data = self.store.root.clone();
        let token = e.account.clone();
        cx.spawn(async move |this, cx| {
            let (asked, at, root) = (id.clone(), dir.clone(), data.clone());
            let local = cx
                .background_executor()
                .spawn(async move { read_local(&root, at, &asked) })
                .await;
            let report = local.report.clone();
            this.update(cx, |s, cx| {
                if let Some(e) = s.rooms.editor.as_mut().filter(|e| e.career_id == id) {
                    e.took_local(local);
                }
                cx.notify();
            })
            .ok();
            let (Some(dir), Some(report)) = (dir, report) else {
                return;
            };
            let (asked, read) = (id.clone(), report.clone());
            let tracks = cx
                .background_executor()
                .spawn(async move { read_tracks(&data, dir, &token, &asked, &report) })
                .await;
            this.update(cx, |s, cx| {
                let shown = |e: &&mut CareerEditor| e.career_id == id && e.report == Some(Some(read.clone()));
                if let Some(e) = s.rooms.editor.as_mut().filter(shown) {
                    match tracks {
                        Ok(tracks) => e.took_tracks(tracks),
                        Err(why) => e.no_modded = Some(why),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn career_edit_list(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self
            .rooms
            .editor
            .as_mut()
            .filter(|e| !e.listing && !e.sending && !e.demo)
        else {
            return;
        };
        e.listing = true;
        let (id, token, data) = (e.career_id.clone(), e.account.clone(), self.store.root.clone());
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| e.to_string())?;
                    diag::career_edits(&token, &asked)
                })
                .await;
            this.update(cx, |s, cx| {
                if let Some(e) = s.rooms.editor.as_mut().filter(|e| e.career_id == id) {
                    e.took_list(result);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Queues the draft's changes on the room server, made over the career's save as last listed.
    fn career_edit_send(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.rooms.editor.as_ref() else {
            return;
        };
        let Some(version) = self.rooms.careers.find(&e.career_id).map(|c| c.version) else {
            return;
        };
        if !e.sendable() {
            return;
        }
        let ops = e.draft.ops();
        let Some(e) = self.rooms.editor.as_mut() else {
            return;
        };
        if e.demo {
            e.demo_send(version);
            cx.notify();
            return;
        }
        e.sending = true;
        e.error = None;
        e.notice = None;
        let (id, token, data) = (e.career_id.clone(), e.account.clone(), self.store.root.clone());
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| e.to_string())?;
                    diag::queue_career_edits(&token, &asked, version, &ops)
                })
                .await;
            this.update(cx, |s, cx| {
                s.rooms.careers.refresh();
                if let Some(e) = s.rooms.editor.as_mut().filter(|e| e.career_id == id) {
                    e.sending = false;
                    match result {
                        Ok(_) => {
                            e.edits = None;
                            e.draft.clear();
                            e.swap_from = None;
                            e.notice = Some(
                                tr("Sent. Both games make these changes the next time the career loads.")
                                    .to_owned(),
                            );
                        }
                        Err(why) => e.error = Some(why),
                    }
                }
                s.career_edit_list(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn career_edit_drop(&mut self, seq: u64, cx: &mut Context<Self>) {
        let Some(e) = self.rooms.editor.as_mut().filter(|e| e.dropping.is_none()) else {
            return;
        };
        if e.demo {
            if let Some(edits) = e.edits.as_mut() {
                edits.batches.retain(|b| b.seq != seq);
            }
            cx.notify();
            return;
        }
        e.dropping = Some(seq);
        e.error = None;
        let (id, token, data) = (e.career_id.clone(), e.account.clone(), self.store.root.clone());
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| e.to_string())?;
                    diag::drop_career_edits(&token, &asked, seq)
                })
                .await;
            this.update(cx, |s, cx| {
                if let Some(e) = s.rooms.editor.as_mut().filter(|e| e.career_id == id) {
                    e.dropping = None;
                    if let Err(why) = result {
                        e.error = Some(why);
                    }
                }
                s.career_edit_list(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn career_edit_with(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut CareerEditor)) {
        if let Some(e) = self.rooms.editor.as_mut() {
            f(e);
        }
        cx.notify();
    }

    /// The editor popup on the Co-op page, while it is open on a career the signed-in player started.
    pub(super) fn career_edits_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let e = self.rooms.editor.as_ref()?;
        let career = self.rooms.careers.find(&e.career_id).filter(|c| c.owned)?;
        if !e.demo && self.room_token().as_deref() != Some(e.account.as_str()) {
            return None;
        }
        let head = self.dialog_head(
            badge(IconName::SquarePen, 44., p).into_any_element(),
            tr("Edit career").to_owned(),
            Some(career_title(career)),
            p,
            cx,
        );
        let about = Callout::info(tr(
            "Changes wait on the room server, and both games make them the next time the career loads. Your seats, your partner's and your racing numbers never change.",
        ))
        .icon(IconName::Info);
        let body: AnyElement = match &e.report {
            None => div()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(tr("Reading the career\u{2026}"))
                .into_any_element(),
            Some(None) => Callout::warning(tr(
                "Your game hasn't shown this career to the editor yet. The lobby isn't enough: start the career with your partner until you're at Team HQ, and stay there for half a minute. Then leave the room and open this again.",
            ))
            .into_any_element(),
            Some(Some(report)) => self.editor_body(e, report, p, cx),
        };
        Some(
            dialog_card(920., p)
                .child(head)
                .child(about)
                .children(e.notice.clone().map(Callout::info))
                .children(
                    e.error
                        .clone()
                        .map(|why| Callout::error(crate::ui::format::capitalised(&why))),
                )
                .child(body)
                .child(self.editor_changes(e, p, cx))
                .child(self.editor_waiting(e, p, cx)),
        )
    }

    fn editor_body(
        &self,
        e: &CareerEditor,
        report: &CareerReport,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = crate::services::game::now_secs();
        let seen = crate::ui::format::ago(now - report.at as f64 / 1000.);
        let calendar: AnyElement = if e.draft.has_calendar() {
            self.editor_calendar(e, p, cx)
        } else {
            let why = report
                .calendar
                .as_ref()
                .and_then(|c| c.reason.clone())
                .unwrap_or_default();
            Callout::warning(trf!("The calendar couldn't be read. {why}", why = why)).into_any_element()
        };
        let drivers: AnyElement = if e.draft.has_drivers() {
            self.editor_drivers(e, p, cx)
        } else {
            Callout::warning(tr("The drivers couldn't be read.")).into_any_element()
        };
        let seen = h_flex()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(trf!("As your game last showed it, {when}", when = seen)),
            )
            .child(
                Button::new("career-edit-reload")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::RefreshCw)
                    .tooltip(tr("Read the career again"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.career_edit_read(cx);
                        this.career_edit_list(cx);
                    })),
            );
        v_flex()
            .gap(px(14.))
            .child(seen)
            .children(last_results(report, p))
            .child(
                h_flex()
                    .gap(px(16.))
                    .items_start()
                    .child(div().flex_1().min_w_0().child(calendar))
                    .child(div().flex_1().min_w_0().child(drivers)),
            )
            .into_any_element()
    }

    fn editor_calendar(&self, e: &CareerEditor, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rounds = e.draft.rounds();
        let first = rounds.iter().find(|r| r.editable && !r.current).map(|r| r.round);
        let last = rounds.len() as u32;
        let note = |text: &'static str| div().text_size(font_px(12.)).text_color(p.text_muted).child(text);
        let rows: Vec<AnyElement> = rounds
            .iter()
            .map(|r| self.round_row(r, (first, last), &rounds, e, p, cx))
            .collect();
        v_flex()
            .gap(px(8.))
            .child(label(tr("CALENDAR"), p))
            .children(self.calendar_hold(e, cx))
            .child(note(tr(
                "The first round keeps the game's own track, and a track you choose here is raced this season only.",
            )))
            .children(e.no_modded.map(note))
            .when(!e.in_game.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(trf!(
                            "Not offered, since only the game knows their track numbers: {tracks}.",
                            tracks = e.in_game.join(", ")
                        )),
                )
            })
            .when(rounds.iter().any(|r| e.marks(r)), |d| {
                d.child(Callout::warning(tr(
                    "A marked round has a modded track under a wrong number, so the game may race another track there or crash. Choose another track for it.",
                )))
            })
            .child(list_box(p).children(rows))
            .into_any_element()
    }

    fn calendar_hold(&self, e: &CareerEditor, cx: &mut Context<Self>) -> Option<Callout> {
        Some(match e.held()?? {
            CalendarHold::Waiting(seq) => Callout::warning(tr(
                "Calendar changes you sent are still waiting, so the calendar can't change again yet. It opens again once the game has gone through them at Team HQ and the career is saved.",
            ))
            .actions(
                Button::new("career-edit-hold-drop")
                    .ghost()
                    .tap_sm()
                    .label(tr("Drop the waiting changes"))
                    .tooltip(tr("Drops everything you sent together with them, driver changes too."))
                    .loading(e.dropping == Some(seq))
                    .disabled(e.dropping.is_some())
                    .on_click(cx.listener(move |this, _, _, cx| this.career_edit_drop(seq, cx))),
            ),
            CalendarHold::Outdated => Callout::warning(tr(
                "The calendar here may not be the one the career has now, so it can't change yet. Load the career once until Team HQ on this PC, and it opens again. If it still says so afterwards, press Send logs.",
            )),
        })
    }

    fn round_row(
        &self,
        r: &DraftRound,
        (first, last): (Option<u32>, u32),
        rounds: &[DraftRound],
        e: &CareerEditor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = if r.completed {
            Some(Pill::new(tr("Done")))
        } else if r.current {
            Some(Pill::new(tr("Now")).tone(Tone::Info))
        } else if e.marks(r) {
            Some(Pill::new(tr("Wrong track")).tone(Tone::Warning))
        } else if r.retracked {
            Some(Pill::new(tr("Changed")).tone(Tone::Warning))
        } else {
            None
        };
        let movable = r.editable && first.is_some_and(|f| r.round >= f);
        let (place, was) = (r.round, r.was);
        let up = Button::new(SharedString::from(format!("career-edit-up-{place}")))
            .ghost()
            .tap_sm()
            .icon(IconName::ArrowUp)
            .tooltip(tr("Earlier"))
            .disabled(!movable || first.is_none_or(|f| place <= f))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.career_edit_with(cx, |e| e.move_round(place, place - 1));
            }));
        let down = Button::new(SharedString::from(format!("career-edit-down-{place}")))
            .ghost()
            .tap_sm()
            .icon(IconName::ArrowDown)
            .tooltip(tr("Later"))
            .disabled(!movable || place >= last)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.career_edit_with(cx, |e| e.move_round(place, place + 1));
            }));
        let taken: Vec<String> = rounds.iter().map(|x| x.weekend.clone()).collect();
        let choices: Vec<TrackPick> = e
            .picks
            .iter()
            .filter(|t| !taken.contains(&t.weekend))
            .cloned()
            .collect();
        let shell = cx.entity().downgrade();
        let track = Button::new(SharedString::from(format!("career-edit-track-{place}")))
            .ghost()
            .tap_sm()
            .icon(IconName::Route)
            .tooltip(tr("Race another track"))
            .disabled(!r.editable || choices.is_empty())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                menu = menu.max_h(px(320.)).scrollable(true).min_w(px(220.));
                for pick in &choices {
                    let (shell, pick) = (shell.clone(), pick.clone());
                    let text = if pick.modded {
                        trf!("{track} (modded)", track = pick.label)
                    } else {
                        pick.label.clone()
                    };
                    menu = menu.item(PopupMenuItem::new(text).on_click(move |_, _, cx| {
                        let pick = pick.clone();
                        shell
                            .update(cx, |s, cx| {
                                s.career_edit_with(cx, |e| e.set_track(was, pick));
                            })
                            .ok();
                    }));
                }
                menu
            });
        h_flex()
            .px(px(12.))
            .py(px(4.))
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .w(px(22.))
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(place.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(14.))
                    .when(r.completed, |d| d.text_color(p.text_placeholder))
                    .child(r.label.clone()),
            )
            .children(state)
            .when(r.editable && e.held().is_none(), |d| {
                d.child(up).child(down).child(track)
            })
            .into_any_element()
    }

    fn editor_drivers(&self, e: &CareerEditor, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let drivers = e.draft.drivers();
        let picking = e
            .swap_from
            .and_then(|id| drivers.iter().find(|d| d.id == id))
            .map(|d| d.name.clone());
        let hint = picking.map(|name| {
            Callout::info(trf!("Pick the driver who swaps seats with {name}.", name = name))
                .icon(IconName::ArrowRightLeft)
                .actions(
                    Button::new("career-edit-swap-cancel")
                        .ghost()
                        .tap_sm()
                        .label(tr("Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.career_edit_with(cx, |e| e.swap_from = None);
                        })),
                )
        });
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut team: Option<Option<u32>> = None;
        for d in &drivers {
            if team != Some(d.team) {
                team = Some(d.team);
                let name = d.team_name.clone().unwrap_or_else(|| match d.team {
                    Some(id) => trf!("Team {id}", id = id),
                    None => tr("Without a seat").to_owned(),
                });
                rows.push(
                    div()
                        .px(px(12.))
                        .pt(px(8.))
                        .pb(px(2.))
                        .child(label(name, p))
                        .into_any_element(),
                );
            }
            rows.push(self.driver_row(e, d, p, cx));
        }
        v_flex()
            .gap(px(8.))
            .child(label(tr("DRIVERS"), p))
            .children(hint)
            .child(list_box(p).pb(px(6.)).children(rows))
            .into_any_element()
    }

    fn driver_row(
        &self,
        e: &CareerEditor,
        d: &DraftDriver,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = d.id;
        let number = d
            .number
            .map_or_else(|| "\u{2014}".to_owned(), |n| format!("#{n}"));
        let picking = e.swap_from;
        let swap = Button::new(SharedString::from(format!("career-edit-swap-{id}")))
            .ghost()
            .tap_sm()
            .icon(IconName::ArrowRightLeft)
            .tooltip(match picking {
                Some(first) if first == id => tr("Cancel the swap"),
                Some(_) => tr("Swap seats with this driver"),
                None => tr("Swap seats"),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.career_edit_with(cx, |e| match e.swap_from {
                    Some(first) if first == id => e.swap_from = None,
                    Some(first) => {
                        e.swap_from = None;
                        let r = e.draft.swap(first, id);
                        e.refused(r);
                    }
                    None => e.swap_from = Some(id),
                });
            }));
        let free = e.draft.free_numbers(id);
        let shell = cx.entity().downgrade();
        let pick_number = Button::new(SharedString::from(format!("career-edit-number-{id}")))
            .ghost()
            .tap_sm()
            .icon(IconName::Hash)
            .tooltip(tr("Racing number"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                menu = menu.max_h(px(320.)).scrollable(true).min_w(px(200.));
                for (n, holder) in &free {
                    let (shell, n) = (shell.clone(), *n);
                    let text = match holder {
                        Some(name) => trf!("#{number} (swaps with {name})", number = n, name = name),
                        None => format!("#{n}"),
                    };
                    menu = menu.item(PopupMenuItem::new(text).on_click(move |_, _, cx| {
                        shell
                            .update(cx, |s, cx| {
                                s.career_edit_with(cx, |e| {
                                    let r = e.draft.set_number(id, n);
                                    e.refused(r);
                                })
                            })
                            .ok();
                    }));
                }
                menu
            });
        h_flex()
            .px(px(12.))
            .py(px(4.))
            .gap(px(8.))
            .items_center()
            .when(picking == Some(id), |d| d.bg(p.selected))
            .child(
                div()
                    .w(px(32.))
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(number),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(14.))
                    .child(d.name.clone()),
            )
            .when(d.changed, |r| {
                r.child(Pill::new(tr("Changed")).tone(Tone::Warning))
            })
            .when(d.player, |r| r.child(Pill::new(tr("Player"))))
            .when(!d.player, |r| r.child(swap).child(pick_number))
            .into_any_element()
    }

    fn editor_changes(&self, e: &CareerEditor, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let changes = e.draft.changes();
        let ready = e.report.as_ref().is_some_and(Option::is_some);
        let rows: Vec<Div> = changes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                h_flex()
                    .px(px(14.))
                    .py(px(6.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(13.))
                            .child(change_line(&e.draft.describe(c))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("career-edit-undo-{i}")))
                            .ghost()
                            .tap_sm()
                            .icon(IconName::X)
                            .tooltip(tr("Leave this out"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.career_edit_with(cx, |e| e.draft.remove(i));
                            })),
                    )
            })
            .collect();
        let send = Button::new("career-edit-send")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Send)
            .label(tr("Send changes"))
            .loading(e.sending)
            .disabled(!ready || !e.sendable())
            .on_click(cx.listener(|this, _, _, cx| this.career_edit_send(cx)));
        let discard = Button::new("career-edit-discard")
            .ghost()
            .h(px(38.))
            .px(px(14.))
            .label(tr("Discard"))
            .disabled(changes.is_empty() || e.sending)
            .on_click(cx.listener(|this, _, _, cx| {
                this.career_edit_with(cx, |e| {
                    e.draft.clear();
                    e.swap_from = None;
                });
            }));
        v_flex()
            .gap(px(8.))
            .child(label(
                trn(changes.len(), "{count} CHANGE TO SEND", "{count} CHANGES TO SEND"),
                p,
            ))
            .when(!changes.is_empty(), |d| d.child(list_box(p).children(rows)))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1())
                    .child(discard)
                    .child(send),
            )
            .into_any_element()
    }

    fn editor_waiting(&self, e: &CareerEditor, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(edits) = &e.edits else {
            let text = if e.listing {
                tr("Reading the changes on the room server\u{2026}")
            } else {
                tr("The changes on the room server couldn't be read.")
            };
            return div()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(text)
                .into_any_element();
        };
        let pending = edits.pending();
        if pending.is_empty() {
            return div()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(tr("No changes wait for the career's next load."))
                .into_any_element();
        }
        let rows: Vec<Div> = pending
            .iter()
            .map(|b| {
                let seq = b.seq;
                let ops = b
                    .ops
                    .iter()
                    .map(|o| o.label.as_deref().map_or_else(|| o.op.clone(), change_line))
                    .collect::<Vec<_>>()
                    .join(" \u{00b7} ");
                h_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(trn(b.ops.len(), "{count} change", "{count} changes")),
                            )
                            .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(ops)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("career-edit-drop-{seq}")))
                            .ghost()
                            .tap_sm()
                            .icon(IconName::Trash)
                            .tooltip(tr("Don't make these changes"))
                            .loading(e.dropping == Some(seq))
                            .disabled(e.dropping.is_some())
                            .on_click(cx.listener(move |this, _, _, cx| this.career_edit_drop(seq, cx))),
                    )
            })
            .collect();
        v_flex()
            .gap(px(8.))
            .child(label(tr("WAITING FOR THE NEXT LOAD"), p))
            .child(list_box(p).children(rows))
            .into_any_element()
    }
}

/// A change's `label` in the player's language. The label itself stays in English, as the room server keeps it and
/// both games' reports name the change by it. One in other words shows as it is.
fn change_line(label: &str) -> String {
    let round = |n: &str| n.parse::<u32>().is_ok();
    let rounds = label
        .strip_prefix("Round ")
        .and_then(|l| l.split_once(" moves to round "));
    if let Some((from, to)) = rounds.filter(|(from, to)| round(from) && round(to)) {
        return trf!("Round {from} moves to round {to}", from = from, to = to);
    }
    let order = label
        .strip_prefix("New order for rounds ")
        .and_then(|l| l.split_once(" to "));
    if let Some((from, to)) = order.filter(|(from, to)| round(from) && round(to)) {
        return trf!("New order for rounds {from} to {to}", from = from, to = to);
    }
    if let Some((a, b)) = label
        .strip_suffix(" swap seats")
        .and_then(|l| l.split_once(" and "))
    {
        return trf!("{a} and {b} swap seats", a = a, b = b);
    }
    if let Some((driver, number)) = label.rsplit_once(" races #").filter(|(_, n)| round(n)) {
        return trf!("{driver} races #{number}", driver = driver, number = number);
    }
    if let Some((new, old)) = label.split_once(" instead of ") {
        return trf!("{new} instead of {old}", new = new, old = old);
    }
    label.to_owned()
}

fn list_box(p: Palette) -> Div {
    v_flex()
        .rounded(px(6.))
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
}

/// How the last batch went in this game and, on the host's, in the partner's: a line when every change was made,
/// else the ones that weren't with the game's reason.
fn last_results(report: &CareerReport, p: Palette) -> Option<AnyElement> {
    let own = report.results.last()?;
    let lines = |b: &BatchOutcome| -> Vec<String> {
        b.ops
            .iter()
            .filter(|o| !o.applied())
            .map(|o| {
                let what = if o.label.is_empty() {
                    o.op.clone()
                } else {
                    change_line(&o.label)
                };
                match &o.error {
                    Some(why) => format!("{what}: {why}"),
                    None => what,
                }
            })
            .collect()
    };
    let mut missed = lines(own);
    if let Some(partner) = report.partner.as_ref().filter(|b| b.seq == own.seq) {
        let theirs = lines(partner);
        if theirs.is_empty() && !partner.ok {
            missed.push(tr("Partner's game: not every change was made.").to_owned());
        }
        missed.extend(
            theirs
                .into_iter()
                .map(|l| trf!("Partner's game: {line}", line = l)),
        );
    }
    if missed.is_empty() {
        return Some(
            div()
                .text_size(font_px(12.))
                .text_color(p.success)
                .child(trn(
                    own.ops.len(),
                    "The last batch's {count} change was made.",
                    "The last batch's {count} changes were made.",
                ))
                .into_any_element(),
        );
    }
    Some(
        Callout::warning(missed.join("\n"))
            .title(tr("Some changes in the last batch weren't made"))
            .into_any_element(),
    )
}

/// The career a previewed editor opens on: the previewed list of careers needs it, started by this player.
pub(super) const PREVIEW_CAREER: &str = "4411";

/// The previewed editor called `name`, one of [`super::preview::EDITS`].
pub(super) fn preview_editor(name: &str) -> Option<CareerEditor> {
    let (has_report, changes, swap, missed) = match name {
        "edits" | "edits-waiting" => (true, false, false, false),
        "edits-changes" => (true, true, false, false),
        "edits-swap" => (true, true, true, false),
        "edits-missed" => (true, false, false, true),
        "edits-no-report" => (false, false, false, false),
        _ => return None,
    };
    let mut e = CareerEditor::new(PREVIEW_CAREER.into(), String::new());
    e.demo = true;
    let pick = |weekend: &str, id: u8, label: &str, modded: bool| TrackPick {
        weekend: weekend.into(),
        track_stat_id: id,
        label: label.into(),
        modded,
    };
    let picks = vec![
        pick("rw_paul_ricard", 2, "Paul Ricard", false),
        pick("rw_portimao", 28, "Portimao", false),
        pick("rw_okayama", 43, "Okayama", true),
    ];
    e.took_local(LocalCareer {
        report: has_report.then(|| preview_report(missed)),
        tracks: LocalTracks {
            picks: picks.clone(),
            ..Default::default()
        },
    });
    let op = |op: &str, label: &str| EditOp {
        op: op.into(),
        args: json!({}),
        label: Some(label.into()),
    };
    e.edits = Some(CareerEdits {
        career_id: PREVIEW_CAREER.into(),
        version: 12,
        applied: 2,
        batches: vec![EditBatch {
            seq: 3,
            base_version: 12,
            ops: match name {
                "edits-waiting" => vec![
                    op("drivers.swap", "Pierre Gasly and Esteban Ocon swap seats"),
                    op("season.calendar.set_round", "Portimao instead of Qatar"),
                ],
                _ => vec![op("drivers.swap", "Pierre Gasly and Esteban Ocon swap seats")],
            },
            by: Some("u-ana".into()),
            at: Some(1_796_889_600),
            applied_version: None,
        }],
    });
    if changes {
        e.draft.move_round(12, 9).ok();
        e.draft.set_track(22, picks[0].clone()).ok();
        e.draft.swap(102, 115).ok();
        e.draft.set_number(108, 9).ok();
    }
    if swap {
        e.swap_from = Some(112);
    }
    Some(e)
}

fn preview_report(missed: bool) -> CareerReport {
    const TRACKS: [&str; 24] = [
        "melbourne",
        "shanghai",
        "suzuka",
        "bahrain",
        "jeddah",
        "miami",
        "imola",
        "monaco",
        "catalunya",
        "montreal",
        "austria",
        "silverstone",
        "spa",
        "hungaroring",
        "zandvoort",
        "monza",
        "baku",
        "singapore",
        "austin",
        "mexico",
        "interlagos",
        "las_vegas",
        "qatar",
        "abu_dhabi",
    ];
    let rounds: Vec<_> = TRACKS
        .iter()
        .enumerate()
        .map(|(i, t)| {
            json!({ "round": i + 1, "weekend": format!("rw_{t}"), "track": t, "track_stat_id": i,
                    "completed": i < 6, "current": i == 6, "editable": i > 6 })
        })
        .collect();
    let teams = [
        ("Red Bull Racing", [("Max Verstappen", 1), ("Yuki Tsunoda", 22)]),
        ("McLaren", [("Lando Norris", 4), ("Oscar Piastri", 81)]),
        ("Ferrari", [("Charles Leclerc", 16), ("Lewis Hamilton", 44)]),
        ("Mercedes", [("George Russell", 63), ("Kimi Antonelli", 12)]),
        ("Aston Martin", [("Fernando Alonso", 14), ("Lance Stroll", 18)]),
        ("Alpine", [("Pierre Gasly", 10), ("Franco Colapinto", 43)]),
        ("Williams", [("Ana Costa", 7), ("Ben Wright", 8)]),
        ("Racing Bulls", [("Isack Hadjar", 6), ("Liam Lawson", 30)]),
        ("Haas", [("Esteban Ocon", 31), ("Oliver Bearman", 87)]),
        ("Sauber", [("Nico Hulkenberg", 27), ("Gabriel Bortoleto", 5)]),
    ];
    let mut drivers = Vec::new();
    for (t, (team, pair)) in teams.iter().enumerate() {
        for (k, (name, number)) in pair.iter().enumerate() {
            drivers.push(
                json!({ "driverStatId": 101 + t * 2 + k, "name": name, "raceNumber": number,
                "team": { "teamStatId": t, "name": team }, "onGrid": true, "player": *team == "Williams" }),
            );
        }
    }
    for (k, (name, number)) in [("Alexander Albon", 23), ("Carlos Sainz", 55)].iter().enumerate() {
        drivers.push(
            json!({ "driverStatId": 130 + k, "name": name, "raceNumber": number, "team": null,
            "onGrid": false, "player": false }),
        );
    }
    let result = |op: &str, label: &str, result: &str, error: Option<&str>| json!({ "op": op, "label": label, "result": result, "error": error });
    let (results, partner) = if missed {
        (
            json!([{ "seq": 2, "ok": false, "ops": [
                result("season.calendar.reorder", "New order for rounds 8 to 24", "ok", None),
                result("drivers.swap", "Isack Hadjar and Liam Lawson swap seats", "stale",
                       Some("a driver's team changed since the batch was made")),
            ]}]),
            json!({ "seq": 2, "ok": false, "ops": [
                result("season.calendar.reorder", "New order for rounds 8 to 24", "ok", None),
                result("drivers.swap", "Isack Hadjar and Liam Lawson swap seats", "stale",
                       Some("a driver's team changed since the batch was made")),
            ]}),
        )
    } else {
        (
            json!([{ "seq": 2, "ok": true, "ops": [
                result("season.calendar.reorder", "New order for rounds 8 to 24", "ok", None),
                result("drivers.number.set", "Kimi Antonelli races #12", "already", None),
            ]}]),
            json!({ "seq": 2, "ok": true, "ops": [] }),
        )
    };
    serde_json::from_value(json!({
        "career_id": PREVIEW_CAREER, "role": "host", "version": 12,
        "at": (crate::services::game::now_secs() as u64).saturating_sub(40 * 60) * 1000,
        "applied": 2, "results": results, "partner": partner,
        "calendar": { "ready": true, "current_round": 7, "rounds": rounds },
        "drivers": drivers,
    }))
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::json;
    use swofty_core::game_folder::baseline::Identity;
    use swofty_formats::gvdb::{Gvdb, Record};

    use swofty_core::online::multiplayer::edits::{Refusal, TrackPick};

    use super::super::preview::{EDITS, career_edits};
    use super::{
        CAREER_PROFILE, CalendarHold, Game, PREVIEW_CAREER, SetCandidate, Store, change_line, preview_editor,
        read_report, refusal_text, shown_since, tracks_for,
    };

    #[test]
    fn a_build_made_after_the_career_was_last_shown_is_not_its_own() {
        assert!(shown_since(2_000_500, 2_000.));
        assert!(!shown_since(1_999_900, 2_000.));
        assert!(!shown_since(0, 2_000.));
    }

    #[test]
    fn a_change_is_shown_in_the_players_language_and_sent_in_english() {
        let labels = [
            ("Round 9 moves to round 12", "Runde 9 wird zu Runde 12"),
            ("Portimao instead of Qatar", "Portimao statt Qatar"),
            (
                "Pierre Gasly and Esteban Ocon swap seats",
                "Pierre Gasly und Esteban Ocon tauschen die Cockpits",
            ),
            ("Kimi Antonelli races #12", "Kimi Antonelli fährt mit #12"),
            (
                "New order for rounds 8 to 24",
                "Neue Reihenfolge für die Runden 8 bis 24",
            ),
        ];
        for (label, _) in labels {
            assert_eq!(change_line(label), label);
        }
        let sent = |e: &super::CareerEditor| serde_json::to_string(&e.draft.ops()).unwrap();
        let editor = preview_editor("edits-changes").unwrap();
        let before = sent(&editor);
        swofty_i18n::set_language(Some("de"));
        let shown: Vec<String> = labels.iter().map(|(label, _)| change_line(label)).collect();
        let other = change_line("season.calendar.set_round");
        let described: Vec<String> = editor
            .draft
            .changes()
            .iter()
            .map(|c| change_line(&editor.draft.describe(c)))
            .collect();
        let after = sent(&editor);
        let named = (
            super::super::career::coop_room_name(Some("Ana")),
            super::super::model::default_room_name(None),
        );
        swofty_i18n::set_language(None);
        assert_eq!(shown, labels.map(|(_, german)| german));
        assert_eq!(other, "season.calendar.set_round");
        assert_eq!(after, before);
        assert!(before.contains("swap seats"), "{before}");
        assert!(
            described.iter().any(|l| l.ends_with("tauschen die Cockpits")),
            "{described:?}"
        );
        assert_eq!(named, ("Ana's career".to_owned(), "Your room".to_owned()));
    }

    /// A data folder with one build of the career profile, made at 2,000 s from Okayama 1.2.0 (id 43) and, when
    /// `in_game`, a track only the game adds. Its game folder is `game`.
    fn built_career(name: &str, in_game: bool) -> (PathBuf, Game) {
        let data = std::env::temp_dir().join(format!("swofty-career-edits-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        let store = Store::new(data.clone());
        let build = data.join("cache/overlay").join(CAREER_PROFILE).join("one");
        let db = build.join(swofty_core::build::GVDB);
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let mut rows = vec![
            ("tracks._Track_instancecount_".to_owned(), "2"),
            ("content_sets._content_set_instancecount_".to_owned(), "1"),
            ("content_sets.content_set_0._metadata_".to_owned(), "2025"),
            (
                "content_sets.content_set_0._available_tracks_instancecount_".to_owned(),
                "1",
            ),
            (
                "content_sets.content_set_0.available_tracks_0.tracks".to_owned(),
                "suzuka,okayama",
            ),
            (
                "schedule.all_track_events._fixed_event_instancecount_".to_owned(),
                "1",
            ),
            (
                "schedule.all_track_events.fixed_event_0._metadata_".to_owned(),
                "rw_suzuka",
            ),
            (
                "schedule.all_track_events.fixed_event_0.activity".to_owned(),
                "suzuka",
            ),
        ];
        for (i, [code, id, resource]) in [["suzuka", "13", "2019"], ["okayama", "43", "swofty_okayama"]]
            .into_iter()
            .enumerate()
        {
            rows.push((format!("tracks.Track_{i}._metadata_"), code));
            rows.push((format!("tracks.Track_{i}.statId"), id));
            rows.push((format!("tracks.Track_{i}.track_resource"), resource));
        }
        let records = rows.iter().map(|(path, v)| Record::new(path, 2, *v)).collect();
        std::fs::write(&db, Gvdb::new(records).to_bytes()).unwrap();
        let mut tracks = vec![json!({"code": "okayama", "name": "Okayama", "addon": "mod.okayama"})];
        if in_game {
            tracks.push(json!({"code": "sepang", "name": "Sepang", "addon": "mod.okayama"}));
        }
        let plan = json!({
            "buildhash": name,
            "addons": {"mod.okayama": "1.2.0"},
            "tracks": tracks,
        });
        std::fs::write(build.join("plan.json"), plan.to_string()).unwrap();
        let built = json!({"profile": CAREER_PROFILE, "built_at": 2_000., "pairs": []});
        std::fs::write(
            swofty_core::profile::conflicts::path(&store, CAREER_PROFILE),
            built.to_string(),
        )
        .unwrap();
        let game = Game {
            dir: data.join("game"),
            user_reg: None,
            identity: Identity {
                build_id: "1".into(),
                exe_sha256: "0".repeat(64),
            },
        };
        (data, game)
    }

    /// The report the game writes at `at` (Unix ms) for a season at Okayama with `okayama` as its track id, at Suzuka
    /// and at a track with the id 60.
    fn written_report(data: &Path, game: &Game, at: u64, okayama: u32) -> super::CareerReport {
        let round = |n: u32, weekend: &str, id: u32| {
            json!({"round": n, "weekend": weekend, "track": "", "track_stat_id": id,
                   "completed": false, "current": false, "editable": true})
        };
        let report = json!({
            "career_id": "4411", "role": "host", "version": 3, "at": at,
            "calendar": {"ready": true, "current_round": null, "rounds": [
                round(1, "rw_okayama", okayama), round(2, "rw_suzuka", 13), round(3, "rw_sepang", 60),
            ]},
        });
        let path = swofty_core::online::multiplayer::edits::report_path(&game.dir, "4411");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, report.to_string()).unwrap();
        read_report(data, &game.dir, "4411").expect("the report reads")
    }

    fn career_set(version: &str) -> Option<Vec<SetCandidate>> {
        let set = json!([
            {"id": "mod.okayama", "name": "Okayama", "version": version},
            {"id": "swofty.core", "name": "SWOFTY", "version": "9.9.9", "builtin": true},
        ]);
        Some(serde_json::from_value(set).unwrap())
    }

    #[test]
    fn a_report_and_the_careers_build_give_its_tracks_and_its_wrong_rounds() {
        let (data, game) = built_career("tracks", false);
        let right = tracks_for(
            &data,
            &game,
            career_set("1.2.0"),
            &written_report(&data, &game, 2_500_000, 43),
        )
        .unwrap_or_else(|why| panic!("{why}"));
        let picks: Vec<_> = right
            .picks
            .iter()
            .map(|t| (t.weekend.as_str(), t.track_stat_id, t.modded))
            .collect();
        assert_eq!(picks, [("rw_suzuka", 13, false), ("rw_okayama", 43, true)]);
        assert_eq!(right.no_modded, None);
        let unfixed = right.clone().without_modded();
        assert!(unfixed.picks.iter().all(|t| !t.modded) && !unfixed.picks.is_empty());
        assert!(unfixed.no_modded.is_some());
        assert!(right.in_game.is_empty());
        assert_eq!(right.wrong, ["rw_sepang"], "no track of this build has its id");

        let wrong = tracks_for(
            &data,
            &game,
            career_set("1.2.0"),
            &written_report(&data, &game, 2_500_000, 44),
        )
        .unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(wrong.wrong, ["rw_okayama", "rw_sepang"]);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_track_only_the_game_adds_is_named_and_its_round_not_marked() {
        let (data, game) = built_career("in-game", true);
        let tracks = tracks_for(
            &data,
            &game,
            career_set("1.2.0"),
            &written_report(&data, &game, 2_500_000, 43),
        )
        .unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(tracks.in_game, ["Sepang"]);
        assert!(tracks.wrong.is_empty());
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn a_build_that_is_not_the_careers_offers_no_modded_track_and_says_why() {
        let (data, game) = built_career("reasons", false);
        let why = |set: Option<Vec<SetCandidate>>, at: u64| {
            tracks_for(&data, &game, set, &written_report(&data, &game, at, 43))
                .err()
                .expect("no modded track")
        };
        let load = "Modded tracks aren't offered yet: play this career until Team HQ once with its current addons, then open this again.";
        assert_eq!(
            why(career_set("1.2.0"), 1_999_000),
            load,
            "built after the report"
        );
        assert_eq!(why(career_set("1.3.0"), 2_500_000), load, "another version");
        assert_eq!(
            why(None, 2_500_000),
            "Modded tracks aren't offered: this career was made before careers kept their own addons."
        );
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn only_a_debug_build_previews_the_editor() {
        for name in EDITS {
            let e = career_edits(true, Some((*name).into())).unwrap_or_else(|| panic!("{name}"));
            assert!(e.demo && e.career_id == PREVIEW_CAREER, "{name}");
            assert!(
                career_edits(false, Some((*name).into())).is_none(),
                "{name}: debug only"
            );
        }
        assert!(career_edits(true, Some("nope".into())).is_none());
        assert!(career_edits(true, None).is_none());
        let missing = career_edits(true, Some("edits-no-report".into())).unwrap();
        assert_eq!(missing.report, Some(None));
    }

    #[test]
    fn the_previewed_changes_make_one_op_each_and_a_send_queues_them() {
        let mut e = preview_editor("edits-changes").unwrap();
        assert_eq!(e.draft.changes().len(), 4);
        let ops: Vec<String> = e.draft.ops().into_iter().map(|o| o.op).collect();
        assert_eq!(
            ops,
            [
                "season.calendar.set_round",
                "season.calendar.reorder",
                "drivers.swap",
                "drivers.number.set"
            ]
        );
        assert_eq!(e.draft.swap(113, 101), Err(Refusal::Player));
        e.demo_send(12);
        assert!(e.draft.is_empty());
        let pending = e.edits.as_ref().unwrap().pending();
        assert_eq!(pending.iter().map(|b| b.seq).collect::<Vec<_>>(), [3, 4]);
        assert_eq!(pending[1].ops.len(), 4);
        assert!(e.notice.is_some());
    }

    #[test]
    fn a_sent_calendar_change_holds_the_calendar_until_it_is_dropped() {
        let mut e = preview_editor("edits").unwrap();
        let track = e.picks[0].clone();
        assert_eq!(e.held(), None, "a waiting swap leaves the calendar open");
        e.move_round(10, 12);
        assert!(e.sendable());
        e.demo_send(12);

        assert_eq!(e.held(), Some(Some(CalendarHold::Waiting(4))));
        e.set_track(10, track.clone());
        e.move_round(10, 12);
        assert!(e.draft.is_empty(), "round 10 will be another race by then");
        e.draft.swap(102, 115).unwrap();
        assert!(e.sendable(), "seats go by driver and team, so they stay open");
        e.draft.set_track(10, track.clone()).unwrap();
        assert!(!e.sendable(), "a calendar change drafted before the list came");

        e.draft.clear();
        e.edits.as_mut().unwrap().batches.retain(|b| b.seq != 4);
        e.set_track(10, track);
        assert_eq!(e.draft.changes().len(), 1);
        assert!(e.sendable());
        e.edits = None;
        assert_eq!(e.held(), Some(None), "nobody knows what waits");
        assert!(!e.sendable());
    }

    #[test]
    fn an_older_report_holds_the_calendar_and_leaves_the_seats_open() {
        let mut e = preview_editor("edits").unwrap();
        let edits = e.edits.as_mut().unwrap();
        (edits.applied, edits.version) = (3, 13);
        edits.batches.clear();
        assert_eq!(e.held(), Some(Some(CalendarHold::Outdated)));
        e.move_round(10, 12);
        assert!(e.draft.is_empty());
        e.draft.swap(102, 115).unwrap();
        assert!(e.sendable());
    }

    #[test]
    fn a_round_keeps_its_wrong_mark_until_the_draft_gives_it_a_track() {
        let mut e = preview_editor("edits").unwrap();
        e.wrong = vec!["rw_abu_dhabi".into()];
        let marked = |e: &super::CareerEditor| -> Vec<u32> {
            e.draft
                .rounds()
                .iter()
                .filter(|r| e.marks(r))
                .map(|r| r.was)
                .collect()
        };
        assert_eq!(marked(&e), [24]);
        let other = e.picks[0].clone();
        let same = TrackPick {
            weekend: "rw_abu_dhabi".into(),
            ..other.clone()
        };
        e.draft.set_track(24, other).unwrap();
        assert!(marked(&e).is_empty());
        e.draft.set_track(10, same).unwrap();
        assert!(marked(&e).is_empty(), "round 10 has the track's right number");
    }

    #[test]
    fn the_previewed_misses_name_both_games() {
        let e = preview_editor("edits-missed").unwrap();
        let report = e.report.clone().flatten().unwrap();
        assert!(!report.results[0].ok);
        assert_eq!(report.partner.as_ref().map(|b| b.seq), Some(2));
        assert!(e.draft.has_calendar() && e.draft.has_drivers());
        for r in [
            Refusal::NotEditable,
            Refusal::Duplicate,
            Refusal::Player,
            Refusal::Unknown,
            Refusal::Same,
            Refusal::Full,
        ] {
            assert!(!refusal_text(r).is_empty());
        }
    }
}
