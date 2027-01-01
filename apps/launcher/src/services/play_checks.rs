use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use swofty_core::addons::files::{Damage, Damaged, Problem};
use swofty_core::data::space::Room;
use swofty_core::diagnostics::launch;
use swofty_core::games::{CarBindings, TextureFault};
use swofty_core::online::multiplayer::matching::{self, Barred, LeftOff};
use swofty_core::stdlib::careers::{MissingRound, Why};
use swofty_core::store::Store;
use swofty_core::updates::managed;
use swofty_i18n::{fill, tr, trf, trn};

use crate::features::multiplayer::{barred_lines, left_off_title};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoteLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub level: NoteLevel,
    pub title: String,
    pub body: String,
    pub sticky: bool,
}

impl Note {
    fn warning(title: &str, body: String) -> Self {
        Self {
            level: NoteLevel::Warning,
            title: title.to_owned(),
            body,
            sticky: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Go,
    Stop(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gate {
    pub write_blocked: bool,
    pub setup_done: bool,
    pub offline_accepted: bool,
    pub first_launch: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Timings(Vec<(&'static str, Duration)>);

impl Timings {
    pub(crate) fn time<T>(&mut self, step: &'static str, f: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let out = f();
        self.0.push((step, started.elapsed()));
        out
    }

    pub(crate) fn line(&self) -> String {
        let total: Duration = self.0.iter().map(|(_, d)| *d).sum();
        Self::format(total, &self.0)
    }

    fn format(total: Duration, steps: &[(&'static str, Duration)]) -> String {
        let parts: Vec<String> = steps
            .iter()
            .map(|(name, d)| format!("{name} {}", d.as_millis()))
            .collect();
        format!("[play] checks {} ms ({})", total.as_millis(), parts.join(", "))
    }
}

pub(crate) struct Inputs {
    pub store: Store,
    pub profile: String,
    pub game: PathBuf,
    pub build_id: Option<u64>,
    /// The launch is for a room that takes cosmetic addons only from the Addon Browser.
    pub room: bool,
    /// The launch is for any room, whose careers aren't the player's own to ask about.
    pub any_room: bool,
    pub steam_saves_once: bool,
}

pub(crate) struct Checked {
    pub profile: String,
    pub game: PathBuf,
    pub gate: Gate,
    pub notes: Vec<Note>,
    pub verdict: Verdict,
    pub room: Room,
    pub timings: Timings,
    /// Lines for the app log after the timings line.
    pub lines: Vec<String>,
    /// On addons whose files are not what their install wrote.
    pub damaged: Vec<Damaged>,
    /// The notes hold the last build's HUD customisation warning.
    pub hud_noted: bool,
    pub left_out_noted: bool,
    /// The notes hold the last build's missing entrants.
    pub entrants_noted: bool,
    /// Files of Simplified for Swofty were gone again straight after it was installed again.
    pub reinstalled_in_vain: bool,
    /// The addons that draw over the game while RivaTuner Statistics Server is running.
    pub rtss: Vec<String>,
    /// The rounds to come of the player's careers whose tracks won't be in the game, but for the ones already
    /// answered.
    pub career_tracks: Vec<MissingRound>,
}

pub(crate) fn run(inputs: Inputs) -> Checked {
    let Inputs {
        store,
        profile,
        game,
        build_id,
        room,
        any_room,
        steam_saves_once,
    } = inputs;
    let mut timings = Timings::default();
    let gate = timings.time("gate", || Gate {
        write_blocked: swofty_core::platform::run_as_admin::write_blocker(&game).is_some(),
        setup_done: swofty_core::game_folder::setup::done(&store.root),
        offline_accepted: swofty_core::offline::is_accepted(&store.root),
        first_launch: swofty_core::game_folder::setup::first_launch(&store.root),
    });
    let mut notes = Vec::new();
    let mut lines = Vec::new();
    let mut damaged = Vec::new();
    let mut hud_noted = false;
    let mut left_out_noted = false;
    let mut entrants_noted = false;
    let mut career_tracks = Vec::new();
    let room_stop = match room {
        true => timings.time("room addons", || {
            room_addons(&store, &profile, &mut notes, &mut lines)
        }),
        false => None,
    };
    let gone_again = timings.time("reinstall", || {
        reinstall(&store, &profile, &mut notes, &mut lines)
    });
    let verdict = match (
        timings.time("profile", || store.profile(&profile)),
        timings.time("addons", || store.addons()),
    ) {
        (Ok(p), Ok(installed)) => {
            if !p.is_vanilla() {
                damaged = timings.time("files", || {
                    swofty_core::addons::files::damaged(&store, p.enabled(), &installed)
                });
                for d in &damaged {
                    for text in d.lines() {
                        let mut line = String::new();
                        let _ = write!(line, "[play] files: {} {text}", d.id);
                        lines.push(line);
                    }
                }
            }
            let stop = room_stop.or_else(|| damaged_stop(&damaged)).or_else(|| {
                if p.is_vanilla() {
                    return None;
                }
                timings.time("car archives", || car_archive_stop(&store, &game, build_id))
            });
            if let Some(stop) = stop {
                Verdict::Stop(stop)
            } else {
                let catalog = timings.time("catalog", || {
                    swofty_core::catalog::cached(&store.root).unwrap_or_default()
                });
                timings.time("lonely", || {
                    notes.extend(lonely(&store, &p, &installed, &catalog))
                });
                let bad = timings.time("sounds", || {
                    swofty_core::games::def(swofty_core::game::GameId::F1_25)
                        .build
                        .map(|build| build.unsupplied_sound_files(&game, &store, &p.name))
                        .unwrap_or_default()
                });
                if !bad.is_empty() {
                    let mut line = String::new();
                    let _ = write!(
                        line,
                        "[play] not a sound bundle in the game folder: {}",
                        bad.join(", ")
                    );
                    lines.push(line);
                    notes.push(sound_bundle_note(&bad));
                }
                if !p.is_vanilla() {
                    let (note, found) = timings.time("textures", || {
                        short_textures(&p, &installed, |build, enabled| {
                            build.known_short_textures(&store, &p.name, enabled)
                        })
                    });
                    notes.extend(note);
                    lines.extend(found);
                    let (warned, found) = timings.time("car bindings", || {
                        car_bindings(&installed, &known_car_bindings(&store, &p))
                    });
                    notes.extend(warned);
                    lines.extend(found);
                    let found = timings.time("withdrawn", || {
                        swofty_core::catalog::withdrawn::enabled(&store, p.enabled())
                    });
                    if !found.is_empty() {
                        let labels: Vec<String> = found.iter().map(|w| w.label()).collect();
                        let mut line = String::new();
                        let _ = write!(line, "[play] withdrawn addons on: {}", labels.join(", "));
                        lines.push(line);
                        notes.push(withdrawn_note(&labels));
                    }
                }
                let all = match p.is_vanilla() {
                    true => Default::default(),
                    false => timings.time("deps", || swofty_core::stdlib::deps::read_all(&store, &installed)),
                };
                let stop = timings.time("track limit", || {
                    let (note, line, stop) = track_limit_note(&store, &game, build_id, &p, &all, any_room);
                    notes.extend(note);
                    lines.extend(line);
                    stop
                });
                if !p.is_vanilla() && !any_room {
                    let (missing, line) = timings.time("career tracks", || {
                        missing_career_tracks(&store, &game, build_id, &p, &all, steam_saves_once, any_room)
                    });
                    career_tracks = missing;
                    lines.extend(line);
                }
                if !p.is_vanilla() {
                    let last = timings.time("hud", || swofty_core::profile::conflicts::last(&store, &p.name));
                    if let Some(note) = hud_editor_note(last.as_ref(), &p) {
                        hud_noted = true;
                        notes.push(note);
                    }
                    notes.extend(missing_engines_note(&store, last.as_ref(), &p));
                    if let Some(note) = left_out_db_note(last.as_ref(), &p) {
                        left_out_noted = true;
                        notes.push(note);
                    }
                    notes.extend(timings.time("looks", || look_note(&store, &p, &installed, &catalog)));
                    notes.extend(timings.time("grid", || grid_note(&store, &p, &installed, &catalog)));
                    if let Some(note) = room
                        .then(|| room_missing_entrants_note(last.as_ref(), &p))
                        .flatten()
                    {
                        entrants_noted = true;
                        notes.push(note);
                    }
                }
                let checked = registry(&store, &game, &p, &installed, &all, &mut notes, &mut timings);
                track_stop(checked, stop)
            }
        }
        _ => room_stop.map_or(Verdict::Go, Verdict::Stop),
    };
    let rtss = timings.time("rtss", || {
        let painters = swofty_core::diagnostics::overlay_guard::painters(&store, &profile);
        if painters.is_empty() {
            return Vec::new();
        }
        swofty_core::diagnostics::overlay_guard::rtss_hides(
            &painters,
            swofty_core::platform::process::rtss_running(),
        )
    });
    if !rtss.is_empty() {
        let mut line = String::new();
        let _ = write!(
            line,
            "[play] rtss.exe is running, so {} cannot draw over the game",
            rtss.join(", ")
        );
        lines.push(line);
    }
    notes.extend(gone_again_note(
        &gone_again,
        &store.addons_dir().join(managed::ID),
        &damaged,
    ));
    let room = timings.time("room", || Room::now(&store.root));
    Checked {
        profile,
        game,
        gate,
        notes,
        verdict,
        room,
        timings,
        lines,
        damaged,
        hud_noted,
        left_out_noted,
        entrants_noted,
        reinstalled_in_vain: !gone_again.is_empty(),
        rtss,
        career_tracks,
    }
}

const REINSTALL_LOOKUP: Duration = Duration::from_secs(10);

/// Installs Simplified for Swofty again when the profile turns it on and files of it are gone. Returns the files
/// gone again straight after.
fn reinstall(store: &Store, profile: &str, notes: &mut Vec<Note>, lines: &mut Vec<String>) -> Vec<String> {
    let Some(version) = managed::broken(store).filter(|_| managed::on_in(store, profile)) else {
        return Vec::new();
    };
    let mut line = String::from("[play] files: ");
    let installed = managed::release_now(&version, REINSTALL_LOOKUP)
        .map_err(|e| e.to_string())
        .and_then(|r| managed::install_again(store, &r).map_err(|e| e.to_string()));
    let gone_again = match installed {
        Ok((version, gone)) if gone.is_empty() => {
            let _ = write!(line, "installed {} {version} again", managed::ID);
            let body = trf!(
                "Some of its files were gone, so the launcher installed {name} {version} again.",
                name = managed::NAME,
                version = version
            );
            notes.push(Note::warning(
                &trf!("Reinstalled {name}", name = managed::NAME),
                body,
            ));
            Vec::new()
        }
        Ok((version, gone)) => {
            let _ = write!(
                line,
                "{} gone again after installing {} {version}",
                gone.join(", "),
                managed::ID
            );
            gone
        }
        Err(e) => {
            let _ = write!(line, "could not install {} again: {e}", managed::ID);
            Vec::new()
        }
    };
    lines.push(line);
    gone_again
}

/// Gone files of an addon, as the damage dialog says them.
pub(crate) fn gone_files(gone: &[String]) -> String {
    let lines: Vec<String> = gone
        .iter()
        .map(|path| {
            damage_line(&Damage {
                path: path.clone(),
                problem: Problem::Missing,
                stops: false,
            })
        })
        .collect();
    lines.join(", ")
}

/// The warning for files gone again after a reinstall, when no damage dialog says it: a lost program stops
/// nothing, and Play would otherwise download it again every time without a word.
fn gone_again_note(gone: &[String], folder: &Path, damaged: &[Damaged]) -> Option<Note> {
    let shown = damaged.iter().any(|d| d.id == managed::ID && d.stops_play());
    if gone.is_empty() || shown {
        return None;
    }
    let body = trf!(
        "{files}, right after the launcher installed {name} again. An antivirus most likely removes it. Allow the folder {folder} in your antivirus, then press Play.",
        files = gone_files(gone),
        name = managed::NAME,
        folder = folder.display()
    );
    let title = trf!("{name} is missing its program", name = managed::NAME);
    Some(Note::warning(&title, body))
}

/// A public room or a career takes a cosmetic addon only as the Addon Browser installed it, checked again as
/// its game starts. A profile the room built turns the others off; the player's own profile stops the launch.
fn room_addons(
    store: &Store,
    profile: &str,
    notes: &mut Vec<Note>,
    lines: &mut Vec<String>,
) -> Option<String> {
    let listing = || matching::listing_for_installed(store);
    let built = matching::is_room_profile(profile);
    let checked = match built {
        true => matching::turn_off_barred(store, profile, listing),
        false => matching::barred_on(store, profile, listing),
    };
    let left_off = match checked {
        Ok(left_off) if left_off.is_empty() => return None,
        Ok(left_off) => left_off,
        Err(e) => return Some(trf!("Couldn't read your addons: {e}", e = e)),
    };
    let said = barred_lines(&left_off).join("; ");
    let mut line = String::new();
    let _ = write!(line, "[play] cosmetic addons a room can't use: {said}");
    lines.push(line);
    if built {
        let title = left_off_title(left_off.len());
        notes.push(Note::warning(&title, said));
        return None;
    }
    Some(room_stop(&left_off))
}

pub(crate) fn room_stop(left_off: &[LeftOff]) -> String {
    if left_off.iter().any(|l| l.why == Barred::Unreachable) {
        let names: Vec<&str> = left_off.iter().map(|l| l.name.as_str()).collect();
        return trf!(
            "Discover can't be reached, so these addons can't be checked: {names}. Try again later, or turn them off.",
            names = names.join(", ")
        );
    }
    trf!(
        "Rooms take cosmetic addons only as Discover installs them. Turn these off or fix them, then retry: {addons}",
        addons = barred_lines(left_off).join("; ")
    )
}

pub(crate) fn rtss_title() -> &'static str {
    tr("RivaTuner Statistics Server is running")
}

pub(crate) fn rtss_text(addons: &[String]) -> String {
    trf!(
        "RivaTuner Statistics Server is running, and while it is, {addons} can't draw over the game. Exit \
         RivaTuner Statistics Server and MSI Afterburner from the system tray, then press Play.",
        addons = addons.join(", ")
    )
}

pub(crate) fn hud_editor_title() -> &'static str {
    tr("HUD customisation closes the game")
}

/// The HUD customisation warning of the profile's last build, while the profile turns on the same
/// addons in the same order.
pub(crate) fn hud_editor_note(
    last: Option<&swofty_core::profile::conflicts::Report>,
    profile: &swofty_core::profile::Profile,
) -> Option<Note> {
    let text = last.filter(|r| r.is_current(profile))?.hud_editor.clone()?;
    Some(Note::warning(hud_editor_title(), text))
}

pub(crate) fn missing_entrants_title() -> &'static str {
    tr("F1 25 would crash with these addons")
}

/// What to say about line-ups that name the missing `entrants`, because of `addons` when they are on record.
pub(crate) fn missing_entrants_text(addons: &BTreeSet<String>, entrants: &BTreeSet<String>) -> String {
    let what = trf!(
        "F1 25's line-ups name drivers that are missing: {drivers}. F1 25 would crash before its main menu.",
        drivers = launch::some_of(entrants)
    );
    let then = match addons.is_empty() {
        true => {
            tr("Update or turn off the addon you added or changed last, then press Play again.").to_owned()
        }
        false => trf!(
            "This comes from: {addons}. Update it or turn it off, then press Play again.",
            addons = launch::some_of(addons)
        ),
    };
    format!("{what}\n\n{then}")
}

/// [`missing_entrants_text`] of the build in `last`, for a room's start, which is never stopped to ask.
fn room_missing_entrants(last: &swofty_core::profile::conflicts::Report) -> Option<String> {
    let missing = &last.missing_entrants;
    let addons = missing.iter().filter_map(|m| m.name.clone()).collect();
    let entrants = missing.iter().flat_map(|m| m.entrants.clone()).collect();
    (!missing.is_empty()).then(|| missing_entrants_text(&addons, &entrants))
}

/// [`room_missing_entrants`] of the profile's last build, while the profile turns on the same addons in the same
/// order.
fn room_missing_entrants_note(
    last: Option<&swofty_core::profile::conflicts::Report>,
    profile: &swofty_core::profile::Profile,
) -> Option<Note> {
    let text = room_missing_entrants(last.filter(|r| r.is_current(profile))?)?;
    Some(Note::warning(missing_entrants_title(), text))
}

/// [`room_missing_entrants`] of a build made at or after `since`.
pub(crate) fn fresh_room_missing_entrants(
    last: Option<&swofty_core::profile::conflicts::Report>,
    since: f64,
) -> Option<String> {
    room_missing_entrants(last.filter(|r| r.built_at >= since)?)
}

pub(crate) fn left_out_db_title() -> &'static str {
    tr("Part of a mod is left out")
}

/// What to say about the imported mods whose database changes the build in `last` left out.
pub(crate) fn left_out_db_text(last: &swofty_core::profile::conflicts::Report) -> Option<String> {
    let names: Vec<String> = last.left_out_db.iter().map(|l| l.name.clone()).collect();
    (!names.is_empty()).then(|| {
        trf!(
            "{mods}: the changes to the game's database would close F1 25 before the main menu, because driver \
             line-ups lose their drivers. They are left out, and the mod's other files still work. To stop this \
             message, turn the mod off on the Addons page.",
            mods = names.join(", ")
        )
    })
}

pub(crate) fn missing_engines_title() -> &'static str {
    tr("A car is missing something it needs")
}

const MISSING_ENGINE_LINES: usize = 5;

fn missing_car_data_line(m: &swofty_core::profile::conflicts::MissingEngine) -> String {
    let mut line = match (&m.car_name, &m.addon) {
        (Some(car), Some(addon)) => trf!(
            "{car} ({addon}) needs car data that is missing.",
            car = car,
            addon = addon
        ),
        (Some(car), None) => trf!("{car} needs car data that is missing.", car = car),
        (None, Some(addon)) => trf!(
            "A car from {addon} needs car data that is missing.",
            addon = addon
        ),
        (None, None) => tr("A car needs car data that is missing.").to_owned(),
    };
    if let Some(provider) = m.provider.as_ref().filter(|_| !m.provider_on) {
        line.push(' ');
        line.push_str(&trf!("Turn on {name} to get it back.", name = provider));
    }
    line
}

fn missing_engine_line(m: &swofty_core::profile::conflicts::MissingEngine) -> String {
    if m.car_data {
        return missing_car_data_line(m);
    }
    let mut line = match (&m.car_name, &m.addon, &m.engine_name) {
        (Some(car), Some(addon), Some(engine)) => trf!(
            "{car} ({addon}) needs the {engine} engine, which is missing.",
            car = car,
            addon = addon,
            engine = engine
        ),
        (Some(car), None, Some(engine)) => trf!(
            "{car} needs the {engine} engine, which is missing.",
            car = car,
            engine = engine
        ),
        (None, Some(addon), Some(engine)) => trf!(
            "A car from {addon} needs the {engine} engine, which is missing.",
            addon = addon,
            engine = engine
        ),
        (None, None, Some(engine)) => {
            trf!(
                "A car needs the {engine} engine, which is missing.",
                engine = engine
            )
        }
        (Some(car), Some(addon), None) => trf!(
            "{car} ({addon}) needs an engine that is missing.",
            car = car,
            addon = addon
        ),
        (Some(car), None, None) => trf!("{car} needs an engine that is missing.", car = car),
        (None, Some(addon), None) => trf!(
            "A car from {addon} needs an engine that is missing.",
            addon = addon
        ),
        (None, None, None) => tr("A car needs an engine that is missing.").to_owned(),
    };
    let turn_on = m
        .provider
        .as_ref()
        .map(|provider| match (m.provider_on, &m.engine_name) {
            (false, _) => trf!("Turn on {name} to get it back.", name = provider),
            (true, Some(engine)) => trf!(
                "Turn on {engine} in {addon}'s settings.",
                engine = engine,
                addon = provider
            ),
            (true, None) => trf!("Turn the engine on in {addon}'s settings.", addon = provider),
        });
    if let Some(turn_on) = turn_on {
        line.push(' ');
        line.push_str(&turn_on);
    }
    line
}

/// Which cars of the build in `last` name a missing engine, and what gets it back. Cars that read the same, such as
/// one car of each season, are one line.
pub(crate) fn missing_engines_text(last: &swofty_core::profile::conflicts::Report) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    let (mut engines, mut car_data) = (0usize, false);
    for m in &last.missing_engines {
        let line = missing_engine_line(m);
        if !lines.contains(&line) {
            lines.push(line);
            match m.car_data {
                true => car_data = true,
                false => engines += 1,
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    let more = lines.len().saturating_sub(MISSING_ENGINE_LINES);
    lines.truncate(MISSING_ENGINE_LINES);
    if more > 0 {
        lines.push(trn(
            more,
            "{count} more car is missing something.",
            "{count} more cars are missing something.",
        ));
    }
    let until = match engines {
        0 => None,
        1 => Some(tr(
            "Until then the car runs with a standard engine, and engine upgrades in a career may be affected.",
        )),
        _ => Some(tr(
            "Until then these cars run with a standard engine, and engine upgrades in a career may be affected.",
        )),
    };
    lines.extend(until.map(str::to_owned));
    if car_data {
        lines.push(tr("F1 25 can crash on the start screen until the car data is back.").to_owned());
    }
    Some(lines.join("\n"))
}

/// [`missing_engines_text`] the first time the profile's build has this set of missing engines.
fn told_once(store: &Store, profile: &str, last: &swofty_core::profile::conflicts::Report) -> Option<String> {
    swofty_core::profile::conflicts::tell_missing_engines(store, profile, &last.missing_engines)
        .then(|| missing_engines_text(last))
        .flatten()
}

/// The warning of the profile's last build, while the profile turns on the same addons in the same order.
fn missing_engines_note(
    store: &Store,
    last: Option<&swofty_core::profile::conflicts::Report>,
    profile: &swofty_core::profile::Profile,
) -> Option<Note> {
    let text = told_once(store, &profile.name, last.filter(|r| r.is_current(profile))?)?;
    Some(Note::warning(missing_engines_title(), text))
}

/// The warning of a build made at or after `since`, unless the player was already told of these engines.
pub(crate) fn fresh_missing_engines(
    store: &Store,
    profile: &str,
    last: Option<&swofty_core::profile::conflicts::Report>,
    since: f64,
) -> Option<String> {
    told_once(store, profile, last.filter(|r| r.built_at >= since)?)
}

pub(crate) fn stock_cars_title() -> &'static str {
    tr("Some teams may drive a standard car")
}

const STOCK_CAR_LINES: usize = 5;
const STOCK_CAR_TEAMS: usize = 5;

/// One sentence per add-on whose teams may drive a standard car for want of a car package id, the lists cut short.
pub(crate) fn stock_cars_text(cars: &[(String, Vec<String>)]) -> Option<String> {
    let mut lines: Vec<String> = cars
        .iter()
        .take(STOCK_CAR_LINES)
        .map(|(addon, teams)| {
            let mut names = teams[..teams.len().min(STOCK_CAR_TEAMS)].join(", ");
            if teams.len() > STOCK_CAR_TEAMS {
                names = format!("{names} +{}", teams.len() - STOCK_CAR_TEAMS);
            }
            let line = trn(
                teams.len(),
                "{addon}: {teams} may drive a standard car because the game has no free car slot; turn off a season \
                 you don't need right now to get its own car back.",
                "{addon}: {teams} may drive a standard car because the game has no free car slot; turn off a season \
                 you don't need right now to get their own cars back.",
            );
            swofty_i18n::fill(&line, &[("addon", addon.clone()), ("teams", names)])
        })
        .collect();
    if cars.len() > STOCK_CAR_LINES {
        lines.push(format!("+{}", cars.len() - STOCK_CAR_LINES));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What the last session's report says is newly on a standard car, for the profile just started, and the record of
/// it in the settings, so the same teams are not named at every Play.
pub(crate) fn stock_cars_note(store: &Store, profile: &str, game: &std::path::Path) -> Option<String> {
    let report = swofty_core::stdlib::reports::Conflicts::read(&store.root, Some(game))?;
    let named = swofty_core::stdlib::reports::stock_cars_of_build(&report, game)?;
    let order: Vec<String> = store
        .profile(profile)
        .ok()?
        .enabled()
        .map(str::to_owned)
        .collect();
    let mut config = store.config();
    let mut told = config.stock_cars_told.get(profile).cloned().unwrap_or_default();
    let before = told.clone();
    let mut cars = swofty_core::stdlib::reports::stock_car_news(named, &order, &mut told);
    if told == before {
        return None;
    }
    match told.is_empty() {
        true => config.stock_cars_told.remove(profile),
        false => config.stock_cars_told.insert(profile.to_owned(), told),
    };
    if let Err(e) = store.save_config(&config) {
        crate::app::app_log::action("save settings").failed(&e);
    }
    let addons = store.addons().unwrap_or_default();
    for (id, _) in &mut cars {
        if let Some(m) = addons.get(id) {
            id.clone_from(&m.name);
        }
    }
    stock_cars_text(&cars)
}

/// [`left_out_db_text`] of the profile's last build, while the profile turns on the same addons in the same order.
pub(crate) fn left_out_db_note(
    last: Option<&swofty_core::profile::conflicts::Report>,
    profile: &swofty_core::profile::Profile,
) -> Option<Note> {
    let text = left_out_db_text(last.filter(|r| r.is_current(profile))?)?;
    Some(Note::warning(left_out_db_title(), text))
}

/// [`left_out_db_text`] of a build made at or after `since`.
pub(crate) fn fresh_left_out_db(
    last: Option<&swofty_core::profile::conflicts::Report>,
    since: f64,
) -> Option<String> {
    left_out_db_text(last.filter(|r| r.built_at >= since)?)
}

/// The HUD customisation warning of a build made at or after `since`.
pub(crate) fn fresh_hud_editor(
    last: Option<swofty_core::profile::conflicts::Report>,
    since: f64,
) -> Option<String> {
    last.filter(|r| r.built_at >= since)?.hud_editor
}

/// What stops Play when the build would fail on a car archive. A damaged backup sends the player through
/// the setup again, which backs the originals up anew.
fn car_archive_stop(store: &Store, game: &std::path::Path, build_id: Option<u64>) -> Option<String> {
    let identity =
        swofty_core::game_folder::baseline::Identity::detect_cached(&store.root, game, build_id).ok()?;
    let game = swofty_core::install::Game {
        dir: game.to_path_buf(),
        user_reg: None,
        identity,
    };
    let bad = swofty_core::build::bad_car_archives(&store.root, &game);
    let backups: Vec<String> = bad.iter().filter(|b| b.backup).map(|b| b.rel.clone()).collect();
    if !backups.is_empty() {
        swofty_core::game_folder::setup::redo(&store.root).ok();
        return Some(swofty_core::game_folder::setup::backups_damaged(
            &backups,
            "not starting with ERPK",
        ));
    }
    let first = bad.first()?;
    Some(trf!(
        "{file} in the game folder is damaged. Verify the game files in Steam, or repair F1 25 in the EA app, then press Play. If it isn't one of the game's own files, delete it.",
        file = first.rel
    ))
}

fn damage_line(damage: &Damage) -> String {
    let path = &damage.path;
    match damage.problem {
        Problem::Missing => trf!("{path} is missing", path = path),
        Problem::ProgramMissing => trf!(
            "its program {path} is missing, most likely removed by an antivirus",
            path = path
        ),
        Problem::Empty => trf!("{path} is empty", path = path),
        Problem::Size { listed, found } => trf!(
            "{path} is {found} bytes; the install wrote {listed}",
            path = path,
            found = found,
            listed = listed
        ),
        Problem::Zeros => trf!("{path} holds only zeros", path = path),
        Problem::Blank => trf!("{path} holds only blanks", path = path),
        Problem::Head => trf!(
            "{path} does not start with the bytes the install wrote",
            path = path
        ),
        Problem::Magic { expected } => trf!(
            "{path} does not start with {expected}",
            path = path,
            expected = expected
        ),
        Problem::Content => trf!("{path} differs from the file the install wrote", path = path),
    }
}

/// The first files of an addon that stop Play.
pub(crate) fn damaged_files(damaged: &Damaged) -> String {
    const SHOWN: usize = 3;
    let lines: Vec<String> = damaged.stopping().map(damage_line).collect();
    let files = lines[..lines.len().min(SHOWN)].join(", ");
    match lines.len().saturating_sub(SHOWN) {
        0 => files,
        more => trf!("{files} and {count} more", files = files, count = more),
    }
}

/// What stops Play when the build would fail on a damaged addon or leave out its database rows.
pub(crate) fn damaged_stop(damaged: &[Damaged]) -> Option<String> {
    let stopping: Vec<&Damaged> = damaged.iter().filter(|d| d.stops_play()).collect();
    match stopping.as_slice() {
        [] => None,
        [one] if one.program_missing().is_some() => Some(trf!(
            "{name} can't add its data to the game: {files}. Restore the file from the antivirus's quarantine and allow the folder {folder}, or turn {name} off, then press Play.",
            name = one.name,
            files = damaged_files(one),
            folder = one.dir.display()
        )),
        [one] => Some(trf!(
            "{name} is damaged: {files}. Reinstall it or turn it off, then press Play.",
            name = one.name,
            files = damaged_files(one)
        )),
        many => {
            let names = many
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Some(match many.iter().any(|d| d.program_missing().is_some()) {
                true => trf!(
                    "{names} have missing or damaged files. The message for each one says how to fix it. You can also turn them off, then press Play.",
                    names = names
                ),
                false => trf!(
                    "{names} are damaged. Reinstall them or turn them off, then press Play.",
                    names = names
                ),
            })
        }
    }
}

/// A track two addons add stops Play, as the build would fail on it, and so does a career's track the game has no
/// room for.
fn track_stop(checked: Verdict, stop: Option<String>) -> Verdict {
    match (checked, stop) {
        (Verdict::Go, Some(stop)) => Verdict::Stop(stop),
        (checked, _) => checked,
    }
}

/// The rounds to come of the careers a start of `profile` loads whose tracks won't be in the game, without the ones
/// the player already chose Play anyway for, and a line for the log. A career that doesn't read, and a track only the
/// build or the game can tell about, are in the line and never asked about.
fn missing_career_tracks(
    store: &Store,
    game: &std::path::Path,
    build_id: Option<u64>,
    profile: &swofty_core::profile::Profile,
    std16: &std::collections::BTreeMap<String, swofty_core::stdlib::deps::Std>,
    steam_saves_once: bool,
    any_room: bool,
) -> (Vec<MissingRound>, Option<String>) {
    let identity =
        match swofty_core::game_folder::baseline::Identity::detect_cached(&store.root, game, build_id) {
            Ok(identity) => identity,
            Err(e) => {
                let mut line = String::new();
                let _ = write!(
                    line,
                    "[play] career tracks: not checked, the game's version could not be read ({e})"
                );
                return (Vec::new(), Some(line));
            }
        };
    let game = swofty_core::install::Game {
        dir: game.to_path_buf(),
        user_reg: None,
        identity,
    };
    let launcher_saves = profile.launcher_saves && !steam_saves_once;
    let saved = swofty_core::stdlib::careers::list_save(&store.root, &profile.name, launcher_saves, &game);
    let found = match swofty_core::build::career_tracks(store, &profile.name, &game, std16, &saved, any_room)
    {
        Ok(found) => found,
        Err(e) => {
            let mut line = String::new();
            let _ = write!(line, "[play] career tracks: not checked ({e})");
            return (Vec::new(), Some(line));
        }
    };
    let accepted = store.config().career_tracks_accepted;
    let (line, asked) = career_tracks_line(&saved, &found, &accepted);
    (asked, line)
}

/// The missing rounds in `found` the player hasn't answered for, and the log line of the check. No line when every
/// career read and every track is in the game.
fn career_tracks_line(
    saved: &swofty_core::stdlib::careers::ListSave,
    found: &swofty_core::build::CareerTracks,
    accepted: &std::collections::BTreeMap<String, BTreeSet<String>>,
) -> (Option<String>, Vec<MissingRound>) {
    let asked = unanswered(&found.missing, accepted);
    let mut parts = String::new();
    for r in &found.missing {
        let track = r.track.as_deref().unwrap_or("a track of no known addon");
        let _ = write!(
            parts,
            "; {} round {}: {track} (id {}, {:?})",
            r.mode, r.round, r.id, r.why
        );
    }
    if !parts.is_empty() {
        parts.push_str(match asked.is_empty() {
            true => "; Play anyway was chosen for them before",
            false => "; Play asks",
        });
    }
    if !found.unsure.is_empty() {
        let ids: Vec<String> = found.unsure.iter().map(i64::to_string).collect();
        let _ = write!(parts, "; ids only the game can tell about: {}", ids.join(", "));
    }
    if !saved.unread.is_empty() {
        let _ = write!(parts, "; careers that don't read: {}", saved.unread.join(", "));
    }
    let others = saved
        .careers
        .len()
        .saturating_sub(saved.rounds.len() + saved.unread.len());
    if others > 0 && !parts.is_empty() {
        let _ = write!(parts, "; {others} career(s) the save holds no calendar of");
    }
    let line = parts
        .strip_prefix("; ")
        .map(|parts| ["[play] career tracks: ", parts].concat());
    (line, asked)
}

/// The rounds of `missing` in the careers with a missing track that `accepted` doesn't hold.
fn unanswered(
    missing: &[MissingRound],
    accepted: &std::collections::BTreeMap<String, BTreeSet<String>>,
) -> Vec<MissingRound> {
    let known = |r: &MissingRound| accepted.get(&r.key).is_some_and(|a| r.answered(a));
    let open: BTreeSet<&str> = missing
        .iter()
        .filter(|r| !known(r))
        .map(|r| r.key.as_str())
        .collect();
    missing
        .iter()
        .filter(|r| open.contains(r.key.as_str()))
        .cloned()
        .collect()
}

/// A line of the question about careers whose tracks are missing: the career, the round, the track and why it's gone.
pub(crate) fn career_track_line(r: &MissingRound) -> String {
    let career = match r.career.is_empty() {
        true => swofty_core::saves::vault::careers::mode_label(Some(&r.mode)),
        false => format!(
            "{} ({})",
            swofty_core::saves::vault::careers::mode_label(Some(&r.mode)),
            r.career
        ),
    };
    let track = match &r.track {
        Some(track) => track.clone(),
        None => trf!("a track Swofty doesn't know (number {id})", id = r.id),
    };
    let why = match &r.why {
        Why::Off => tr("its addon is off").to_owned(),
        Why::NotInstalled => tr("its addon isn't installed").to_owned(),
        Why::OtherCopy(addon) if r.current => trf!(
            "the career was made with another copy of this track. The career is at this weekend, so Career Editor can't change \
             it: if you load it like this, it is raced at Melbourne, not at the one from {addon}, and saving keeps that",
            addon = addon
        ),
        Why::OtherCopy(addon) => trf!(
            "the career was made with another copy of this track; with the career loaded, choose the one from {addon} with Replace track in Career Editor before that round",
            addon = addon
        ),
        Why::NoRoom => tr("the game has no room for it").to_owned(),
        Why::NotAdded => tr("its addon can't add it").to_owned(),
        Why::Moved if r.current => tr(
            "its number on this PC has changed. The career is at this weekend, so Career Editor can't change it: if you load it \
             like this, it is raced at Melbourne, and saving keeps that",
        )
        .to_owned(),
        Why::Moved => tr(
            "its number on this PC has changed; with the career loaded, choose it again with Replace track in Career Editor before that round",
        )
        .to_owned(),
        Why::Unknown if r.current => tr(
            "no addon on this PC has it: the career was probably started on another PC, or its track addon is gone. The career is \
             at this weekend, so Career Editor can't change it: if you load it like this, it is raced at Melbourne, and saving \
             keeps that",
        )
        .to_owned(),
        Why::Unknown => tr(
            "no addon on this PC has it: the career was probably started on another PC, or its track addon is gone. Unless you \
             load the career and choose a track with Replace track in Career Editor before that round, it is raced at Melbourne, \
             and the save keeps that",
        )
        .to_owned(),
    };
    trf!(
        "{career}, round {round}: {track}, {why}",
        career = career,
        round = r.round,
        track = track,
        why = why
    )
}

fn track_limit_note(
    store: &Store,
    game: &std::path::Path,
    build_id: Option<u64>,
    profile: &swofty_core::profile::Profile,
    std16: &std::collections::BTreeMap<String, swofty_core::stdlib::deps::Std>,
    any_room: bool,
) -> (Option<Note>, Option<String>, Option<String>) {
    if profile.is_vanilla() {
        return (None, None, None);
    }
    let started = Instant::now();
    let identity =
        match swofty_core::game_folder::baseline::Identity::detect_cached(&store.root, game, build_id) {
            Ok(identity) => identity,
            Err(e) => {
                let mut line = String::new();
                let _ = write!(
                    line,
                    "[play] track limit: the game's version could not be read ({e}), so no check ran ({} ms)",
                    started.elapsed().as_millis()
                );
                return (None, Some(line), None);
            }
        };
    let identified = started.elapsed();
    let game = swofty_core::install::Game {
        dir: game.to_path_buf(),
        user_reg: None,
        identity,
    };
    let checked = Instant::now();
    let check = swofty_core::build::track_limit(store, &profile.name, &game, std16, any_room);
    let checking = checked.elapsed();
    let check = match check {
        Ok(check) => check,
        Err(e) => {
            let mut line = String::new();
            let _ = write!(
                line,
                "[play] track limit: the check failed after {} ms (identity {} ms, check {} ms): {e}",
                started.elapsed().as_millis(),
                identified.as_millis(),
                checking.as_millis()
            );
            let twice = matches!(e, swofty_core::Error::TrackTwice(_)).then(|| e.to_string());
            return (None, Some(line), twice);
        }
    };
    let recorded = Instant::now();
    swofty_core::tracks::record_track_limit(&store.root, &profile.name, check.limit.as_ref()).ok();
    let parts = LimitTimes {
        total: started.elapsed(),
        identity: identified,
        record: recorded.elapsed(),
    };
    let line = limit_line(&check, &parts);
    match check.limit.as_ref().and_then(career_limit_stop) {
        Some(stop) => (None, Some(line), Some(stop)),
        None => (check.limit.as_ref().map(limit_note), Some(line), None),
    }
}

pub(crate) struct LimitTimes {
    pub total: Duration,
    pub identity: Duration,
    pub record: Duration,
}

struct Tracks(usize);

impl std::fmt::Display for Tracks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            1 => write!(f, "1 track"),
            n => write!(f, "{n} tracks"),
        }
    }
}

struct LeftOut(usize);

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => write!(f, "none left out"),
            n => write!(f, "{} left out", Tracks(n)),
        }
    }
}

pub(crate) fn limit_line(check: &swofty_core::build::TrackLimitCheck, t: &LimitTimes) -> String {
    use swofty_core::tracks::FILL_FROM;
    let room = check.room.places();
    let added = Tracks(check.added);
    let identity = t.identity.as_millis();
    let counting = check.counting.as_millis();
    let record = t.record.as_millis();
    let mut line = String::new();
    if !check.fitted {
        let _ = write!(
            line,
            "[play] track limit: the on addons add {added}, under the {FILL_FROM} that can fill the game's track lists \
             ({room} tracks), so nothing was fitted ({} ms: identity {identity} ms, counting {counting} ms, \
             record {record} ms)",
            t.total.as_millis(),
        );
        return line;
    }
    let left_out = LeftOut(check.limit.as_ref().map_or(0, |l| l.names.len()));
    let _ = write!(
        line,
        "[play] track limit: the on addons add {added}, at least the {FILL_FROM} that can fill the game's track lists \
         ({room} tracks), so the check fitted their tracks to the lists: {} ms (identity {identity} ms, \
         counting {counting} ms, fitting {} ms, record {record} ms); {left_out}",
        t.total.as_millis(),
        check.fitting.as_millis(),
    );
    if let Some(l) = check.limit.as_ref().filter(|l| !l.calendar.is_empty()) {
        let _ = write!(line, ", put on the career's calendar: {}", l.calendar.join(", "));
    }
    line
}

fn some_of(names: &[String]) -> String {
    const SHOWN: usize = 4;
    match names.len().saturating_sub(SHOWN) {
        0 => names.join(", "),
        more => trf!(
            "{shown} and {more} more",
            shown = names[..SHOWN].join(", "),
            more = more
        ),
    }
}

/// [`limit_text`] for a career, whose addons no player can turn off: what is left out, and which of it is on its
/// calendar.
pub(crate) fn career_limit_text(room: usize, names: &[String], calendar: &[String]) -> String {
    let mut text = fill(
        &trn(
            names.len(),
            "The game holds {room} tracks, so {count} track of this career is left out: {list}.",
            "The game holds {room} tracks, so {count} tracks of this career are left out: {list}.",
        ),
        &[("room", room.to_string()), ("list", some_of(names))],
    );
    if !calendar.is_empty() {
        text.push(' ');
        text.push_str(&fill(
            &trn(
                calendar.len(),
                "{list} was put on its calendar. If a later round still races there, the player who started the career should choose another track for it in Edit career.",
                "{list} were put on its calendar. If later rounds still race there, the player who started the career should choose other tracks for them in Edit career.",
            ),
            &[("list", calendar.join(", "))],
        ));
    }
    text
}

/// What stops Play on a career that races more added tracks than the game holds: the game reads the missing track's
/// record as it loads the career and closes. A waiting change stops it too, since the game would put its rounds into
/// the save.
pub(crate) fn career_limit_stop(limit: &swofty_core::tracks::TrackLimit) -> Option<String> {
    if !limit.career {
        return None;
    }
    if limit.racing.is_empty() {
        return (!limit.waiting.is_empty()).then(|| {
            trf!(
                "The game holds {room} tracks, and these tracks of a change to the career's calendar that is still waiting don't fit: {list}. Close the room. The player who started the career then drops the waiting changes in Edit career. The saved career is unchanged.",
                room = limit.room,
                list = some_of(&limit.waiting)
            )
        });
    }
    Some(trf!(
        "The game holds {room} tracks, and these tracks on the career's calendar don't fit: {list}. The game would crash while loading the career, so it wasn't started. The saved career is unchanged. Please use Send logs so we can help.",
        room = limit.room,
        list = some_of(&limit.racing)
    ))
}

pub(crate) fn limit_text(room: usize, names: &[String]) -> String {
    let list = some_of(names);
    fill(
        &trn(
            names.len(),
            "The game holds {room} tracks, so {count} track is left out of this build: {list}. Turn some track addons off to play it.",
            "The game holds {room} tracks, so {count} tracks are left out of this build: {list}. Turn some track addons off to play them.",
        ),
        &[("room", room.to_string()), ("list", list)],
    )
}

fn kept_to_64_text(why: swofty_core::tracks::KeptTo64) -> String {
    use swofty_core::tracks::KeptTo64;
    match why {
        KeptTo64::Room => tr("Rooms and co-op careers hold 64 tracks, so that every player has the same ones."),
        KeptTo64::Failed => tr(
            "The part of Swofty that makes room for more did not start the last time the game ran. Once a start has it working, the next Play holds more again.",
        ),
    }
    .to_string()
}

pub(crate) fn limit_note(limit: &swofty_core::tracks::TrackLimit) -> Note {
    let text = match limit.career {
        true => career_limit_text(limit.room, &limit.names, &limit.calendar),
        false => limit_text(limit.room, &limit.names),
    };
    let text = match limit.kept_to_64 {
        Some(why) => format!("{text} {}", kept_to_64_text(why)),
        None => text,
    };
    Note::warning(tr("Too many tracks"), text)
}

fn lonely(
    store: &Store,
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    catalog: &[swofty_core::catalog::Addon],
) -> Vec<Note> {
    let mut notes = Vec::new();
    for (base, family) in swofty_core::profile::resolver::lonely_bases(profile, installed, catalog) {
        if installed
            .values()
            .any(|m| m.name == base && store.is_builtin(&m.id))
        {
            continue;
        }
        notes.push(lonely_note(&base, &family));
    }
    notes
}

/// The notice for careers in the profile's save whose driver wears a look from an addon that is off or not
/// installed: the game crashes when it shows that driver.
fn look_note(
    store: &Store,
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    catalog: &[swofty_core::catalog::Addon],
) -> Option<Note> {
    use swofty_core::stdlib::careers;
    let order = swofty_core::profile::resolver::resolve(profile, installed)
        .ok()?
        .order;
    let mut list = careers::read(&careers::data_path(&store.root));
    list.retain(|c| !careers::missing_looks(c, &order, installed).is_empty());
    let mut addons = BTreeSet::new();
    let mut names = BTreeSet::new();
    for c in careers::in_save_of(&list, &store.root, &profile.name) {
        for id in careers::missing_looks(c, &order, installed) {
            let known = installed.get(id).map(|m| m.name.clone());
            let listed = || catalog.iter().find(|a| a.id == id).map(|a| a.name.clone());
            addons.insert(known.or_else(listed).unwrap_or_else(|| id.to_owned()));
        }
        names.insert(match c.label.is_empty() {
            true => c.career.clone(),
            false => c.label.clone(),
        });
    }
    (!addons.is_empty()).then(|| Note::warning(tr("Careers that need addons"), look_text(&names, &addons)))
}

fn look_text(careers: &BTreeSet<String>, addons: &BTreeSet<String>) -> String {
    trf!(
        "Your driver in {careers} wears a look from {addons}, which is off or not installed. F1 25 may crash when you open that career. Install it again or turn it on, then press Play again.",
        careers = launch::some_of(careers),
        addons = launch::some_of(addons)
    )
}

/// The notice for careers in the profile's save with drivers on the grid from addons that are off or not installed.
/// One for all of them.
fn grid_note(
    store: &Store,
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    catalog: &[swofty_core::catalog::Addon],
) -> Option<Note> {
    use swofty_core::stdlib::careers;
    let order = swofty_core::profile::resolver::resolve(profile, installed)
        .ok()?
        .order;
    let mut list = careers::read(&careers::data_path(&store.root));
    list.retain(|c| !careers::missing_grid(c, &order, installed).is_empty());
    let mut addons = BTreeSet::new();
    let mut names = BTreeSet::new();
    for c in careers::in_save_of(&list, &store.root, &profile.name) {
        for id in careers::missing_grid(c, &order, installed) {
            let known = installed.get(id).map(|m| m.name.clone());
            let listed = || catalog.iter().find(|a| a.id == id).map(|a| a.name.clone());
            addons.insert(known.or_else(listed).unwrap_or_else(|| id.to_owned()));
        }
        names.insert(match c.label.is_empty() {
            true => c.career.clone(),
            false => c.label.clone(),
        });
    }
    (!addons.is_empty()).then(|| Note::warning(tr("Careers that need addons"), grid_text(&names, &addons)))
}

fn grid_text(careers: &BTreeSet<String>, addons: &BTreeSet<String>) -> String {
    let names: Vec<String> = careers.iter().cloned().collect();
    trf!(
        "Drivers on the grid of {careers} come from addons that are off or not installed: {addons}. Install them or turn them on, then press Play again. Without them, F1 25 may show those drivers wrongly or crash in that career.",
        careers = some_of(&names),
        addons = addons.iter().cloned().collect::<Vec<_>>().join(", ")
    )
}

/// The notice for addons that are on whose installed version was withdrawn from the Addon Browser.
fn withdrawn_note(labels: &[String]) -> Note {
    let list = labels.join(", ");
    match labels {
        [one] => Note::warning(
            &trf!("{addon} was withdrawn", addon = one),
            trf!(
                "{addon} was withdrawn from Discover. Turn it off on the Addons page.",
                addon = one
            ),
        ),
        _ => Note::warning(
            tr("Withdrawn addons are on"),
            trf!(
                "{addons} were withdrawn from Discover. Turn them off on the Addons page.",
                addons = list
            ),
        ),
    }
}

/// The warning and log lines for the incomplete textures `find` gives of `profile`'s addons.
fn short_textures(
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    find: impl FnOnce(&dyn swofty_core::games::Build, &[String]) -> Vec<swofty_core::games::ShortTexture>,
) -> (Option<Note>, Vec<String>) {
    let enabled: Vec<String> = profile.enabled().map(str::to_owned).collect();
    let short = swofty_core::games::def(swofty_core::game::GameId::F1_25)
        .build
        .map(|build| find(build, &enabled))
        .unwrap_or_default();
    let mut places = Vec::new();
    let mut lines = Vec::new();
    for s in &short {
        let name = installed.get(&s.addon).map_or(&s.addon, |m| &m.name);
        let place = format!("{name}: {}", s.place());
        let mut line = String::new();
        match s.fault {
            TextureFault::Short => {
                let _ = write!(line, "[play] incomplete texture: {place}");
                places.push(place);
            }
            TextureFault::StaleStream => {
                let _ = write!(line, "[play] texture with an old stream descriptor: {place}");
            }
        }
        lines.push(line);
    }
    ((!places.is_empty()).then(|| short_texture_note(&places)), lines)
}

/// Reads the profile's archives that no Play has read yet, and gives the warning only when that found more than
/// [`run`] already showed. Takes minutes on a hard drive at first, so it runs beside the game's start.
pub(crate) fn late_textures(store: &Store, profile: &str) -> (Vec<Note>, Vec<String>) {
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = BUSY.try_lock() else {
        return Default::default();
    };
    let (Ok(p), Ok(installed)) = (store.profile(profile), store.addons()) else {
        return Default::default();
    };
    if p.is_vanilla() {
        return Default::default();
    }
    let shown = known_car_bindings(store, &p);
    let mut warn = false;
    let (note, lines) = short_textures(&p, &installed, |build, enabled| {
        let known = build.known_short_textures(store, profile, enabled);
        let all = build.short_textures(store, profile, enabled);
        warn = all
            .iter()
            .any(|s| s.fault == TextureFault::Short && !known.contains(s));
        if all == known { Vec::new() } else { all }
    });
    let mut notes: Vec<Note> = note.filter(|_| warn).into_iter().collect();
    let mut lines = lines;
    let found: Vec<CarBindings> = known_car_bindings(store, &p)
        .into_iter()
        .filter(|b| !shown.contains(b))
        .collect();
    let (warned, said) = car_bindings(&installed, &found);
    notes.extend(warned);
    lines.extend(said);
    (notes, lines)
}

fn known_car_bindings(store: &Store, profile: &swofty_core::profile::Profile) -> Vec<CarBindings> {
    let enabled: Vec<String> = profile.enabled().map(str::to_owned).collect();
    swofty_core::games::def(swofty_core::game::GameId::F1_25)
        .build
        .map(|build| build.known_car_bindings(store, &enabled))
        .unwrap_or_default()
}

/// The warnings and log lines about addons' car body bindings.
fn car_bindings(
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    found: &[CarBindings],
) -> (Vec<Note>, Vec<String>) {
    let mut notes = Vec::new();
    let mut lines = Vec::new();
    for b in found {
        let name = installed.get(&b.addon).map_or(&b.addon, |m| &m.name);
        if b.unread > 0 {
            let mut line = String::new();
            let _ = write!(
                line,
                "[play] car body bindings not readable: {name}: {}",
                b.unread
            );
            lines.push(line);
        }
        if b.cars.is_empty() {
            continue;
        }
        let mut line = String::new();
        let _ = write!(
            line,
            "[play] no body slot: {name}: {} (another add-on may already replace it)",
            b.cars.join(", ")
        );
        lines.push(line);
        notes.push(unbodied_note(name, &b.cars));
    }
    (notes, lines)
}

/// A car's folder as a name: `force_india` is Force India.
fn car_name(folder: &str) -> String {
    let words = folder
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| match word.to_ascii_lowercase().as_str() {
            "mclaren" => "McLaren".to_owned(),
            "redbull" => "Red Bull".to_owned(),
            "racingbulls" => "Racing Bulls".to_owned(),
            "astonmartin" => "Aston Martin".to_owned(),
            "alphatauri" => "AlphaTauri".to_owned(),
            "larrouss" => "Larrousse".to_owned(),
            "myteam" => "My Team".to_owned(),
            "fom" | "gm" | "rb" => word.to_ascii_uppercase(),
            _ => {
                let mut letters = word.chars();
                letters
                    .next()
                    .map(|first| first.to_uppercase().chain(letters).collect())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>();
    words.join(" ")
}

fn unbodied_note(name: &str, cars: &[String]) -> Note {
    let cars: Vec<String> = cars.iter().map(|folder| car_name(folder)).collect();
    let body = match cars.as_slice() {
        [car] => trf!(
            "{name}: the {car} car is missing part of its body material. The game can get stuck on the start screen because of it. If that happens, turn this add-on off.",
            name = name,
            car = car
        ),
        _ => trf!(
            "{name}: these cars are missing part of their body material: {cars}. The game can get stuck on the start screen because of it. If that happens, turn this add-on off.",
            name = name,
            cars = cars.join(", ")
        ),
    };
    Note::warning(tr("An add-on car is incomplete"), body)
}

fn short_texture_note(places: &[String]) -> Note {
    let shown = places.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
    let shown = match places.len().saturating_sub(3) {
        0 => shown,
        more => format!("{shown}; +{more}"),
    };
    Note::warning(
        tr("An add-on texture is incomplete"),
        trf!(
            "{textures}. F1 25 can crash, or its graphics can fail, when it loads an incomplete texture. Update the add-on or turn it off, and tell its author.",
            textures = shown
        ),
    )
}

fn sound_bundle_note(files: &[String]) -> Note {
    Note::warning(
        tr("A game sound file is damaged"),
        trf!(
            "Damaged in the game folder (audio/2025/bundles): {files}. F1 25 crashes when it loads a car that uses such a sound file. Verify the game files in Steam, or repair F1 25 in the EA app.",
            files = files.join(", ")
        ),
    )
}

fn lonely_note(base: &str, family: &[String]) -> Note {
    let shown = family.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    let more = family.len().saturating_sub(4);
    let body = if more > 0 {
        trf!(
            "{base} is on, but none of its addons are, so it adds nothing to pick on its own. Install at least one in Discover, such as {shown} and {more} more, and turn it on.",
            base = base,
            shown = shown,
            more = more
        )
    } else {
        trf!(
            "{base} is on, but none of its addons are, so it adds nothing to pick on its own. Install at least one in Discover, such as {shown}, and turn it on.",
            base = base,
            shown = shown
        )
    };
    Note::warning(&trf!("{base} needs one of its addons", base = base), body)
}

fn registry(
    store: &Store,
    game: &std::path::Path,
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    all: &std::collections::BTreeMap<String, swofty_core::stdlib::deps::Std>,
    notes: &mut Vec<Note>,
    timings: &mut Timings,
) -> Verdict {
    use swofty_core::stdlib::{careers, deps};
    if profile.is_vanilla() {
        let found = timings.time("careers", || {
            careers::sync(&store.root, Some(game), None).unwrap_or_default()
        });
        let using = found.iter().filter(|c| c.uses_addons()).count();
        notes.extend(vanilla_note(using));
        return Verdict::Go;
    }
    let plan = match timings.time("resolve", || {
        swofty_core::profile::resolver::resolve(profile, installed)
    }) {
        Ok(plan) => plan,
        Err(swofty_core::Error::AddonConflict { addon, other }) => {
            let list = careers::read(&careers::data_path(&store.root));
            let needed = conflict_careers(&list, profile, installed, [&addon, &other]);
            return Verdict::Stop(conflict_stop(&addon, &other) + &needed);
        }
        Err(_) => return Verdict::Go,
    };
    let report = timings.time("deps check", || {
        let discover = swofty_core::profile::resolver::Discover::saved(&store.root);
        deps::for_order(&profile.name, &plan.order, installed, all, &discover)
    });
    let findings = report.findings.iter().map(finding_note).collect();
    assemble(findings, report.stop_text(), notes)
}

/// What stops Play when two addons that are on conflict.
fn conflict_stop(addon: &str, other: &str) -> String {
    trf!(
        "{addon} conflicts with {other}. Turn one of them off on the Addons page",
        addon = addon,
        other = other
    )
}

/// Under a conflict, a line for each of the two addons that careers need, so the one turned off is not theirs.
fn conflict_careers(
    list: &[swofty_core::stdlib::careers::Career],
    profile: &swofty_core::profile::Profile,
    installed: &std::collections::BTreeMap<String, swofty_core::manifest::AddonManifest>,
    named: [&str; 2],
) -> String {
    let mut out = String::new();
    for label in named {
        let Some(id) = profile.enabled().find(|id| {
            installed
                .get(*id)
                .is_some_and(|m| label == m.name || label == format!("{} ({id})", m.name))
        }) else {
            continue;
        };
        let needing = swofty_core::stdlib::careers::needing(list, id);
        if needing.is_empty() {
            continue;
        }
        let mut names: Vec<&str> = needing
            .iter()
            .take(3)
            .map(|c| {
                if c.label.is_empty() {
                    c.career.as_str()
                } else {
                    c.label.as_str()
                }
            })
            .collect();
        if needing.len() > 3 {
            names.push("…");
        }
        out.push('\n');
        out.push_str(&trf!(
            "Careers that need {addon}: {careers}",
            addon = label,
            careers = names.join("; ")
        ));
    }
    out
}

fn vanilla_note(using: usize) -> Option<Note> {
    if using == 0 {
        return None;
    }
    let text = fill(
        &trn(
            using,
            "{count} career uses addons; loading it in {profile} can lose its progress.",
            "{count} careers use addons; loading them in {profile} can lose their progress.",
        ),
        &[("profile", swofty_core::profile::VANILLA.to_string())],
    );
    Some(Note::warning(tr("Careers that need addons"), text))
}

fn finding_note(f: &swofty_core::stdlib::deps::Finding) -> Note {
    use swofty_core::stdlib::deps::Level;
    let (level, sticky) = match f.level {
        Level::Stop => (NoteLevel::Error, true),
        Level::Warn => (NoteLevel::Warning, true),
        Level::Hint => (NoteLevel::Info, false),
    };
    Note {
        level,
        title: f.headline.clone(),
        body: f.detail.join(" "),
        sticky,
    }
}

pub(crate) fn assemble(
    findings: Vec<Note>,
    dependency_stop: Option<String>,
    notes: &mut Vec<Note>,
) -> Verdict {
    notes.extend(findings);
    match dependency_stop {
        Some(stop) => Verdict::Stop(stop),
        None => Verdict::Go,
    }
}

#[derive(Debug, Default)]
pub(crate) struct Pending {
    generation: u64,
    active: Option<u64>,
}

impl Pending {
    pub(crate) fn begin(&mut self) -> Option<u64> {
        if self.active.is_some() {
            return None;
        }
        self.generation += 1;
        self.active = Some(self.generation);
        Some(self.generation)
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn finish(&mut self, generation: u64) -> bool {
        if self.active == Some(generation) {
            self.active = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.generation += 1;
        self.active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_core::profile::conflicts::Report;

    fn hud_report(order: Vec<String>, built_at: f64, hud_editor: Option<&str>) -> Report {
        Report {
            profile: "p".into(),
            built_at,
            order,
            hud_editor: hud_editor.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_program_gone_again_is_said_when_no_damage_dialog_shows() {
        let folder = Path::new("addons/teamsimplified.mods");
        let gone = ["bin/simplified-helper".to_owned()];
        let note = gone_again_note(&gone, folder, &[]).expect("a note");
        assert!(
            note.body.contains("bin/simplified-helper is missing"),
            "{}",
            note.body
        );
        assert!(note.body.contains("addons/teamsimplified.mods"), "{}", note.body);
        assert!(gone_again_note(&[], folder, &[]).is_none());
        assert!(gone_again_note(&gone, folder, &[damaged(managed::ID, true)]).is_none());
        assert!(gone_again_note(&gone, folder, &[damaged("a", true)]).is_some());
    }

    #[test]
    fn play_warns_with_the_last_builds_hud_customisation_text_while_the_load_order_holds() {
        let mut p = swofty_core::profile::Profile::new("p");
        for id in ["t.a", "t.b"] {
            p.set_enabled(id, true).unwrap();
        }
        let order: Vec<String> = p.enabled().map(str::to_owned).collect();
        let moved: Vec<String> = order.iter().rev().cloned().collect();
        let text = "A and B together make the Track Position list too big for HUD customisation";
        let last = hud_report(order.clone(), 1.0, Some(text));
        let note = hud_editor_note(Some(&last), &p).expect("a note");
        assert_eq!(
            (note.level, note.title.as_str(), note.body.as_str(), note.sticky),
            (
                NoteLevel::Warning,
                "HUD customisation closes the game",
                text,
                true
            )
        );
        assert!(hud_editor_note(Some(&hud_report(moved, 1.0, Some(text))), &p).is_none());
        assert!(hud_editor_note(Some(&hud_report(order, 1.0, None)), &p).is_none());
        assert!(hud_editor_note(None, &p).is_none());
    }

    #[test]
    fn the_question_about_missing_entrants_names_the_addon_it_knows() {
        let entrants = BTreeSet::from(["dm_208".to_owned()]);
        let named = missing_entrants_text(&BTreeSet::from(["Old Pack".to_owned()]), &entrants);
        assert!(named.contains("dm_208") && named.contains("Old Pack"), "{named}");
        let unnamed = missing_entrants_text(&BTreeSet::new(), &entrants);
        assert!(
            unnamed.contains("dm_208") && unnamed.contains("changed last"),
            "{unnamed}"
        );
    }

    #[test]
    fn a_room_start_with_missing_entrants_gets_a_notice() {
        let mut p = swofty_core::profile::Profile::new("p");
        p.set_enabled("t.a", true).unwrap();
        let order: Vec<String> = p.enabled().map(str::to_owned).collect();
        let mut last = hud_report(order, 20.0, None);
        assert!(room_missing_entrants_note(Some(&last), &p).is_none());
        last.missing_entrants = vec![swofty_core::profile::conflicts::MissingEntrants {
            addon: Some("t.a".into()),
            name: Some("Old Pack".into()),
            lists: BTreeSet::from(["f1_2026".to_owned()]),
            entrants: BTreeSet::from(["dm_208".to_owned()]),
        }];
        let note = room_missing_entrants_note(Some(&last), &p).expect("a note");
        assert!(note.sticky && note.body.contains("Old Pack"), "{note:?}");
        assert_eq!(fresh_room_missing_entrants(Some(&last), 10.0), Some(note.body));
        assert!(fresh_room_missing_entrants(Some(&last), 30.0).is_none());
        p.set_enabled("t.b", true).unwrap();
        assert!(room_missing_entrants_note(Some(&last), &p).is_none());
    }

    #[test]
    fn a_career_whose_drivers_look_is_missing_names_the_addon() {
        let text = look_text(
            &BTreeSet::from(["Alex Albon, 2021".to_owned()]),
            &BTreeSet::from(["SWOFTY 2020".to_owned()]),
        );
        assert!(text.starts_with("Your driver in Alex Albon, 2021 wears a look from SWOFTY 2020,"));
        assert!(text.ends_with("Install it again or turn it on, then press Play again."));
    }

    #[test]
    fn every_addon_of_the_grid_drivers_is_named_at_once() {
        let addons: BTreeSet<String> = (2010..2017).map(|y| format!("SWOFTY {y}")).collect();
        let text = grid_text(&BTreeSet::from(["Alex Albon, 2021".to_owned()]), &addons);
        assert!(text.starts_with("Drivers on the grid of Alex Albon, 2021 come from"));
        assert!(addons.iter().all(|a| text.contains(a.as_str())), "{text}");
    }

    #[test]
    fn a_missing_engine_is_warned_about_once() {
        use swofty_core::profile::conflicts::MissingEngine;
        let dir = std::env::temp_dir().join(format!("swofty-engine-told-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let store = Store::new(dir.clone());
        let mut p = swofty_core::profile::Profile::new("p");
        p.set_enabled("t.a", true).unwrap();
        let order: Vec<String> = p.enabled().map(str::to_owned).collect();
        let mut last = hud_report(order, 20.0, None);
        assert!(missing_engines_note(&store, Some(&last), &p).is_none());
        last.missing_engines = vec![MissingEngine {
            car: "myteam_mes_toyota".into(),
            engine: "mes_toyota".into(),
            car_data: false,
            car_name: Some("Williams".into()),
            addon: Some("Suppliers".into()),
            engine_name: Some("Toyota".into()),
            provider: Some("Suppliers".into()),
            provider_on: true,
        }];
        let note = missing_engines_note(&store, Some(&last), &p).expect("a note");
        assert!(note.sticky, "{note:?}");
        assert!(
            note.body
                .starts_with("Williams (Suppliers) needs the Toyota engine, which is missing. Turn on Toyota in Suppliers's settings."),
            "{note:?}"
        );
        assert!(missing_engines_note(&store, Some(&last), &p).is_none());
        assert!(fresh_missing_engines(&store, "p", Some(&last), 10.0).is_none());
        last.missing_engines[0].engine = "mes_bmw".into();
        assert!(fresh_missing_engines(&store, "p", Some(&last), 30.0).is_none());
        assert!(fresh_missing_engines(&store, "p", Some(&last), 10.0).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_engine_is_named_as_far_as_it_is_known() {
        use swofty_core::profile::conflicts::MissingEngine;
        let mut m = MissingEngine {
            car: "myteam_mes_toyota".into(),
            engine: "mes_toyota".into(),
            addon: Some("Suppliers".into()),
            engine_name: Some("Toyota".into()),
            provider: Some("Suppliers".into()),
            ..Default::default()
        };
        assert_eq!(
            missing_engine_line(&m),
            "A car from Suppliers needs the Toyota engine, which is missing. Turn on Suppliers to get it back."
        );
        m = MissingEngine {
            car: m.car,
            engine: m.engine,
            addon: m.addon,
            ..Default::default()
        };
        assert_eq!(
            missing_engine_line(&m),
            "A car from Suppliers needs an engine that is missing."
        );
        m.addon = None;
        let line = missing_engine_line(&m);
        assert_eq!(line, "A car needs an engine that is missing.");
        assert!(!line.contains("mes_"));
        m.car_data = true;
        m.addon = Some("Suppliers".into());
        assert_eq!(
            missing_engine_line(&m),
            "A car from Suppliers needs car data that is missing."
        );
    }

    #[test]
    fn a_mod_whose_database_changes_are_left_out_is_named() {
        let mut p = swofty_core::profile::Profile::new("p");
        p.set_enabled("t.a", true).unwrap();
        let order: Vec<String> = p.enabled().map(str::to_owned).collect();
        let mut last = hud_report(order, 20.0, None);
        assert!(left_out_db_note(Some(&last), &p).is_none());
        last.left_out_db = vec![swofty_core::profile::conflicts::LeftOutDb {
            addon: "t.a".into(),
            name: "Helmet".into(),
            entrants: vec!["norris".into()],
        }];
        let note = left_out_db_note(Some(&last), &p).expect("a note");
        assert!(note.sticky && note.body.starts_with("Helmet: "), "{note:?}");
        assert_eq!(fresh_left_out_db(Some(&last), 10.0), Some(note.body));
        assert!(fresh_left_out_db(Some(&last), 30.0).is_none());
        p.set_enabled("t.b", true).unwrap();
        assert!(left_out_db_note(Some(&last), &p).is_none());
    }

    #[test]
    fn a_launch_shows_the_hud_customisation_text_of_its_own_build_only() {
        let text = "too big for HUD customisation";
        assert_eq!(
            fresh_hud_editor(Some(hud_report(Vec::new(), 20.0, Some(text))), 10.0).as_deref(),
            Some(text)
        );
        assert!(fresh_hud_editor(Some(hud_report(Vec::new(), 5.0, Some(text))), 10.0).is_none());
        assert!(fresh_hud_editor(Some(hud_report(Vec::new(), 20.0, None)), 10.0).is_none());
        assert!(fresh_hud_editor(None, 10.0).is_none());
    }

    fn note(body: &str) -> Note {
        Note {
            level: NoteLevel::Info,
            title: "t".into(),
            body: body.into(),
            sticky: false,
        }
    }

    #[test]
    fn dependency_stop_keeps_its_findings_and_blocks() {
        let mut notes = Vec::new();
        let v = assemble(vec![note("f")], Some("dep".into()), &mut notes);
        assert_eq!(v, Verdict::Stop("dep".into()));
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn nothing_found_goes_on() {
        let mut notes = Vec::new();
        assert_eq!(assemble(vec![], None, &mut notes), Verdict::Go);
        assert!(notes.is_empty());
    }

    #[test]
    fn vanilla_note_counts_careers() {
        assert!(vanilla_note(0).is_none());
        assert!(vanilla_note(1).unwrap().body.starts_with("1 career uses addons"));
        assert!(vanilla_note(3).unwrap().body.starts_with("3 careers use addons"));
    }

    #[test]
    fn withdrawn_note_names_every_withdrawn_addon_that_is_on() {
        let one = withdrawn_note(&["BMW 2026 Testing 1.0.7".to_owned()]);
        assert_eq!(one.title, "BMW 2026 Testing 1.0.7 was withdrawn");
        assert_eq!(
            one.body,
            "BMW 2026 Testing 1.0.7 was withdrawn from Discover. Turn it off on the Addons page."
        );
        assert_eq!(one.level, NoteLevel::Warning);
        assert!(one.sticky);
        let two = withdrawn_note(&["A 1.0.0".to_owned(), "B 2.0.0".to_owned()]);
        assert_eq!(two.title, "Withdrawn addons are on");
        assert_eq!(
            two.body,
            "A 1.0.0, B 2.0.0 were withdrawn from Discover. Turn them off on the Addons page."
        );
    }

    #[test]
    fn lonely_note_names_four_and_counts_the_rest() {
        let family: Vec<String> = (1..=6).map(|i| format!("S{i}")).collect();
        let n = lonely_note("Base", &family);
        assert!(n.body.contains("S1, S2, S3, S4 and 2 more"));
        assert_eq!(n.title, "Base needs one of its addons");
    }

    #[test]
    fn limit_text_names_the_tracks_left_out() {
        let names: Vec<String> = ["Mugello", "Okayama"].map(String::from).into();
        assert_eq!(
            limit_text(64, &names),
            "The game holds 64 tracks, so 2 tracks are left out of this build: Mugello, Okayama. Turn some track addons off to play them."
        );
        assert_eq!(
            limit_text(64, &names[..1]),
            "The game holds 64 tracks, so 1 track is left out of this build: Mugello. Turn some track addons off to play it."
        );
    }

    #[test]
    fn limit_text_names_four_and_counts_the_rest() {
        let names: Vec<String> = (1..=13).map(|i| format!("T{i}")).collect();
        let text = limit_text(64, &names);
        assert!(text.contains("13 tracks are left out"));
        assert!(text.contains("T1, T2, T3, T4 and 9 more."));
        assert!(!text.contains("T5"));
    }

    #[test]
    fn a_careers_limit_names_its_calendars_tracks_and_never_tells_to_turn_addons_off() {
        let limit = swofty_core::tracks::TrackLimit {
            room: 64,
            stock: 43,
            names: ["Mugello", "Okayama"].map(String::from).into(),
            career: true,
            ..Default::default()
        };
        let plain = "The game holds 64 tracks, so 2 tracks of this career are left out: Mugello, Okayama.";
        assert_eq!(limit_note(&limit).body, plain);
        let limit = swofty_core::tracks::TrackLimit {
            calendar: vec!["Okayama".into()],
            ..limit
        };
        assert_eq!(
            limit_note(&limit).body,
            format!(
                "{plain} Okayama was put on its calendar. If a later round still races there, the player who started the career should choose another track for it in Edit career."
            )
        );
    }

    #[test]
    fn only_a_career_that_races_a_track_without_room_stops_play() {
        let limit = swofty_core::tracks::TrackLimit {
            room: 64,
            stock: 43,
            names: vec!["Okayama".into(), "Mugello".into()],
            calendar: vec!["Mugello".into()],
            career: true,
            ..Default::default()
        };
        assert_eq!(
            career_limit_stop(&limit),
            None,
            "given up again or not in the save yet"
        );
        let limit = swofty_core::tracks::TrackLimit {
            racing: vec!["Mugello".into()],
            ..limit
        };
        let stop = career_limit_stop(&limit).unwrap();
        assert!(
            stop.starts_with(
                "The game holds 64 tracks, and these tracks on the career's calendar don't fit: Mugello."
            ),
            "{stop}"
        );
        assert_eq!(track_stop(Verdict::Go, Some(stop.clone())), Verdict::Stop(stop));
        let waits = swofty_core::tracks::TrackLimit {
            racing: Vec::new(),
            waiting: vec!["Kyalami".into()],
            ..limit.clone()
        };
        let stop = career_limit_stop(&waits).unwrap();
        assert!(
            stop.contains("still waiting don't fit: Kyalami. Close the room."),
            "{stop}"
        );
        let own = swofty_core::tracks::TrackLimit {
            career: false,
            ..limit
        };
        assert_eq!(career_limit_stop(&own), None);
    }

    #[test]
    fn limit_note_is_a_sticky_warning() {
        let limit = swofty_core::tracks::TrackLimit {
            room: 64,
            stock: 35,
            names: vec!["Mugello".into()],
            addons: vec!["mod.mugello".into()],
            ..Default::default()
        };
        let n = limit_note(&limit);
        assert_eq!(n.title, "Too many tracks");
        assert_eq!(n.level, NoteLevel::Warning);
        assert!(n.sticky);
    }

    #[test]
    fn timing_line_lists_every_step() {
        let steps = [
            ("deps", Duration::from_millis(300)),
            ("resolve", Duration::from_millis(40)),
        ];
        assert_eq!(
            Timings::format(Duration::from_millis(412), &steps),
            "[play] checks 412 ms (deps 300, resolve 40)"
        );
    }

    fn limit_times() -> LimitTimes {
        LimitTimes {
            total: Duration::from_millis(155_812),
            identity: Duration::from_millis(3),
            record: Duration::from_millis(1),
        }
    }

    #[test]
    fn limit_note_says_why_a_build_keeps_to_64() {
        use swofty_core::tracks::{KeptTo64, TrackLimit};
        let note = |kept_to_64| {
            limit_note(&TrackLimit {
                room: 64,
                names: vec!["Mugello".into()],
                kept_to_64,
                ..Default::default()
            })
            .body
        };
        let plain = note(None);
        assert_eq!(plain, limit_text(64, &["Mugello".into()]));
        assert!(note(Some(KeptTo64::Room)).ends_with("so that every player has the same ones."));
        assert!(note(Some(KeptTo64::Failed)).starts_with(&plain));
        assert!(note(Some(KeptTo64::Failed)).contains("did not start the last time"));
    }

    #[test]
    fn limit_line_without_a_fit_says_why() {
        let check = swofty_core::build::TrackLimitCheck {
            added: 5,
            counting: Duration::from_millis(28),
            ..Default::default()
        };
        let t = LimitTimes {
            total: Duration::from_millis(32),
            ..limit_times()
        };
        assert_eq!(
            limit_line(&check, &t),
            "[play] track limit: the on addons add 5 tracks, under the 22 that can fill the game's track lists (64 \
             tracks), so nothing was fitted (32 ms: identity 3 ms, counting 28 ms, record 1 ms)"
        );
    }

    #[test]
    fn limit_line_times_the_fit_and_counts_the_tracks_left_out() {
        let mut check = swofty_core::build::TrackLimitCheck {
            added: 31,
            room: Default::default(),
            counting: Duration::from_millis(8),
            fitted: true,
            fitting: Duration::from_millis(412),
            limit: Some(swofty_core::tracks::TrackLimit {
                room: 64,
                stock: 43,
                names: vec!["Mugello".into(), "Kyalami".into()],
                addons: vec!["mod.mugello".into(), "mod.kyalami".into()],
                ..Default::default()
            }),
        };
        let t = LimitTimes {
            total: Duration::from_millis(424),
            ..limit_times()
        };
        assert_eq!(
            limit_line(&check, &t),
            "[play] track limit: the on addons add 31 tracks, at least the 22 that can fill the game's track lists \
             (64 tracks), so the check fitted their tracks to the lists: 424 ms (identity 3 ms, counting 8 ms, \
             fitting 412 ms, record 1 ms); 2 tracks left out"
        );
        check.limit.as_mut().unwrap().calendar = vec!["Kyalami".into()];
        assert!(
            limit_line(&check, &t).ends_with("; 2 tracks left out, put on the career's calendar: Kyalami")
        );
        check.limit = None;
        assert!(limit_line(&check, &t).ends_with("record 1 ms); none left out"));
    }

    #[test]
    fn timings_record_in_order() {
        let mut t = Timings::default();
        assert_eq!(t.time("a", || 1), 1);
        t.time("b", || ());
        assert!(t.line().starts_with("[play] checks "));
        assert!(t.line().contains("(a "));
        assert!(t.line().contains(", b "));
    }

    #[test]
    fn a_second_press_while_checking_is_refused() {
        let mut p = Pending::default();
        let first = p.begin().unwrap();
        assert!(p.is_active());
        assert!(p.begin().is_none());
        assert!(p.finish(first));
        assert!(!p.is_active());
        assert!(p.begin().is_some());
    }

    #[test]
    fn a_cancelled_check_result_is_stale() {
        let mut p = Pending::default();
        let old = p.begin().unwrap();
        p.cancel();
        assert!(!p.is_active());
        let new = p.begin().unwrap();
        assert!(!p.finish(old));
        assert!(p.is_active());
        assert!(p.finish(new));
    }

    fn damaged(id: &str, stops: bool) -> Damaged {
        Damaged {
            id: id.into(),
            name: format!("Liveries {id}"),
            version: semver::Version::new(1, 0, 0),
            dir: PathBuf::from("addons").join(id),
            damage: vec![Damage {
                path: "assets/lang.json".into(),
                problem: Problem::Empty,
                stops,
            }],
        }
    }

    #[test]
    fn a_damaged_file_the_build_reads_stops_play_with_the_addon_named() {
        assert_eq!(damaged_stop(&[damaged("a", false)]), None);
        assert_eq!(
            damaged_stop(&[damaged("a", true), damaged("b", false)]).unwrap(),
            "Liveries a is damaged: assets/lang.json is empty. Reinstall it or turn it off, then press Play."
        );
        assert_eq!(
            damaged_stop(&[damaged("a", true), damaged("b", true)]).unwrap(),
            "Liveries a, Liveries b are damaged. Reinstall them or turn them off, then press Play."
        );
    }

    #[test]
    fn a_missing_program_stops_play_and_says_to_restore_it() {
        let mut gone = damaged("a", true);
        gone.damage[0].path = "bin/helper.exe".into();
        gone.damage[0].problem = Problem::ProgramMissing;
        assert_eq!(
            damaged_stop(std::slice::from_ref(&gone)).unwrap(),
            format!(
                "Liveries a can't add its data to the game: its program bin/helper.exe is missing, most likely \
                 removed by an antivirus. Restore the file from the antivirus's quarantine and allow the folder \
                 {}, or turn Liveries a off, then press Play.",
                gone.dir.display()
            )
        );
        assert_eq!(
            damaged_stop(&[gone, damaged("b", true)]).unwrap(),
            "Liveries a, Liveries b have missing or damaged files. The message for each one says how to fix it. \
             You can also turn them off, then press Play."
        );
    }

    #[test]
    fn the_files_of_a_damaged_addon_are_cut_after_three_and_leave_out_warnings() {
        let mut d = damaged("a", true);
        for (path, stops) in [
            ("b.erp", true),
            ("c.erp", false),
            ("d.erp", true),
            ("e.erp", true),
        ] {
            d.damage.push(Damage {
                path: path.into(),
                problem: Problem::Missing,
                stops,
            });
        }
        assert_eq!(
            damaged_files(&d),
            "assets/lang.json is empty, b.erp is missing, d.erp is missing and 1 more"
        );
    }

    #[test]
    fn play_stops_before_the_build_on_an_on_addon_with_an_empty_op_file() {
        let root = std::env::temp_dir().join(format!("swofty-play-damaged-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let src = root.join("src");
        std::fs::create_dir_all(src.join("assets")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            r#"{"schema_version":1,"id":"a.real","name":"Real Liveries","version":"1.1.7","author":"a",
                "operations":{"assets":["assets/lang.json"]}}"#,
        )
        .unwrap();
        std::fs::write(src.join("assets/lang.json"), r#"{"schema_version":1,"ops":[]}"#).unwrap();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("p", |p| p.set_enabled("a.real", true))
            .unwrap();
        let inputs = || Inputs {
            store: store.clone(),
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        };
        assert!(run(inputs()).damaged.is_empty());

        std::fs::write(store.addons_dir().join("a.real/assets/lang.json"), b"").unwrap();
        let checked = run(inputs());
        assert_eq!(checked.damaged.len(), 1);
        assert_eq!(
            checked.verdict,
            Verdict::Stop(
                "Real Liveries is damaged: assets/lang.json is empty. Reinstall it or turn it off, then press Play.".into()
            )
        );
        assert!(
            checked
                .lines
                .contains(&"[play] files: a.real assets/lang.json is empty".to_owned()),
            "{:?}",
            checked.lines
        );
        assert!(checked.timings.line().contains("files "));
        std::fs::remove_dir_all(&root).ok();
    }

    fn missing_round(key: &str, round: usize, id: i64, track: Option<&str>, why: Why) -> MissingRound {
        MissingRound {
            mode: "driver_career_26".into(),
            key: key.into(),
            career: "Career Save 1".into(),
            round,
            track: track.map(str::to_owned),
            id,
            why,
            current: false,
        }
    }

    #[test]
    fn play_asks_about_a_career_once_per_set_of_missing_tracks() {
        use swofty_core::build::CareerTracks;
        let saved = swofty_core::stdlib::careers::ListSave::default();
        let mut found = CareerTracks {
            missing: vec![missing_round("a", 3, 48, Some("Mugello"), Why::Off)],
            ..CareerTracks::default()
        };
        let mut accepted = std::collections::BTreeMap::new();
        let (line, asked) = super::career_tracks_line(&saved, &found, &accepted);
        assert_eq!(asked, found.missing);
        assert_eq!(
            line.unwrap(),
            "[play] career tracks: driver_career_26 round 3: Mugello (id 48, Off); Play asks"
        );
        accepted.insert("a".to_owned(), BTreeSet::from([asked[0].answer()]));
        let (line, asked) = super::career_tracks_line(&saved, &found, &accepted);
        assert!(asked.is_empty());
        assert!(line.unwrap().ends_with("Play anyway was chosen for them before"));

        found.missing[0].round = 9;
        assert!(super::unanswered(&found.missing, &accepted).is_empty());
        found.missing[0].key = "b".into();
        assert_eq!(super::unanswered(&found.missing, &accepted).len(), 1);
        found.missing[0].key = "a".into();
        found.missing.push(missing_round("a", 12, 90, None, Why::Unknown));
        assert_eq!(super::unanswered(&found.missing, &accepted), found.missing);
    }

    #[test]
    fn play_keeps_no_answer_for_an_unknown_track_at_the_current_round() {
        let mut round = missing_round("a", 3, 55, None, Why::Unknown);
        let kept = std::collections::BTreeMap::from([("a".to_owned(), BTreeSet::from([round.answer()]))]);
        assert!(super::unanswered(std::slice::from_ref(&round), &kept).is_empty());
        round.current = true;
        assert!(!round.lasting());
        assert_eq!(super::unanswered(std::slice::from_ref(&round), &kept).len(), 1);
        round.why = Why::Off;
        assert!(round.lasting());
    }

    #[test]
    fn play_asks_again_when_the_reason_a_track_is_missing_changes() {
        let mut round = missing_round("a", 3, 48, Some("Mugello"), Why::NotInstalled);
        let old =
            std::collections::BTreeMap::from([("a".to_owned(), BTreeSet::from(["48:Mugello".to_owned()]))]);
        assert!(super::unanswered(std::slice::from_ref(&round), &old).is_empty());
        round.why = Why::OtherCopy("Tuscany".into());
        assert_eq!(super::unanswered(std::slice::from_ref(&round), &old).len(), 1);

        let mut new = old.clone();
        new.get_mut("a").unwrap().insert(round.answer());
        assert!(super::unanswered(std::slice::from_ref(&round), &new).is_empty());
        round.why = Why::Off;
        let other = std::collections::BTreeMap::from([("a".to_owned(), BTreeSet::from([round.answer()]))]);
        assert!(super::unanswered(std::slice::from_ref(&round), &other).is_empty());
        round.why = Why::NotInstalled;
        assert_eq!(super::unanswered(std::slice::from_ref(&round), &other).len(), 1);
    }

    #[test]
    fn a_career_that_does_not_read_and_a_track_only_the_game_knows_are_logged_and_not_asked_about() {
        let saved = swofty_core::stdlib::careers::ListSave {
            unread: vec!["my_team_career_26".into()],
            ..Default::default()
        };
        let found = swofty_core::build::CareerTracks {
            unsure: BTreeSet::from([71]),
            ..Default::default()
        };
        let (line, asked) = super::career_tracks_line(&saved, &found, &Default::default());
        assert!(asked.is_empty());
        assert_eq!(
            line.unwrap(),
            "[play] career tracks: ids only the game can tell about: 71; careers that don't read: my_team_career_26"
        );
        let none = super::career_tracks_line(&Default::default(), &Default::default(), &Default::default());
        assert_eq!(none, (None, Vec::new()));
    }

    #[test]
    fn a_missing_track_is_named_with_its_career_round_and_reason() {
        let line = |track, why| super::career_track_line(&missing_round("a", 3, 48, track, why));
        assert_eq!(
            line(Some("Mugello"), Why::Off),
            "Driver Career 26 (Career Save 1), round 3: Mugello, its addon is off"
        );
        assert_eq!(
            line(Some("Mugello"), Why::Moved),
            "Driver Career 26 (Career Save 1), round 3: Mugello, its number on this PC has changed; with the career \
             loaded, choose it again with Replace track in Career Editor before that round"
        );
        assert_eq!(
            line(None, Why::Unknown),
            "Driver Career 26 (Career Save 1), round 3: a track Swofty doesn't know (number 48), no addon on this PC \
             has it: the career was probably started on another PC, or its track addon is gone. Unless you load the career \
             and choose a track with Replace track in Career Editor before that round, it is raced at Melbourne, and the \
             save keeps that"
        );
        let mut round = missing_round("a", 3, 48, None, Why::Unknown);
        round.current = true;
        assert_eq!(
            super::career_track_line(&round),
            "Driver Career 26 (Career Save 1), round 3: a track Swofty doesn't know (number 48), no addon on this PC \
             has it: the career was probably started on another PC, or its track addon is gone. The career is at this \
             weekend, so Career Editor can't change it: if you load it like this, it is raced at Melbourne, and saving \
             keeps that"
        );
    }

    #[test]
    fn a_moved_or_copied_track_at_the_current_round_is_said_to_race_melbourne() {
        let line = |why| {
            let mut round = missing_round("a", 3, 48, Some("Mugello"), why);
            round.current = true;
            super::career_track_line(&round)
        };
        assert_eq!(
            line(Why::Moved),
            "Driver Career 26 (Career Save 1), round 3: Mugello, its number on this PC has changed. The career is at this \
             weekend, so Career Editor can't change it: if you load it like this, it is raced at Melbourne, and saving keeps \
             that"
        );
        assert_eq!(
            line(Why::OtherCopy("Tuscany".into())),
            "Driver Career 26 (Career Save 1), round 3: Mugello, the career was made with another copy of this track. The \
             career is at this weekend, so Career Editor can't change it: if you load it like this, it is raced at Melbourne, \
             not at the one from Tuscany, and saving keeps that"
        );
    }

    #[test]
    fn play_stops_before_the_launch_on_two_addons_that_conflict_and_names_them() {
        let root = std::env::temp_dir().join(format!("swofty-play-conflict-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.join("data")).with_builtins(swofty_builtins::all());
        for (id, name, extra) in [
            (
                "william09leo.heavier-damage-realism",
                "Heavier Damage + 2026 Realism Performance",
                r#","conflicts":[{"id":"formula-nascar.handling"}]"#,
            ),
            ("formula-nascar.handling", "Formula NASCAR", ""),
            ("a.needs", "Needs Missing", r#","requires":[{"id":"a.missing"}]"#),
        ] {
            let src = root.join("src").join(id);
            std::fs::create_dir_all(&src).unwrap();
            std::fs::write(
                src.join("swofty.json"),
                format!(
                    r#"{{"schema_version":1,"id":"{id}","name":"{name}","version":"1.0.0","author":"a"{extra}}}"#
                ),
            )
            .unwrap();
            store.install_addon(&src).unwrap();
        }
        store.create_profile("p", None).unwrap();
        let on = |ids: &[&str]| {
            store
                .update_profile("p", |p| {
                    for id in [
                        "william09leo.heavier-damage-realism",
                        "formula-nascar.handling",
                        "a.needs",
                    ] {
                        p.set_enabled(id, ids.contains(&id))?;
                    }
                    Ok(())
                })
                .unwrap();
            run(Inputs {
                store: store.clone(),
                profile: "p".into(),
                game: root.join("game"),
                build_id: None,
                room: false,
                any_room: false,
                steam_saves_once: false,
            })
        };
        let checked = on(&["william09leo.heavier-damage-realism", "formula-nascar.handling"]);
        assert_eq!(
            checked.verdict,
            Verdict::Stop(
                "Heavier Damage + 2026 Realism Performance conflicts with Formula NASCAR. Turn one of them off \
                 on the Addons page"
                    .into()
            )
        );
        assert!(checked.timings.line().contains("resolve "));
        assert_eq!(on(&["formula-nascar.handling"]).verdict, Verdict::Go);
        assert_eq!(
            on(&["a.needs"]).verdict,
            Verdict::Go,
            "the build reports the other resolver errors"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn play_warns_of_a_damaged_game_sound_file_and_goes_on() {
        let root = std::env::temp_dir().join(format!("swofty-play-sounds-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        let bundles = root.join("game/audio/2025/bundles");
        std::fs::create_dir_all(&bundles).unwrap();
        std::fs::write(bundles.join("ferrari_2025.bdl"), b"RIFF").unwrap();
        let checked = run(Inputs {
            store,
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        });
        assert!(
            !matches!(checked.verdict, Verdict::Stop(_)),
            "{:?}",
            checked.verdict
        );
        assert!(
            checked.notes.iter().any(|n| n.body.contains("ferrari_2025.bdl")),
            "{:?}",
            checked.notes
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// An archive of one 64x64 BC1 surface with `pixels` bytes of the 2048 it needs, and its stream descriptor.
    fn archive(pixels: usize, descriptor: &[u8]) -> Vec<u8> {
        let mut head = [0u8; 40];
        for (at, v) in [(0, 2u32), (8, 52), (12, 64), (16, 64), (20, 1), (24, 1), (28, 1)] {
            head[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let body = vec![0; pixels];
        let mut data = vec![head.as_slice(), body.as_slice()];
        if !descriptor.is_empty() {
            data.push(descriptor);
        }
        let name = b"a.tif.image\0";
        let mut entry = (name.len() as u16).to_le_bytes().to_vec();
        entry.extend_from_slice(name);
        entry.extend_from_slice(b"GfxSurfaceRes\0\0\0");
        entry.extend_from_slice(&[0; 6]);
        entry.push(data.len() as u8);
        let mut offset = 0u64;
        for fragment in &data {
            let len = fragment.len() as u64;
            entry.extend_from_slice(b"temp");
            entry.extend_from_slice(&offset.to_le_bytes());
            entry.extend_from_slice(&len.to_le_bytes());
            entry.extend_from_slice(&0u32.to_le_bytes());
            entry.push(0x91);
            entry.extend_from_slice(&len.to_le_bytes());
            offset += len;
        }
        entry.extend_from_slice(&[0; 16]);
        let info = 8 + 4 + entry.len() as u64;
        let mut out = vec![0u8; 0x30];
        out[..4].copy_from_slice(b"ERPK");
        out[4..8].copy_from_slice(&4u32.to_le_bytes());
        out[0x20..0x28].copy_from_slice(&(0x30 + info).to_le_bytes());
        for v in [1, data.len() as u32, entry.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend(entry);
        for fragment in &data {
            out.extend_from_slice(fragment);
        }
        out
    }

    #[test]
    fn a_texture_with_an_old_stream_descriptor_is_logged_and_not_warned_of() {
        let root = std::env::temp_dir().join(format!("swofty-play-stale-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            r#"{"schema_version":1,"id":"a.kit","name":"Kit","version":"1.0.0","author":"a"}"#,
        )
        .unwrap();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("p", |p| p.set_enabled("a.kit", true))
            .unwrap();
        // One side level of 512 bytes, where the level above a 64x64 head needs 8192.
        let mut descriptor = b"\x09a.mipmaps\0".to_vec();
        descriptor.extend_from_slice(&1u32.to_le_bytes());
        descriptor.extend_from_slice(&[0, 3]);
        for v in [0u64, 100, 512] {
            descriptor.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(
            store.addon_dir("a.kit").join("car.erp"),
            archive(2048, &descriptor),
        )
        .unwrap();
        let (notes, lines) = late_textures(&store, "p");
        assert_eq!(notes, Vec::new());
        assert_eq!(
            lines,
            ["[play] texture with an old stream descriptor: Kit: a.tif.image in car.erp"]
        );
        let checked = run(Inputs {
            store,
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        });
        assert!(
            !checked.notes.iter().any(|n| n.body.contains("car.erp")),
            "{:?}",
            checked.notes
        );
        assert!(checked.lines.contains(&lines[0]), "{:?}", checked.lines);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_car_without_a_body_slot_is_warned_of_and_an_unreadable_binding_only_logged() {
        let installed = Default::default();
        let found = |cars: &[&str], unread| CarBindings {
            addon: "a.kit".into(),
            cars: cars.iter().map(|c| (*c).to_owned()).collect(),
            unread,
        };
        assert_eq!(car_bindings(&installed, &[]), (Vec::new(), Vec::new()));
        let (notes, lines) = car_bindings(&installed, &[found(&[], 1)]);
        assert_eq!(notes, Vec::new());
        assert_eq!(lines, ["[play] car body bindings not readable: a.kit: 1"]);
        let (notes, lines) = car_bindings(&installed, &[found(&["haas"], 0)]);
        assert_eq!(
            lines,
            ["[play] no body slot: a.kit: haas (another add-on may already replace it)"]
        );
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].level, NoteLevel::Warning);
        assert!(
            notes[0].body.starts_with("a.kit: the Haas car is missing"),
            "{notes:?}"
        );
        let (notes, _) = car_bindings(&installed, &[found(&["force_india", "mclaren"], 0)]);
        assert!(notes[0].body.contains("Force India, McLaren"), "{notes:?}");
    }

    #[test]
    fn play_shows_the_sound_file_and_the_texture_warnings_together() {
        let root = std::env::temp_dir().join(format!("swofty-play-both-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            r#"{"schema_version":1,"id":"a.kit","name":"Kit","version":"1.0.0","author":"a"}"#,
        )
        .unwrap();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("p", |p| p.set_enabled("a.kit", true))
            .unwrap();
        std::fs::write(store.addon_dir("a.kit").join("helmet.erp"), archive(2047, &[])).unwrap();
        let bundles = root.join("game/audio/2025/bundles");
        std::fs::create_dir_all(&bundles).unwrap();
        std::fs::write(bundles.join("ferrari_2025.bdl"), b"RIFF").unwrap();
        let late = late_textures(&store, "p")
            .0
            .pop()
            .expect("the first read finds it");
        assert!(late.body.contains("Kit: a.tif.image in helmet.erp"), "{late:?}");
        assert_eq!(late_textures(&store, "p").0, Vec::new());
        let checked = run(Inputs {
            store,
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        });
        assert!(
            !matches!(checked.verdict, Verdict::Stop(_)),
            "{:?}",
            checked.verdict
        );
        for part in ["ferrari_2025.bdl", "Kit: a.tif.image in helmet.erp"] {
            assert!(
                checked.notes.iter().any(|n| n.body.contains(part)),
                "{part}: {:?}",
                checked.notes
            );
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn play_goes_on_for_an_addon_without_a_file_list_that_has_an_empty_placeholder_archive() {
        let root = std::env::temp_dir().join(format!("swofty-play-placeholder-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let src = root.join("src");
        std::fs::create_dir_all(src.join("erp")).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            r#"{"schema_version":1,"id":"a.season","name":"Season","version":"1.0.10","author":"a",
                "operations":{"erp":["erp/frontend.json"]}}"#,
        )
        .unwrap();
        std::fs::write(src.join("erp/frontend.json"), r#"{"schema_version":1,"ops":[]}"#).unwrap();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("p", |p| p.set_enabled("a.season", true))
            .unwrap();
        let dir = store.addons_dir().join("a.season");
        std::fs::remove_file(dir.join(swofty_core::addons::files::INDEX_FILE)).unwrap();
        std::fs::write(dir.join("erp/placeholder.erp"), b"").unwrap();
        let checked = run(Inputs {
            store: store.clone(),
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        });
        assert!(
            !matches!(checked.verdict, Verdict::Stop(_)),
            "{:?}",
            checked.verdict
        );
        assert!(
            checked
                .lines
                .contains(&"[play] files: a.season warning: erp/placeholder.erp is empty".to_owned()),
            "{:?}",
            checked.lines
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_rtss_warning_names_the_addons_and_says_what_to_exit() {
        assert_eq!(
            rtss_text(&["F1 Broadcast Overlay".into(), "Pitlane".into()]),
            "RivaTuner Statistics Server is running, and while it is, F1 Broadcast Overlay, Pitlane can't draw \
             over the game. Exit RivaTuner Statistics Server and MSI Afterburner from the system tray, then \
             press Play."
        );
    }

    #[test]
    fn an_overlay_addon_is_checked_against_rtss_only_where_it_can_run() {
        let root = std::env::temp_dir().join(format!("swofty-play-rtss-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            r#"{"schema_version":1,"id":"a.hud","name":"Hud","version":"1.0.0","author":"a",
                "compat":{"game":"f1_25"},"experimental_features":["overlay"]}"#,
        )
        .unwrap();
        let store = Store::new(root.join("data"));
        store.create_profile("p", None).unwrap();
        store.install_addon(&src).unwrap();
        store
            .update_profile("p", |p| p.set_enabled("a.hud", true))
            .unwrap();
        let checked = run(Inputs {
            store: store.clone(),
            profile: "p".into(),
            game: root.join("game"),
            build_id: None,
            room: false,
            any_room: false,
            steam_saves_once: false,
        });
        assert!(checked.rtss.is_empty() || swofty_core::platform::process::rtss_running());
        assert!(checked.timings.line().contains("rtss "));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_room_launch_stop_names_the_cosmetic_addons_and_why() {
        let left = |name: &str, why| LeftOff {
            id: name.to_lowercase(),
            name: name.into(),
            why,
        };
        assert_eq!(
            room_stop(&[left("Seats", Barred::NotListed), left("Helmet", Barred::Changed)]),
            "Rooms take cosmetic addons only as Discover installs them. Turn these off or fix them, \
             then retry: Seats: not in Discover; Helmet: files changed since it was installed"
        );
        assert_eq!(
            room_stop(&[left("Seats", Barred::Unreachable)]),
            "Discover can't be reached, so these addons can't be checked: Seats. Try again later, \
             or turn them off."
        );
    }
}
