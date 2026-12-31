//! Making a room: a new multiplayer career. The dialog asks for what the game's New Career asks for, the launcher
//! tells the game at its main menu to run it (the room bridge's launch intent), and when the game reports the slot it
//! saved, the module marks that career multiplayer's and opens the room. A room never reads or starts from one of the
//! player's own saves.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::Careers;
use swofty_core::games::f1_manager_24::multiplayer::launch::{
    LaunchIntent, LaunchOutcome, Manager, NewCareerSettings,
};
use swofty_core::games::f1_manager_24::multiplayer::one_start::{Verdict, Waiting};
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Client, Here, Listed, Room};
use swofty_core::games::f1_manager_24::seasons::start;
use swofty_i18n::{tr, trf};

use super::manager::{Ask, Dialog, Work, sentence};
use super::room_dialog::dialog_card;
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::shell::games::{Begin, begin};
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, fixed, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, Field, SeatCard, Segmented, badge, rail_card, side_scroll_on};

use super::manager_shown::team_colour;

/// How long a game start may take to begin before the create is given up.
const BEGIN_WITHIN: Duration = Duration::from_secs(20);

/// A season career type an installed, enabled addon adds, which a room can start from instead of the stock career.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Season {
    /// `<addon id>/<key>`.
    pub(crate) id: String,
    pub(crate) name: String,
}

/// The season career types of the addons that are on, in year order: what the Create dialog offers beside the stock
/// career.
pub(crate) fn seasons_on(careers: &Careers, on: impl Fn(&str) -> bool) -> Vec<Season> {
    let mut types: Vec<(Option<i64>, Season)> = careers
        .of_addon
        .iter()
        .filter(|(addon, _)| on(addon))
        .flat_map(|(_, types)| types)
        .map(|t| {
            (
                t.year,
                Season {
                    id: t.id.clone(),
                    name: t.name.clone(),
                },
            )
        })
        .collect();
    types.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    types.into_iter().map(|(_, s)| s).collect()
}

/// The ten Formula 1 teams of a stock 2024 career, by TeamID.
pub(crate) const STOCK_TEAMS: [(i64, &str); 10] = [
    (1, "Ferrari"),
    (2, "McLaren"),
    (3, "Red Bull Racing"),
    (4, "Mercedes"),
    (5, "Alpine"),
    (6, "Williams"),
    (7, "Haas"),
    (8, "RB"),
    (9, "Kick Sauber"),
    (10, "Aston Martin"),
];

/// The game's difficulty options, by value.
fn level_names() -> [&'static str; 5] {
    [
        tr("Very easy"),
        tr("Easy"),
        tr("Medium"),
        tr("Hard"),
        tr("Very hard"),
    ]
}

/// The New Career a room starts from, as the dialog has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Create {
    /// The season career type's id, or the stock career.
    pub(crate) career: Option<String>,
    /// Whether the player picked the career type; with a season on, none is picked for them.
    pub(crate) picked: bool,
    pub(crate) team: Option<i64>,
    pub(crate) guidance: bool,
    pub(crate) race_ai: u8,
    pub(crate) car_dev: u8,
    pub(crate) public: bool,
    /// Create room was pressed and waits for the module. Closing the dialog drops it, and so the room.
    pub(crate) awaits_module: bool,
}

impl Default for Create {
    fn default() -> Self {
        Self {
            career: None,
            picked: false,
            team: None,
            guidance: false,
            race_ai: 2,
            car_dev: 2,
            public: false,
            awaits_module: false,
        }
    }
}

impl Create {
    /// Whether the career type is still to pick. Without a season on, the stock career is the only one.
    fn kind_unpicked(&self, seasons: &[Season]) -> bool {
        !self.picked && !seasons.is_empty()
    }

    /// Whether **Create room** has the choices it needs.
    fn can_create(&self, seasons: &[Season]) -> bool {
        self.team.is_some() && !self.kind_unpicked(seasons)
    }

    /// What the game is told to do at its main menu, or what is missing.
    pub(crate) fn intent(&self, first: &str, last: &str) -> Result<LaunchIntent, String> {
        let team = self
            .team
            .filter(|t| STOCK_TEAMS.iter().any(|(id, _)| id == t))
            .ok_or_else(|| tr("Pick the team you will manage.").to_owned())?;
        let (first, last) = (first.trim(), last.trim());
        if first.is_empty() || last.is_empty() {
            return Err(tr("Type your manager's first and last name.").to_owned());
        }
        Ok(LaunchIntent::Create {
            career: self.career.clone(),
            team: team as u8,
            manager: Manager {
                first: first.to_owned(),
                last: last.to_owned(),
            },
            settings: NewCareerSettings {
                first_time_guidance: self.guidance,
                race_sim_ai_difficulty: self.race_ai,
                car_dev_difficulty: self.car_dev,
            },
        })
    }
}

/// What the dialog for a new career says the game does: today's second start, or none with `one_start`.
fn dialog_text(one_start: bool) -> &'static str {
    match one_start {
        true => tr(
            "The game starts and makes the new career. It stays open, and you are in the room once the new career's first screens are closed. Your own saves are never used.",
        ),
        false => tr(
            "The game starts and makes the new career. Then it closes and starts again by itself, once, and you are in the room. Your own saves are never used.",
        ),
    }
}

/// The same while the game makes the career.
pub(super) fn making_text(one_start: bool) -> &'static str {
    match one_start {
        true => tr(
            "Your game is starting and makes the new career. It stays open and joins the room once the new career's first screens are closed.",
        ),
        false => tr(
            "Your game is starting and makes the new career. Then it closes and starts again by itself, once, for the room.",
        ),
    }
}

/// The same for the page's first step.
pub(super) fn first_step_text(one_start: bool) -> &'static str {
    match one_start {
        true => tr(
            "The game makes a new career for the room and stays open. Once the new career's first screens are closed you are in the room, and it has an invite code to share.",
        ),
        false => tr(
            "The game makes a new career for the room, then closes and starts again by itself, once. After that you are in the room, and it has an invite code to share.",
        ),
    }
}

/// How long the game that made a room's career has to close before the launcher ends it to start it for the room.
const CLOSE_WITHIN: Duration = Duration::from_secs(20);
/// How often the module is asked how far the game that made the career is with the room's save.
const TAKEN_EVERY: Duration = Duration::from_secs(1);

/// A create that waits for the game to report the career it made.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub(crate) intent: LaunchIntent,
    pub(crate) name: Option<String>,
    pub(crate) listed: bool,
    pub(crate) began: Instant,
    pub(crate) polling: bool,
    /// The window the create ran in, which starts the game again for the room once the career is made.
    pub(crate) window: AnyWindowHandle,
}

/// The game's slot name (`save8`) as a file in the saves folder.
pub(crate) fn slot_file(saves: &Path, slot: &str) -> PathBuf {
    saves.join(format!("{slot}.sav"))
}

/// What the game does at its main menu for a start of the room's session: the room's own slot is loaded.
pub(crate) fn load_intent(room: &Room) -> Option<LaunchIntent> {
    let slot = room.slot.as_ref()?.file_stem()?.to_str()?.to_owned();
    Some(LaunchIntent::Load { slot })
}

/// The rooms `user` is in, from the open rooms, other than the one this launcher is in.
pub(crate) fn rooms_of<'a>(rooms: &'a [Listed], user: &str, current: Option<&str>) -> Vec<&'a Listed> {
    rooms
        .iter()
        .filter(|r| r.players.iter().any(|p| p.id == user) && Some(r.code.as_str()) != current)
        .collect()
}

impl Shell {
    pub(crate) fn manager_open_create(&mut self, cx: &mut Context<Self>) {
        self.manager.error = None;
        self.manager.kinds_scroll = ScrollHandle::new();
        self.manager.dialog = Some(Dialog::Create(Create::default()));
        self.ask_room_software();
        cx.notify();
    }

    pub(crate) fn manager_set_new(&mut self, change: impl FnOnce(&mut Create), cx: &mut Context<Self>) {
        if let Some(Dialog::Create(c)) = self.manager.dialog.as_mut() {
            change(c);
            cx.notify();
        }
    }

    /// The season career types a new room can start from: those of the addons that are on.
    pub(crate) fn manager_seasons(&self) -> Vec<Season> {
        let Some(side) = self.games.side() else {
            return Vec::new();
        };
        seasons_on(&side.careers, |id| {
            side.listing
                .addons
                .iter()
                .any(|a| a.enabled && a.manifest.id == id)
        })
    }

    /// The intent the game gets with this start: a create waiting for its game, else the room's slot to load.
    pub(crate) fn manager_intent(&self) -> Option<LaunchIntent> {
        match &self.manager.pending {
            Some(p) => Some(p.intent.clone()),
            None => self.manager.view.room.as_ref().and_then(load_intent),
        }
    }

    /// Starts the game for a new multiplayer career: its New Career runs at the main menu with the dialog's choices.
    pub(crate) fn manager_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Create(c)) = self.manager.dialog.clone() else {
            return;
        };
        if self.manager_in_room() || self.manager.pending.is_some() || !self.manager_addons_ready(window, cx)
        {
            return;
        }
        if let Some(why) = self
            .manager_live_refusal()
            .or_else(|| self.manager_careers_full())
        {
            self.manager.error = Some(why);
            cx.notify();
            return;
        }
        let first = self.manager.first.read(cx).value().to_string();
        let last = self.manager.last.read(cx).value().to_string();
        let name = self.manager.room_name.read(cx).value().trim().to_owned();
        if let Some(id) = &c.career
            && !self.manager_seasons().iter().any(|t| &t.id == id)
        {
            self.manager.error = Some(tr("Turn on the addon of that season first.").to_owned());
            cx.notify();
            return;
        }
        if c.kind_unpicked(&self.manager_seasons()) {
            self.manager.error = Some(tr("Pick the career type.").to_owned());
            cx.notify();
            return;
        }
        let intent = match c.intent(&first, &last) {
            Ok(i) => i,
            Err(e) => {
                self.manager.error = Some(e);
                cx.notify();
                return;
            }
        };
        let ask = match self.manager_ask() {
            Ok(ask) => ask,
            Err(e) => {
                self.manager.error = Some(e);
                cx.notify();
                return;
            }
        };
        if mp::loaded().is_none() {
            self.manager_load_then_create(ask, window, cx);
            return;
        }
        self.manager.pending = Some(Pending {
            intent,
            name: Some(name).filter(|n| !n.is_empty()),
            listed: c.public,
            began: Instant::now(),
            polling: false,
            window: window.window_handle(),
        });
        self.manager.dialog = None;
        self.manager.error = None;
        self.play_side(window, cx);
        cx.notify();
    }

    /// Loads the module the new room is made with and then makes it. Without the module the game is not started:
    /// it would make the career and no room.
    fn manager_load_then_create(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if self.manager.working.is_some() {
            return;
        }
        self.manager.working = Some(Work::Create);
        self.manager.error = None;
        if let Some(Dialog::Create(c)) = &mut self.manager.dialog {
            c.awaits_module = true;
        }
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { ask.ready().map(drop) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.manager.working = None;
                if !take_awaited(&mut this.manager.dialog) {
                    note("play: F1 Manager 2024: multiplayer: the room's dialog was closed; no room is made");
                    cx.notify();
                    return;
                }
                match loaded {
                    Ok(()) => this.manager_create(window, cx),
                    Err(e) => {
                        note(&format!(
                            "play: F1 Manager 2024: multiplayer: no room was made: {e}"
                        ));
                        this.manager.error = Some(e);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Plays the room this launcher is in: the game loads the room's slot at its main menu. The player may have gone to
    /// another game since the room's start was asked for, so F1 Manager 2024 is shown first.
    pub(crate) fn manager_play_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.manager_in_room() {
            return;
        }
        let game = GameId::F1Manager24;
        let waited = self.switch_waits(game);
        self.show_game_then(game, window, cx, move |shell, window, cx| {
            match begin(game, shell.games.active, waited) {
                Begin::Start if shell.manager_in_room() => shell.play_side(window, cx),
                Begin::Prompt => {
                    shell.games.invited = Some(game);
                    cx.notify();
                }
                _ => {}
            }
        });
    }

    /// Reads how the game's New Career went while the game runs, and gives up a create whose game never started.
    pub(crate) fn manager_born_tick(&mut self, cx: &mut Context<Self>) {
        let playing = self.manager.playing;
        let starting = self
            .games
            .side_of(GameId::F1Manager24)
            .is_some_and(|s| s.starting);
        let Some((began, polling, name, listed, window)) = self
            .manager
            .pending
            .as_ref()
            .map(|p| (p.began, p.polling, p.name.clone(), p.listed, p.window))
        else {
            return;
        };
        if !playing {
            if !starting && began.elapsed() > BEGIN_WITHIN {
                self.manager.pending = None;
                post(
                    Notification::error(tr("F1 Manager 2024 didn't start, so no room was made.")),
                    cx,
                );
            }
            return;
        }
        if polling {
            return;
        }
        let Some(client) = mp::loaded() else {
            return;
        };
        let Ok(ask) = self.manager_ask() else {
            return;
        };
        if let Some(p) = self.manager.pending.as_mut() {
            p.polling = true;
        }
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    match client.launch_outcome()? {
                        LaunchOutcome::Created { slot } => {
                            let saves = super::manager::saves_folder()?;
                            swofty_core::games::f1_manager_24::tracks::ids::settle(&ask.root);
                            let here = Here::read(&ask.root, &saves, ask.copy.as_deref());
                            let slot = slot_file(&saves, &slot);
                            let made = start::repair_before_share(&ask.root, &slot)
                                .map_err(|e| sentence(&e.to_string()))
                                .and_then(|_| {
                                    client
                                        .create_new(
                                            &ask.token,
                                            &ask.user,
                                            &here,
                                            &slot,
                                            name.as_deref(),
                                            listed,
                                        )
                                        .map_err(|e| sentence(&e))
                                });
                            client.clear_launch_intent().ok();
                            made.map(|r| Some(Ok(r)))
                        }
                        LaunchOutcome::Failed { step, why } => {
                            client.clear_launch_intent().ok();
                            note(&format!(
                                "play: F1 Manager 2024: multiplayer: the career wasn't made at {step}: {why}"
                            ));
                            let said = if step == "season" {
                                tr("The career was made, but it didn't open with its season. Close the game, then create the room again.")
                            } else {
                                tr("The game couldn't make the career. Close it, then create the room again.")
                            };
                            Ok(Some(Err(said.to_owned())))
                        }
                        _ => Ok(None),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                match done {
                    Ok(None) => {
                        if let Some(p) = this.manager.pending.as_mut() {
                            p.polling = false;
                        }
                    }
                    Ok(Some(Ok(room))) => {
                        this.manager.pending = None;
                        match mp::loaded().and_then(|c| c.first_start().map(|copy| (c, copy))) {
                            Some((client, copy)) => this.manager_take_over(client, copy, room, window, cx),
                            None => this.manager_start_again(&room, window, cx),
                        }
                    }
                    Ok(Some(Err(e))) | Err(e) => {
                        note(&format!(
                            "play: F1 Manager 2024: multiplayer: no room was made: {e}"
                        ));
                        this.manager.pending = None;
                        this.manager.error = Some(e.clone());
                        post(Notification::error(e), cx);
                    }
                }
                this.manager_tick(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Closes the game that made the career of `room` and starts it again for the room.
    fn manager_start_again(&mut self, room: &Room, window: AnyWindowHandle, cx: &mut Context<Self>) {
        self.manager.relaunch = Some(window);
        self.stop_side(GameId::F1Manager24, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_WITHIN).await;
            this.update(cx, |this, _| {
                if this.manager.relaunch.is_some() {
                    this.kill_side(GameId::F1Manager24);
                }
            })
            .ok();
        })
        .detach();
        post(
            Notification::success(trf!(
                "Room {code} is open. F1 Manager 2024 restarts to play the room live.",
                code = room.code
            )),
            cx,
        );
    }

    /// Goes on in `room` with the open game that made its career in `copy`, and starts the game again, with the reason in
    /// the log, when that doesn't work. Nothing once the player closed the game.
    fn manager_take_over(
        &mut self,
        client: Arc<Client>,
        copy: PathBuf,
        room: Room,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        post(
            Notification::success(trf!(
                "Room {code} is open. Your game joins it once the new career's first screens are closed.",
                code = room.code
            )),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let taken = {
                let (client, room) = (client.clone(), room.clone());
                cx.background_executor()
                    .spawn(async move {
                        let lines = client.take_over(&copy, &room)?;
                        for line in lines {
                            note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
                        }
                        Ok::<(), String>(())
                    })
                    .await
            };
            let mut waiting = Waiting::since(Instant::now());
            let mut verdict = match taken {
                Ok(()) => Verdict::Wait,
                Err(why) => Verdict::Again(why),
            };
            while verdict == Verdict::Wait {
                cx.background_executor().timer(TAKEN_EVERY).await;
                if !this.update(cx, |this, _| this.manager.playing).unwrap_or(false) {
                    return;
                }
                let (asked, code) = (client.clone(), room.code.clone());
                let (in_room, said) = cx
                    .background_executor()
                    .spawn(async move { (asked.still_in(&code), asked.taken_over()) })
                    .await;
                verdict = waiting.look(Instant::now(), said).while_in_room(in_room);
            }
            if matches!(verdict, Verdict::Again(_)) {
                let code = room.code.clone();
                let in_room = cx
                    .background_executor()
                    .spawn(async move { client.still_in(&code) })
                    .await;
                verdict = verdict.while_in_room(in_room);
            }
            this.update(cx, |this, cx| {
                match verdict {
                    Verdict::Again(why) if this.manager.playing => {
                        note(&format!(
                            "play: F1 Manager 2024: multiplayer: one start: the game starts again: {why}"
                        ));
                        this.manager_start_again(&room, window, cx);
                    }
                    Verdict::Left => note(
                        "play: F1 Manager 2024: multiplayer: one start: the player left the room; the game stays open",
                    ),
                    Verdict::InRoom => note(
                        "play: F1 Manager 2024: multiplayer: one start: the game has the room's save and is in the room",
                    ),
                    _ => {}
                }
                this.manager_tick(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The game the launcher started closed: a create that never got its career is dropped.
    pub(crate) fn manager_born_closed(&mut self, cx: &mut Context<Self>) {
        if self.manager.pending.take().is_some() && !self.manager_in_room() {
            post(
                Notification::info(tr(
                    "The game closed before the career was made, so no room was opened.",
                )),
                cx,
            );
        }
    }

    /// The rooms this account is in: the one this launcher is in, and the others it was seated in.
    pub(super) fn manager_own_rooms(&self) -> Vec<&Listed> {
        let user = self.manager_ask().map(|a| a.user).unwrap_or_default();
        let current = self.manager.view.room.as_ref().map(|r| r.code.clone());
        rooms_of(&self.manager.rooms, &user, current.as_deref())
    }

    /// [`Shell::manager_own_rooms`], each with Open.
    pub(crate) fn manager_rooms_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let card = rail_card(tr("YOUR ROOMS"), p);
        let mine = self.manager_own_rooms();
        let blocked = self.manager.working.is_some();
        card.children(mine.into_iter().take(4).enumerate().map(|(i, r)| {
            let code = r.code.clone();
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(match r.name.trim().is_empty() {
                                    true => tr("Room").to_owned(),
                                    false => r.name.clone(),
                                }),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(r.code.clone()),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("f1m-mp-open-{i}")))
                        .outline()
                        .tap_sm()
                        .label(tr("Open"))
                        .disabled(blocked)
                        .on_click(cx.listener(move |this, _, _, cx| this.manager_rejoin(code.clone(), cx))),
                )
        }))
    }

    pub(super) fn manager_create_dialog(
        &self,
        c: &Create,
        p: Palette,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let working = self.manager.working;
        let full = self.manager_careers_full();
        let logos = &self.manager.shown.logos;
        let seasons = self.manager_seasons();
        let unpicked = c.kind_unpicked(&seasons);
        let create = Button::new("f1m-mp-create")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Plus)
            .label(tr("Create room"))
            .loading(working == Some(Work::Create))
            .disabled(!c.can_create(&seasons) || working.is_some() || full.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.manager_create(window, cx)));
        let shell = cx.entity().downgrade();
        let set = move |change: fn(&mut Create, u8), value: u8| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |s, cx| s.manager_set_new(|c| change(c, value), cx))
                    .ok();
            }
        };
        let kind_shell = cx.entity().downgrade();
        let kind = |career: Option<String>| {
            let shell = kind_shell.clone();
            move |_: &mut Window, cx: &mut App| {
                let career = career.clone();
                shell
                    .update(cx, |s, cx| {
                        s.manager_set_new(
                            |c| {
                                c.career = career;
                                c.picked = true;
                            },
                            cx,
                        )
                    })
                    .ok();
            }
        };
        let kinds = seasons.iter().fold(
            Segmented::new("f1m-mp-kind", p).item(
                tr("Stock 2024"),
                c.career.is_none() && !unpicked,
                kind(None),
            ),
            |s, t| {
                s.item(
                    t.name.clone(),
                    c.career.as_deref() == Some(t.id.as_str()),
                    kind(Some(t.id.clone())),
                )
            },
        );
        let teams: Vec<AnyElement> = STOCK_TEAMS
            .iter()
            .map(|(id, name)| {
                let id = *id;
                SeatCard::new(
                    SharedString::from(format!("f1m-mp-team-{id}")),
                    (*name).to_owned(),
                )
                .colour(team_colour(id))
                .logo(logos.get(&id).cloned())
                .dense(true)
                .picked(c.team == Some(id))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.manager_set_new(|c| c.team = Some(id), cx);
                }))
                .into_any_element()
            })
            .collect();
        let guidance = Segmented::new("f1m-mp-guidance", p)
            .item(tr("Off"), !c.guidance, set(|c, _| c.guidance = false, 0))
            .item(tr("On"), c.guidance, set(|c, _| c.guidance = true, 1));
        let levels = |id: &'static str, now: u8, change: fn(&mut Create, u8)| {
            level_names()
                .into_iter()
                .enumerate()
                .fold(Segmented::new(id, p), |s, (i, name)| {
                    s.item(name, now == i as u8, set(change, i as u8))
                })
        };
        let race_ai = levels("f1m-mp-race-ai", c.race_ai, |c, v| c.race_ai = v);
        let car_dev = levels("f1m-mp-car-dev", c.car_dev, |c, v| c.car_dev = v);
        let who_shell = cx.entity().downgrade();
        let pick = |public: bool| {
            let shell = who_shell.clone();
            move |_: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |s, cx| s.manager_set_new(|c| c.public = public, cx))
                    .ok();
            }
        };
        let who = v_flex()
            .gap(px(8.))
            .child(
                h_flex().child(
                    Segmented::new("f1m-mp-who", p)
                        .item(tr("Private"), !c.public, pick(false))
                        .item(tr("Public"), c.public, pick(true)),
                ),
            )
            .child(
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(match c.public {
                        true => tr("Listed for every F1 Manager 2024 player."),
                        false => tr("Players join with the invite code."),
                    }),
            );
        let busy = working.is_some();
        let column = |field: Field| div().flex_1().min_w_0().child(field);
        let sideways =
            |id: &'static str, row: Segmented| h_flex().id(id).w_full().overflow_x_scroll().child(row);
        let kinds = side_scroll_on(
            "f1m-mp-kind-more",
            sideways("f1m-mp-kind-row", kinds),
            &self.manager.kinds_scroll,
            p.surface,
            p,
            cx,
        );
        // The wheel over the row turns the row, not the dialog behind it too.
        let row = self.manager.kinds_scroll.clone();
        let kinds = div().w_full().child(kinds).on_scroll(move |_, _, cx| {
            if row.max_offset().x > px(0.) {
                cx.stop_propagation();
            }
        });
        let body = v_flex()
            .id("f1m-mp-create-body")
            .flex_1()
            .min_h_0()
            .gap(px(12.))
            .overflow_y_scroll()
            .child(Field::new(tr("Career type"), kinds))
            .when(unpicked, |body| {
                body.child(
                    div()
                        .flex_shrink_0()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(tr("Pick the career type.")),
                )
            })
            // The cards clip what doesn't fit, so in a low window they would shrink instead of the dialog scrolling.
            .child(div().flex_shrink_0().child(Field::new(
                tr("Team"),
                div().w_full().grid().grid_cols(5).gap(px(8.)).children(teams),
            )))
            .child(Field::new(
                tr("Manager"),
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.manager.first).disabled(busy)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.manager.last).disabled(busy)),
                    ),
            ))
            // Below each other: in most languages the five options need more than half the dialog's width.
            .child(Field::new(
                tr("Race simulation AI difficulty"),
                sideways("f1m-mp-race-ai-row", race_ai).restrict_scroll_to_axis(),
            ))
            .child(Field::new(
                tr("Car development difficulty"),
                sideways("f1m-mp-car-dev-row", car_dev).restrict_scroll_to_axis(),
            ))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_start()
                    .child(column(Field::new(
                        tr("First-time guidance"),
                        h_flex().child(guidance),
                    )))
                    .child(column(Field::new(tr("Who can join"), who))),
            )
            .child(Field::new(
                tr("Room name"),
                Input::new(&self.manager.room_name).disabled(busy),
            ))
            .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(tr(
                "The room plays with the addons you have on now. Players get them before they play.",
            )))
            .children(self.manager.view.older_line().map(Callout::info));
        dialog_card(880., p)
            .gap(px(12.))
            .p(px(18.))
            .max_h((height - fixed(crate::shell::BAR_HEIGHT) - px(48.)).max(px(320.)))
            .child(
                self.dialog_head(
                    badge(IconName::Users, 40., p).into_any_element(),
                    tr("New multiplayer career").to_owned(),
                    Some(dialog_text(self.manager.one_start == Some(true)).to_owned()),
                    p,
                    cx,
                )
                .flex_shrink_0(),
            )
            .child(body)
            // Under the scrolling part, so that it is in sight in a low window too.
            .children(
                full.or_else(|| self.manager.error.clone())
                    .map(|why| div().flex_shrink_0().child(Callout::error(why))),
            )
            .child(self.dialog_foot(create, cx).flex_shrink_0())
    }
}

/// Whether `dialog` is still the one whose Create room waits for the module; it waits no longer.
fn take_awaited(dialog: &mut Option<Dialog>) -> bool {
    match dialog {
        Some(Dialog::Create(c)) => std::mem::take(&mut c.awaits_module),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    fn ready() -> Create {
        Create {
            team: Some(3),
            ..Create::default()
        }
    }

    #[test]
    fn a_dialog_closed_while_the_module_loads_makes_no_room() {
        let asked = Create {
            awaits_module: true,
            ..ready()
        };
        let mut dialog = Some(Dialog::Create(asked));
        assert!(take_awaited(&mut dialog));
        assert!(!take_awaited(&mut dialog));
        let mut closed = None;
        assert!(!take_awaited(&mut closed));
        let mut reopened = Some(Dialog::Create(Create::default()));
        assert!(!take_awaited(&mut reopened));
    }

    #[test]
    fn a_create_starts_the_watcher_before_it_sets_the_intent() {
        use std::cell::RefCell;
        struct Fake {
            room: bool,
            calls: RefCell<Vec<&'static str>>,
        }
        impl super::super::manager::IntentSteps for Fake {
            fn has_room(&self) -> bool {
                self.room
            }
            fn live_start(&self) -> Result<(), String> {
                self.calls.borrow_mut().push("live.start");
                Ok(())
            }
            fn set_intent(&self, _: &LaunchIntent) -> Result<(), String> {
                self.calls.borrow_mut().push("launch.set");
                Ok(())
            }
        }
        let intent = ready().intent("Ada", "Lovelace").unwrap();
        let create = Fake {
            room: false,
            calls: Default::default(),
        };
        super::super::manager::set_intent(&create, &intent).unwrap();
        assert_eq!(*create.calls.borrow(), ["live.start", "launch.set"]);
        let play = Fake {
            room: true,
            calls: Default::default(),
        };
        super::super::manager::set_intent(&play, &intent).unwrap();
        assert_eq!(
            *play.calls.borrow(),
            ["launch.set"],
            "a room's watcher already runs"
        );
    }

    #[test]
    fn the_dialog_makes_the_games_new_career_intent() {
        let c = Create {
            guidance: true,
            race_ai: 3,
            car_dev: 1,
            ..ready()
        };
        let intent = c.intent(" Ada ", "Lovelace").unwrap();
        assert_eq!(
            serde_json::to_value(&intent).unwrap(),
            json!({
                "action": "create", "team": 3, "manager": { "first": "Ada", "last": "Lovelace" },
                "settings": { "first_time_guidance": true, "race_sim_ai_difficulty": 3, "car_dev_difficulty": 1 }
            })
        );
    }

    #[test]
    fn a_season_choice_rides_in_the_intent_and_stock_leaves_it_out() {
        let season = Create {
            career: Some("swofty.f1m-seasons-2021/2021".into()),
            ..ready()
        };
        let doc = serde_json::to_value(season.intent("Ada", "Lovelace").unwrap()).unwrap();
        assert_eq!(doc["career"], "swofty.f1m-seasons-2021/2021");
        let stock = serde_json::to_value(ready().intent("Ada", "Lovelace").unwrap()).unwrap();
        assert!(stock.get("career").is_none());
    }

    #[test]
    fn only_the_season_types_of_addons_that_are_on_are_offered_in_year_order() {
        use std::collections::BTreeMap;
        let kind = |id: &str, year| swofty_core::games::AddonCareer {
            id: id.into(),
            name: format!("{year} Season"),
            year: Some(year),
            saves: Vec::new(),
        };
        let careers = Careers {
            warnings: Vec::new(),
            of_addon: BTreeMap::from([
                ("b".to_owned(), vec![kind("b/2020", 2020)]),
                ("a".to_owned(), vec![kind("a/2022", 2022), kind("a/2021", 2021)]),
                ("off".to_owned(), vec![kind("off/2019", 2019)]),
            ]),
            ..Careers::default()
        };
        let offered = seasons_on(&careers, |id| id != "off");
        let ids: Vec<&str> = offered.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["b/2020", "a/2021", "a/2022"]);
        assert_eq!(offered[0].name, "2020 Season");
    }

    #[test]
    fn with_a_season_on_no_career_type_is_picked_for_the_player() {
        let seasons = [Season {
            id: "a/2021".into(),
            name: "2021 Season".into(),
        }];
        assert!(Create::default().kind_unpicked(&seasons));
        assert!(
            !Create::default().kind_unpicked(&[]),
            "only the stock career is offered"
        );
        let picked = Create {
            picked: true,
            ..Create::default()
        };
        assert!(!picked.kind_unpicked(&seasons), "the stock career, picked");
        let team = Some(3);
        assert!(
            !Create {
                team,
                ..Create::default()
            }
            .can_create(&seasons)
        );
        assert!(
            Create {
                team,
                ..picked.clone()
            }
            .can_create(&seasons)
        );
        assert!(!picked.can_create(&seasons), "no team");
    }

    #[test]
    fn a_create_needs_a_stock_team_and_both_names() {
        assert!(Create::default().intent("Ada", "Lovelace").is_err());
        assert!(ready().intent("", "Lovelace").is_err());
        assert!(ready().intent("Ada", "  ").is_err());
        let made = Create {
            team: Some(32),
            ..Create::default()
        };
        assert!(
            made.intent("Ada", "Lovelace").is_err(),
            "the created team is not a stock team"
        );
        assert_eq!(STOCK_TEAMS.len(), 10);
    }

    #[test]
    fn a_room_start_loads_the_rooms_own_slot() {
        let room = Room {
            slot: Some(PathBuf::from("/saves/save7.sav")),
            ..Room::default()
        };
        assert_eq!(
            load_intent(&room),
            Some(LaunchIntent::Load { slot: "save7".into() })
        );
        assert_eq!(load_intent(&Room::default()), None);
        assert_eq!(
            slot_file(Path::new("/saves"), "save8"),
            PathBuf::from("/saves/save8.sav")
        );
    }

    #[test]
    fn your_rooms_are_the_ones_the_account_is_in() {
        let room = |code: &str, user: &str| -> Listed {
            serde_json::from_value(json!({
                "code": code, "name": code, "players": [{ "id": user, "name": "x", "host": true }]
            }))
            .unwrap()
        };
        let all = [room("A", "u1"), room("B", "u2"), room("C", "u1")];
        let mine = rooms_of(&all, "u1", Some("C"));
        assert_eq!(mine.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(), ["A"]);
    }

    #[test]
    fn the_multiplayer_page_never_lists_or_reads_singleplayer_saves() {
        let pages = [
            include_str!("manager.rs"),
            include_str!("manager_born.rs"),
            include_str!("manager_page.rs"),
            include_str!("manager_shown.rs"),
        ];
        for text in pages {
            let code = text.split("#[cfg(test)]").next().unwrap();
            for banned in [
                "saves::list",
                "saves::read",
                "Source::Save",
                "Pick::Save",
                "YOUR CAREERS",
                "describe(",
            ] {
                assert!(!code.contains(banned), "{banned}");
            }
        }
    }

    #[test]
    fn the_texts_announce_a_second_start_unless_the_module_has_one_start_on() {
        for text in [dialog_text, making_text, first_step_text] {
            assert!(text(false).contains("starts again by itself, once"));
            assert!(text(true).contains("stays open") && !text(true).contains("starts again"));
        }
    }

    #[test]
    fn a_start_is_what_it_was_unless_it_makes_a_career_and_the_module_has_one_start_on() {
        use super::super::manager::goes_on_in_room;
        let create = Create {
            team: Some(3),
            ..Create::default()
        }
        .intent("Ada", "Lovelace")
        .unwrap();
        assert!(goes_on_in_room(Some(&create), || true));
        assert!(
            !goes_on_in_room(Some(&create), || false),
            "the switch is off, or the module is older"
        );
        let load = LaunchIntent::Load { slot: "save7".into() };
        for other in [None, Some(&load)] {
            assert!(!goes_on_in_room(other, || panic!("the module was asked")));
        }
    }
}
