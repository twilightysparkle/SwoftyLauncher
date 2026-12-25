//! `swofty --game f1_manager_24 career ...`: F1 Manager 2024's career saves in the DB Editor: list them, show a
//! section or a table, change a cell, add and remove a section's rows, put races on and off the calendar, swap the
//! tracks of its rounds, and export or import the whole database. Every write backs the save up first. The CLI makes edits the launcher doesn't offer
//! yet (no box run has shown the game takes them), for those box runs. `set` and `edit` with `--room` save a
//! multiplayer room's career as the launcher's DB Editor does on the host's launcher: the edit goes to the room.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::Subcommand;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::career::compare::Differs;
use swofty_core::games::f1_manager_24::career::grid::Grid;
use swofty_core::games::f1_manager_24::career::history::{Finish, Session};
use swofty_core::games::f1_manager_24::career::swap::{self, Custom, Offer};
use swofty_core::games::f1_manager_24::career::weather::{self, Preset, Slot};
use swofty_core::games::f1_manager_24::career::{Career, Change, Did, View, names, sections};
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Client, Here, RoomCareer};
use swofty_core::games::f1_manager_24::saves;
use swofty_core::games::f1_manager_24::seasons::routes::{Career as Starter, Place};
use swofty_core::games::f1_manager_24::tracks::careers;
use swofty_core::online::server::sign_in;

use crate::commands::{Execute, Invocation};

mod news;

const PAGE: i64 = 50;

#[derive(Subcommand)]
pub(crate) enum CareerCommand {
    #[command(
        about = "Rewrite a fresh career save into a career type's season (needs the launcher's build with that type), after a backup next to the save"
    )]
    Start {
        #[arg(
            long,
            help = "The save slot number, or its name; the newest save when left out"
        )]
        slot: Option<String>,
        #[arg(
            long = "type",
            help = "The career type: its id (<addon>/<key>) or its key, such as 2023"
        )]
        kind: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Turn off a career's stuck first-time tutorial (the Experienced values), after a backup next to the save; saves with the tutorial already off are left alone"
    )]
    Release {
        #[arg(
            long,
            help = "The save slot number, or its name; the newest save when left out"
        )]
        slot: Option<String>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "List the career saves, newest first")]
    List {
        #[arg(
            long,
            help = "Saves folder (default: the game's, found through Steam or %LOCALAPPDATA%)"
        )]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Show a save: its career and sections, or one section's rows (--section) or a table's (--table)"
    )]
    Show {
        save: String,
        #[arg(long, help = "A section: career, drivers, teams, calendar, regulations, ...")]
        section: Option<String>,
        #[arg(long, help = "A table of the career database")]
        table: Option<String>,
        #[arg(long, help = "Only rows with this text")]
        search: Option<String>,
        #[arg(long, default_value_t = 0, help = "Rows of a table to skip")]
        offset: i64,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Set a cell of a table by its rowid, check it, and write the save back after a backup")]
    Set {
        save: String,
        table: String,
        rowid: i64,
        field: String,
        value: String,
        #[arg(long)]
        dir: Option<PathBuf>,
        #[arg(
            long,
            help = "The save is the room's career on the host's launcher: send the edit to the room, as the DB Editor's Save does (needs this data folder's sign-in)"
        )]
        room: bool,
    },
    #[command(
        about = "Set a field of a section's row (by the row id `show --section` prints; several as 1,4,7, or all) and write the save back after a backup"
    )]
    Edit {
        save: String,
        section: String,
        row: String,
        field: String,
        value: String,
        #[arg(long)]
        dir: Option<PathBuf>,
        #[arg(
            long,
            help = "The save is the room's career on the host's launcher: send the edit to the room, as the DB Editor's Save does (needs this data folder's sign-in)"
        )]
        room: bool,
    },
    #[command(
        about = "Add a row to a section, or to a list under a row (section/list/row id): a copy of row --from, or a fresh one; then write the save back after a backup"
    )]
    AddRow {
        save: String,
        section: String,
        #[arg(long, help = "The row id to copy")]
        from: Option<i64>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Remove a row from a section, or from a list under a row (section/list/row id), and write the save back after a backup"
    )]
    RemoveRow {
        save: String,
        section: String,
        row: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Write who holds every seat of every team, with contract terms and race numbers, as JSON (to stdout or --out)"
    )]
    GridExport {
        save: String,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Put a grid from grid-export (this career's or another's) into the save and write it back after a backup"
    )]
    GridImport {
        save: String,
        file: PathBuf,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Every cell and row two careers hold differently, table by table (the second can be a SQLite file)"
    )]
    Compare {
        save: String,
        other: String,
        #[arg(long, default_value_t = 500)]
        limit: usize,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Find rows in every section by their label, and tables by name")]
    Search {
        save: String,
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Make a preset across the whole save (max-facilities, equal-cars, underdog) and write the save back after a backup"
    )]
    Preset {
        save: String,
        id: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Swap the seats of two people of one kind (by the row ids `show` prints): teams, seats, car numbers and race engineers; a free agent takes the other's seat"
    )]
    Swap {
        save: String,
        a: i64,
        b: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Put a track on the current season's calendar before its first race (on --date, or the free weekend nearest its usual one) and write the save back after a backup"
    )]
    AddRace {
        save: String,
        #[arg(help = "The track: its name (Monaco, Albert Park) or its id")]
        track: String,
        #[arg(long, help = "The race day as YYYY-MM-DD")]
        date: Option<String>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Add a round at a track (a stock track may be there twice) on --date of the current season, in any season state, and write the save back after a backup. A custom track's slot is made ready first"
    )]
    AddRound {
        save: String,
        #[arg(help = "The track: its id or its name, a custom track's included")]
        track: String,
        #[arg(long, help = "The race day as YYYY-MM-DD; a Saturday or Sunday")]
        date: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Make a track (a custom track's slot is readied first) race every season from the next one on, in --week of the year; --remove stops it"
    )]
    EverySeason {
        save: String,
        track: String,
        #[arg(long, default_value_t = 0)]
        week: i64,
        #[arg(long)]
        remove: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Take a round that hasn't started off the current season and write the save back after a backup"
    )]
    RemoveRound {
        save: String,
        race: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Move the rounds a track addon of the old kind left at Sochi (16) or Paul Ricard (8) to the addon's own id, after a backup; --pick SLOT=ID answers a slot more than one addon had"
    )]
    MigrateSlots {
        save: String,
        #[arg(long, help = "SLOT=ID, e.g. 8=44 for Saudi Arabia Reverse")]
        pick: Vec<String>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Ready a save for races in an installed track addon's slot: give it the slot's rows a career started with that addon on has, keeping the career's own, then write it back after a backup"
    )]
    PrepareTrack {
        save: String,
        #[arg(long, help = "The track addon, by id; it may be off")]
        addon: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Take a race off the current season's calendar before its first race (by the row id `show --section calendar` prints) and write the save back after a backup"
    )]
    RemoveRace {
        save: String,
        race: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Show the season's rounds and the tracks each can take: stock tracks and the custom tracks of the addons on, the custom tracks not in the career yet with the round each fits, and the rounds no track addon fills"
    )]
    Tracks {
        save: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Put a track on a round that hasn't started (by the race id `tracks` prints): the round keeps its date and format and takes the track's weather, and a track already on the calendar trades rounds with it. A custom track's slot is made ready first. Writes the save back after a backup"
    )]
    SwapTrack {
        save: String,
        race: i64,
        #[arg(help = "The track: its id or its name, a custom track's included")]
        track: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "The Weather director: show the weather of every weekend of the season, set one day's (--race, --day, --sky and/or --temp), or apply a plan to the races to come (--preset dry, wet, wet-qualifying, reroll, chaos); then write the save back after a backup"
    )]
    Weather {
        save: String,
        #[arg(long, help = "The race (by the row id `show --section calendar` prints)")]
        race: Option<i64>,
        #[arg(long, help = "The day: practice, qualifying or race")]
        day: Option<String>,
        #[arg(
            long,
            help = "The sky: sunny, partly cloudy, cloudy, light rain, rain, heavy rain"
        )]
        sky: Option<String>,
        #[arg(long, help = "The air temperature in °C")]
        temp: Option<f64>,
        #[arg(long, help = "A plan for every race to come (or the races --races names)")]
        preset: Option<String>,
        #[arg(long, value_delimiter = ',', help = "The races a preset changes, by row id")]
        races: Vec<i64>,
        #[arg(long, default_value_t = 1, help = "The seed of the presets that roll")]
        seed: u64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Show a session's classification: race, sprint, feature, q1-q3, sq1-sq3")]
    Results {
        save: String,
        race: i64,
        #[arg(default_value = "race")]
        session: String,
        #[arg(long, default_value_t = 1, help = "The series: 1, 2 or 3")]
        formula: i64,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Rewrite history: give a session that has been run a new classification (driver ids first to last, a retirement as 12:dnf); its points, both championships and every record follow; then write the save back after a backup"
    )]
    Rewrite {
        save: String,
        race: i64,
        session: String,
        #[arg(help = "Driver ids from first to last, comma-separated; 12:dnf for a retirement")]
        order: String,
        #[arg(long, default_value_t = 1, help = "The series: 1, 2 or 3")]
        formula: i64,
        #[arg(long, help = "The driver with the fastest lap")]
        fastest: Option<i64>,
        #[arg(
            long,
            help = "Write the rewritten career to this new save file and leave the save as it is; the game may stay open"
        )]
        out: Option<PathBuf>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Set a driver's (or with --team a team's) points in a season's championship; the order and, for a finished season, the titles in the records follow; then write the save back after a backup"
    )]
    Standing {
        save: String,
        season: i64,
        holder: i64,
        points: i64,
        #[arg(long, help = "The holder is a team")]
        team: bool,
        #[arg(long, default_value_t = 1, help = "The series: 1, 2 or 3")]
        formula: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Write a save's career database out as a SQLite file")]
    Export {
        save: String,
        db: PathBuf,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Put a SQLite file's database into a save, after a backup")]
    Import {
        save: String,
        db: PathBuf,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "List the backups the editor kept, newest first")]
    Backups,
    #[command(
        subcommand,
        about = "The News desk and the inbox: write mail and news articles, read, pin, delete and restore mail"
    )]
    News(news::NewsCommand),
}

impl Execute for CareerCommand {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        if invocation.game.info.game != GameId::F1Manager24 {
            bail!(
                "{} has no DB Editor for saves here; it is for F1 Manager 2024: swofty --game f1_manager_24 career",
                invocation.game.info.name
            );
        }
        let root = &invocation.store.root;
        match self {
            Self::Start { slot, kind, dir } => {
                let here = Place {
                    saves: dir,
                    volta: None,
                };
                let starter = Starter::at(root, here);
                let slot = own_slot(root, &starter, slot)?;
                let (name, started) = starter.start_slot(&kind, Some(&slot)).map_err(|e| anyhow!(e))?;
                println!(
                    "{name}: {} started in {} on day {} with {} races; the save before is {}",
                    started.career,
                    started.year,
                    started.day,
                    started.races,
                    started.backup.display()
                );
            }
            Self::Release { slot, dir } => {
                let here = Place {
                    saves: dir,
                    volta: None,
                };
                let starter = Starter::at(root, here);
                let slot = own_slot(root, &starter, slot)?;
                let (name, released) = starter.release_slot(Some(&slot)).map_err(|e| anyhow!(e))?;
                match released.backup {
                    Some(backup) => println!(
                        "{name}: tutorial turned off; the save before is {}",
                        backup.display()
                    ),
                    None => println!("{name}: the tutorial is not on; nothing changed"),
                }
            }
            Self::List { dir } => {
                let dir = folder(dir)?;
                let listed = saves::career_type::typed(root, saves::list(&dir));
                if listed.is_empty() {
                    println!("no career saves in {}", dir.display());
                }
                for l in &listed {
                    println!("{}", list_line(l));
                }
            }
            Self::Show {
                save,
                section,
                table,
                search,
                offset,
                json,
                dir,
            } => {
                let career = Career::open(&locate(&save, dir)?)?;
                match (section, table) {
                    (Some(s), _) => {
                        let mut view = career.view(&s)?;
                        if let Some(q) = search.as_deref().map(str::to_lowercase) {
                            view.rows.retain(|r| {
                                r.label.to_lowercase().contains(&q)
                                    || r.cells.iter().any(|c| c.text.to_lowercase().contains(&q))
                            });
                        }
                        match json {
                            true => println!("{}", serde_json::to_string_pretty(&view)?),
                            false => print!("{}", view_text(&view)),
                        }
                    }
                    (None, Some(t)) => {
                        let page = career.db().rows(&t, search.as_deref(), offset, PAGE)?;
                        if json {
                            println!("{}", serde_json::to_string_pretty(&page)?);
                        } else {
                            let names: Vec<&str> = page.columns.iter().map(|c| c.name.as_str()).collect();
                            println!(
                                "{} · {} rows · rowid | {}",
                                page.table,
                                page.total,
                                names.join(" | ")
                            );
                            for r in &page.rows {
                                let cells: Vec<String> = r.cells.iter().map(|c| c.text()).collect();
                                println!("{:>6} | {}", r.rowid, cells.join(" | "));
                            }
                            if page.total > offset + PAGE {
                                println!("… --offset {} for more", offset + PAGE);
                            }
                        }
                    }
                    (None, None) => {
                        if let Some(m) = career.meta() {
                            println!("{}", describe(&m));
                        }
                        println!(
                            "sections: {}",
                            sections::list().map(|s| s.id).collect::<Vec<_>>().join(", ")
                        );
                        for t in career.db().tables()? {
                            println!("{:48} {:>7} rows", t.name, t.rows);
                        }
                    }
                }
            }
            Self::Set {
                save,
                table,
                rowid,
                field,
                value,
                dir,
                room,
            } => {
                let path = locate(&save, dir.clone())?;
                let mut career = Career::open(&path)?;
                let to = room.then(|| RoomSend::check(root, &career, dir)).transpose()?;
                let made = career.set_raw(&table, rowid, &field, &value)?;
                match to {
                    Some(to) => {
                        write_closed(root, &mut career, &made)?;
                        to.send(&made)?;
                    }
                    None => write(root, &mut career, &made)?,
                }
            }
            Self::Swap { save, a, b, dir } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.swap_seats(a, b)?;
                write(root, &mut career, &made)?;
            }
            Self::Edit {
                save,
                section,
                row,
                field,
                value,
                dir,
                room,
            } => {
                let path = locate(&save, dir.clone())?;
                let mut career = Career::open(&path)?;
                let to = room.then(|| RoomSend::check(root, &career, dir)).transpose()?;
                let view = career.view(&section)?;
                if let Some(f) = view.field(&field).map(|i| &view.fields[i]).filter(|f| !f.proven) {
                    eprintln!(
                        "note: no box run has shown F1 Manager 2024 takes a change of {} yet",
                        f.label
                    );
                }
                let rows = match row.trim() {
                    "all" => view.rows.iter().map(|r| r.id).collect(),
                    list => list
                        .split(',')
                        .map(|id| {
                            id.trim()
                                .parse::<i64>()
                                .with_context(|| format!("{id:?} is not a row id"))
                        })
                        .collect::<Result<Vec<_>>>()?,
                };
                let made = career.set_rows(&section, &rows, &field, &value)?;
                match to {
                    Some(to) => {
                        write_closed(root, &mut career, &made)?;
                        to.send(&made)?;
                    }
                    None => write(root, &mut career, &made)?,
                }
            }
            Self::AddRow {
                save,
                section,
                from,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let (row, made) = career.add_row(&section, from)?;
                write(root, &mut career, &made)?;
                println!("row {row} added to {section}");
            }
            Self::RemoveRow {
                save,
                section,
                row,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.remove_row(&section, row)?;
                write(root, &mut career, &made)?;
            }
            Self::GridExport { save, out, dir } => {
                let path = locate(&save, dir)?;
                let json = Career::open(&path)?.grid()?.to_json()?;
                match out {
                    Some(out) => {
                        std::fs::write(&out, json).with_context(|| format!("writing {}", out.display()))?;
                        println!("wrote {}", out.display());
                    }
                    None => println!("{json}"),
                }
            }
            Self::GridImport { save, file, dir } => {
                let text =
                    std::fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
                let grid = Grid::from_json(&text)?;
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let (notes, made) = career.import_grid(&grid)?;
                for note in notes {
                    eprintln!("note: {note}");
                }
                write(root, &mut career, &made)?;
            }
            Self::Search {
                save,
                text,
                limit,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let career = Career::open(&path)?;
                for hit in career.search(&text.join(" "), limit)? {
                    match hit.row {
                        Some(row) => println!("{}\t{row}\t{}", hit.section, hit.label),
                        None => println!("table\t{}", hit.label),
                    }
                }
            }
            Self::Compare {
                save,
                other,
                limit,
                dir,
            } => {
                let path = locate(&save, dir.clone())?;
                let theirs = locate(&other, dir)?;
                let career = Career::open(&path)?;
                for d in career.compare(&theirs, limit)? {
                    match d.what {
                        Differs::Cell { column, a, b } => {
                            println!("{}\t{}\t{column}\t{}\t{}", d.table, d.rowid, a.text(), b.text())
                        }
                        Differs::OnlyA => println!("{}\t{}\tonly in {save}", d.table, d.rowid),
                        Differs::OnlyB => println!("{}\t{}\tonly in {other}", d.table, d.rowid),
                    }
                }
            }
            Self::Preset { save, id, dir } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.preset(&id)?;
                write(root, &mut career, &made)?;
            }
            Self::AddRace {
                save,
                track,
                date,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let track = track_id(&career, &track)?;
                let day = date
                    .map(|d| names::day(&d).with_context(|| format!("{d} is not a YYYY-MM-DD date")))
                    .transpose()?;
                let made = career.add_race(track, day)?;
                write(root, &mut career, &made)?;
            }
            Self::AddRound {
                save,
                track,
                date,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let customs = swap::customs(root);
                career.name_tracks(&customs)?;
                let track = choice_id(&career.swap_offer(&customs)?, &track)?;
                let day = names::day(&date).with_context(|| format!("{date} is not a YYYY-MM-DD date"))?;
                let (race, made) = career.add_round(track, day, &customs)?;
                println!("round added: race {race}");
                write(root, &mut career, &made)?;
            }
            Self::EverySeason {
                save,
                track,
                week,
                remove,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let customs = swap::customs(root);
                career.name_tracks(&customs)?;
                let track = choice_id(&career.swap_offer(&customs)?, &track)?;
                let made = match remove {
                    true => career.remove_from_every_season(track)?,
                    false => career.add_to_every_season(track, week, &customs)?,
                };
                write(root, &mut career, &made)?;
            }
            Self::RemoveRound { save, race, dir } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.remove_round(race)?;
                write(root, &mut career, &made)?;
            }
            Self::MigrateSlots { save, pick, dir } => {
                let path = locate(&save, dir)?;
                let answers = pick
                    .iter()
                    .map(|p| {
                        let (a, b) = p.split_once('=').with_context(|| format!("{p} is not SLOT=ID"))?;
                        Ok((a.parse::<i64>()?, b.parse::<i64>()?))
                    })
                    .collect::<anyhow::Result<Vec<_>>>()?;
                let done = careers::migrate_stock_slot_rounds(root, &path, &answers)?;
                for (from, to) in &done.moved {
                    println!(
                        "track {from} -> {to}: races {:?}, and the career's records",
                        done.races
                    );
                }
                for q in &done.questions {
                    let options: Vec<String> = q
                        .options
                        .iter()
                        .map(|o| format!("{}={} ({})", q.slot, o.to, o.name))
                        .collect();
                    println!(
                        "slot {} (races {:?}) is ambiguous: --pick one of {}",
                        q.slot,
                        q.races,
                        options.join(", ")
                    );
                }
                if !done.waiting.is_empty() {
                    println!("weekend started, left for later: {:?}", done.waiting);
                }
                if let Some(b) = done.backup {
                    println!("backup: {}", b.display());
                }
            }
            Self::PrepareTrack { save, addon, dir } => {
                let path = locate(&save, dir)?;
                let track = careers::installed_track(root, &addon)?;
                let mut career = Career::open(&path)?;
                careers::prepare_career(root, &mut career, &track)?;
                let (slot, base) = track.slots()?;
                println!(
                    "{}: the {} slot (id {}) has its rows, built from {}",
                    track.name, slot.key, slot.id, base.key
                );
                write(root, &mut career, &[])?;
            }
            Self::RemoveRace { save, race, dir } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.remove_race(race)?;
                write(root, &mut career, &made)?;
            }
            Self::Tracks { save, dir } => {
                let career = Career::open(&locate(&save, dir)?)?;
                let customs = swap::customs(root);
                print!("{}", offer_text(&career.swap_offer(&customs)?, &customs));
            }
            Self::SwapTrack {
                save,
                race,
                track,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let customs = swap::customs(root);
                career.name_tracks(&customs)?;
                let track = choice_id(&career.swap_offer(&customs)?, &track)?;
                let made = career.swap_track(race, track, &customs)?;
                write(root, &mut career, &made)?;
            }
            Self::Weather {
                save,
                race,
                day,
                sky,
                temp,
                preset,
                races,
                seed,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = match (preset, race) {
                    (Some(p), _) => {
                        let p = Preset::parse(&p).with_context(|| {
                            format!("{p} is not a preset: dry, wet, wet-qualifying, reroll, chaos")
                        })?;
                        career.weather_preset(p, &races, seed)?
                    }
                    (None, Some(race)) => {
                        let day = day.context("say which day: --day practice, qualifying or race")?;
                        let slot = Slot::parse(&day)
                            .with_context(|| format!("{day} is not a day: practice, qualifying or race"))?;
                        let state = sky
                            .map(|s| {
                                weather::parse_state(&s)
                                    .with_context(|| format!("{s} is not one of the game's skies"))
                            })
                            .transpose()?;
                        if state.is_none() && temp.is_none() {
                            bail!("say what changes: --sky and/or --temp");
                        }
                        career.set_weather(race, slot, state, temp)?
                    }
                    (None, None) => {
                        print!("{}", weather_text(&career.weather()?));
                        return Ok(ExitCode::SUCCESS);
                    }
                };
                write(root, &mut career, &made)?;
            }
            Self::Results {
                save,
                race,
                session,
                formula,
                json,
                dir,
            } => {
                let career = Career::open(&locate(&save, dir)?)?;
                let c = career.classification(race, session_of(&session)?, formula)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&c)?);
                } else {
                    println!("{} {} {} (F{})", c.track, c.season, c.session.label(), c.formula);
                    for e in &c.entries {
                        println!(
                            "{:>3} {:>5}  {:<24} {:<18} {:>3} pts{}{}",
                            e.pos,
                            e.driver,
                            e.name,
                            e.team_name,
                            e.points,
                            if e.dnf { "  DNF" } else { "" },
                            if c.fastest == Some(e.driver) {
                                "  fastest lap"
                            } else {
                                ""
                            }
                        );
                    }
                }
            }
            Self::Rewrite {
                save,
                race,
                session,
                order,
                formula,
                fastest,
                out,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let order = finishes(&order)?;
                let session = session_of(&session)?;
                match out {
                    Some(out) => {
                        if out.exists() {
                            bail!("{} is there already; --out writes a new file", out.display());
                        }
                        let mut career = Career::open(&path)?;
                        career.path = out;
                        let made = career.rewrite(race, session, formula, &order, fastest)?;
                        save_changes(root, &mut career, &made)?;
                    }
                    None => {
                        let mut career = Career::open(&path)?;
                        let made = career.rewrite(race, session, formula, &order, fastest)?;
                        write(root, &mut career, &made)?;
                    }
                }
            }
            Self::Standing {
                save,
                season,
                holder,
                points,
                team,
                formula,
                dir,
            } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                let made = career.set_standing(season, formula, team, holder, points)?;
                write(root, &mut career, &made)?;
            }
            Self::Export { save, db, dir } => {
                Career::open(&locate(&save, dir)?)?.export(&db)?;
                println!("wrote {}", db.display());
            }
            Self::Import { save, db, dir } => {
                let path = locate(&save, dir)?;
                let mut career = Career::open(&path)?;
                career.import(&db)?;
                write(root, &mut career, &[])?;
            }
            Self::Backups => {
                for b in saves::backups(root) {
                    println!("{}", b.display());
                }
            }
            Self::News(cmd) => news::run(cmd, root)?,
        }
        Ok(ExitCode::SUCCESS)
    }
}

fn session_of(text: &str) -> Result<Session> {
    Session::parse(text)
        .with_context(|| format!("{text} is not a session: race, sprint, feature, q1-q3, sq1-sq3"))
}

/// `3,1,2:dnf` as finishes.
fn finishes(order: &str) -> Result<Vec<Finish>> {
    order
        .split(',')
        .map(|part| {
            let part = part.trim();
            let (id, dnf) = match part.split_once(':') {
                Some((id, tag)) if tag.eq_ignore_ascii_case("dnf") => (id, true),
                Some(_) => bail!("{part}: a driver id, or id:dnf"),
                None => (part, false),
            };
            Ok(Finish {
                driver: id.parse().with_context(|| format!("{id} is not a driver id"))?,
                dnf,
            })
        })
        .collect()
}

fn weather_text(season: &[weather::Weekend]) -> String {
    let mut out = String::new();
    for w in season {
        let skies: Vec<String> = w
            .skies
            .iter()
            .map(|s| format!("{} {} {:.1}°C", s.slot.label(), s.label, s.temperature))
            .collect();
        out.push_str(&format!(
            "{:>4}  Round {:>2} {:<18} {}  {:<7} {}{}\n",
            w.race,
            w.round,
            w.track,
            w.date,
            w.format,
            skies.join(" | "),
            w.note.as_ref().map(|n| format!("  ({n})")).unwrap_or_default()
        ));
    }
    out
}

fn folder(dir: Option<PathBuf>) -> Result<PathBuf> {
    dir.or_else(saves::folder)
        .context("F1 Manager 2024's saves folder wasn't found; pass --dir <folder>")
}

/// A save named by its path, or by its name in the saves folder (`save0`, `autosave.sav`).
fn locate(save: &str, dir: Option<PathBuf>) -> Result<PathBuf> {
    let as_path = Path::new(save);
    if as_path.is_file() {
        return Ok(as_path.to_path_buf());
    }
    let dir = folder(dir)?;
    [dir.join(save), dir.join(format!("{save}.sav"))]
        .into_iter()
        .find(|p| p.is_file())
        .with_context(|| {
            format!(
                "no save {save} in {}; see swofty --game f1_manager_24 career list",
                dir.display()
            )
        })
}

/// A track named by its id, or by the name of one that can go on the current season's calendar.
fn track_id(career: &Career, track: &str) -> Result<i64> {
    if let Ok(id) = track.trim().parse() {
        return Ok(id);
    }
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let tracks = career.addable_tracks()?;
    tracks
        .iter()
        .find(|(_, name)| squash(name) == squash(track))
        .map(|(id, _)| *id)
        .with_context(|| {
            let names: Vec<&str> = tracks.iter().map(|(_, n)| n.as_str()).collect();
            format!(
                "{track} can't go on the calendar; these can: {}",
                names.join(", ")
            )
        })
}

/// A track a round can take, named by its id or its name.
fn choice_id(offer: &Offer, track: &str) -> Result<i64> {
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    offer
        .choices
        .iter()
        .find(|c| c.track.to_string() == track.trim() || squash(&c.name) == squash(track))
        .map(|c| c.track)
        .with_context(|| {
            let names: Vec<&str> = offer.choices.iter().map(|c| c.name.as_str()).collect();
            format!(
                "no round can take {track}; these tracks can go on one: {}",
                names.join(", ")
            )
        })
}

fn offer_text(offer: &Offer, customs: &[Custom]) -> String {
    let mut out = format!("{} calendar\n", offer.season);
    out.push_str(&format!(
        "{:>6} | {:>5} | {:10} | track\n",
        "race", "round", "date"
    ));
    for r in &offer.rounds {
        let fixed = r
            .fixed
            .as_deref()
            .map_or_else(String::new, |f| format!("  ({f})"));
        out.push_str(&format!(
            "{:>6} | {:>5} | {} | {}{fixed}\n",
            r.race,
            r.round,
            names::date(r.day),
            r.name
        ));
    }
    out.push_str("tracks a round can take:\n");
    for c in &offer.choices {
        let custom = c
            .custom
            .and_then(|i| customs.get(i))
            .map_or_else(String::new, |a| {
                format!(" (custom track of {} {})", a.addon_name, a.version)
            });
        let at = c
            .race
            .and_then(|race| offer.round(race))
            .map_or_else(String::new, |r| format!(", at round {}", r.round));
        out.push_str(&format!("{:>6} | {}{custom}{at}\n", c.track, c.name));
    }
    for p in &offer.prompts {
        let Some(c) = customs.get(p.custom) else {
            continue;
        };
        let fits = p.race.and_then(|race| offer.round(race)).map_or_else(
            || "no round can take it".to_owned(),
            |r| format!("it fits round {} (race {}, {})", r.round, r.race, r.name),
        );
        out.push_str(&format!("not in the career yet: {}; {fits}\n", c.track.name));
    }
    for race in &offer.unbacked {
        if let Some(r) = offer.round(*race) {
            out.push_str(&format!(
                "no track: round {} (race {}) is at the {} slot, which no track addon on fills; turn its addon on or swap the round\n",
                r.round, r.race, r.name
            ));
        }
    }
    out
}

/// Where an edit to a room's career goes once written: the room this data folder's launcher hosts.
struct RoomSend {
    client: std::sync::Arc<Client>,
    token: String,
    here: Here,
    path: PathBuf,
}

impl RoomSend {
    /// Checks, before anything is written, that `career` is the room's own save on the host's launcher.
    fn check(root: &Path, career: &Career, dir: Option<PathBuf>) -> Result<Self> {
        let token = sign_in::load(root)
            .context(
                "sign in to the launcher with this data folder first: a room's career goes with its sign-in",
            )?
            .token;
        let client =
            mp::load(root, &token).map_err(|e| anyhow!("the multiplayer module isn't ready: {}", e.why))?;
        let room = client
            .room()
            .context("this data folder's launcher is in no F1 Manager 2024 room")?;
        let key = career
            .meta()
            .map(|m| m.career_id)
            .context("the save has no career description")?;
        let slot = room
            .slot
            .as_deref()
            .map_or_else(String::new, |s| s.display().to_string());
        let path = std::path::absolute(&career.path)?;
        if !room.host_edits {
            bail!(
                "the multiplayer module here doesn't take the host's edits yet; update the launcher's modules first"
            );
        }
        match RoomCareer::of(Some(&room), &key, &path) {
            RoomCareer::Host => {}
            RoomCareer::Member => bail!("only the host can edit a room career"),
            RoomCareer::Copy => bail!(
                "{} is another save of room {}'s career; only the room's own save ({slot}) reaches the players",
                path.display(),
                room.code
            ),
            RoomCareer::Not => bail!(
                "{} isn't room {}'s career (its save is {slot})",
                path.display(),
                room.code
            ),
        }
        let saves = folder(dir)?;
        Ok(Self {
            client,
            here: Here::read(root, &saves, None),
            token,
            path,
        })
    }

    /// Sends the room's save, written with the changes `made`, to the room as the host's edit.
    fn send(&self, made: &[Change]) -> Result<()> {
        let summary = mp::edit_summary(made.iter().map(|c| c.label.as_str()));
        let room = self
            .client
            .career_edited(&self.token, &self.here, &self.path, &summary)
            .map_err(|e| anyhow!("the edit didn't reach the room: {e}"))?;
        println!("room {}: {}", room.code, room.status);
        Ok(())
    }
}

/// Writes a career that isn't the career of a room this data folder's launcher is in.
fn write(root: &Path, career: &mut Career, made: &[Change]) -> Result<()> {
    let key = career.meta().map(|m| m.career_id).unwrap_or_default();
    not_a_rooms(root, &key, &career.path)?;
    write_closed(root, career, made)
}

/// The save `slot` names, or the newest one, by its file name, once it is clear that it isn't the career of a room this
/// data folder's launcher is in.
fn own_slot(root: &Path, starter: &Starter, slot: Option<String>) -> Result<serde_json::Value> {
    let path = starter
        .slot(slot.map(serde_json::Value::String).as_ref())
        .map_err(|e| anyhow!(e))?;
    let key = saves::peek_meta(&path)
        .ok()
        .flatten()
        .map(|m| m.career_id)
        .unwrap_or_default();
    not_a_rooms(root, &key, &path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(serde_json::Value::String(name.into_owned()))
}

fn not_a_rooms(root: &Path, key: &str, path: &Path) -> Result<()> {
    match mp::room_of_save(root, key, &std::path::absolute(path)?) {
        Some(code) => bail!(
            "{} is the career of room {code}, which this data folder's launcher is in: its host edits it with career set or career edit and --room, or leave the room first",
            path.display()
        ),
        None => Ok(()),
    }
}

fn write_closed(root: &Path, career: &mut Career, made: &[Change]) -> Result<()> {
    if saves::game_running() {
        bail!(
            "close F1 Manager 2024 first: it keeps the career it has loaded and its next save would replace this one"
        );
    }
    save_changes(root, career, made)
}

fn save_changes(root: &Path, career: &mut Career, made: &[Change]) -> Result<()> {
    for c in made {
        match c.did {
            Did::Set => println!("{}: {} -> {}", c.label, c.before.text(), c.edit.value.text()),
            Did::Insert => println!("{}: added {} row {}", c.label, c.edit.table, c.edit.rowid),
            Did::Delete => println!("{}: took away {} row {}", c.label, c.edit.table, c.edit.rowid),
        }
    }
    match career.save(root)? {
        Some(backup) => println!("saved {} (backup {})", career.path.display(), backup.display()),
        None => println!("saved {}", career.path.display()),
    }
    Ok(())
}

/// A save in the list: its career type, whether it is a multiplayer room's, and where the career is.
fn list_line(l: &saves::Listed) -> String {
    let career = l.meta.as_ref().map_or_else(String::new, describe);
    let kind = l
        .career
        .as_ref()
        .map_or_else(String::new, |c| match c.addon.as_deref() {
            Some(addon) if !c.is_stock() => format!("{} ({addon})", c.name),
            _ => c.name.clone(),
        });
    let room = if l.room { "  [room career]" } else { "" };
    format!("{:12} {}  {kind}{room}  {career}", l.name, stamp(l.modified))
}

fn describe(m: &saves::Meta) -> String {
    format!(
        "{} {} · {} · {} · race {} of {}",
        m.first_name,
        m.last_name,
        names::spaced(&names::pretty(&m.team)),
        names::date(m.day),
        m.current_race,
        m.races_in_season
    )
}

fn stamp(secs: i64) -> String {
    let date = names::date(secs.div_euclid(86_400) + 25_569);
    let rem = secs.rem_euclid(86_400);
    format!("{date} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

fn view_text(view: &View) -> String {
    let mut out = format!("{} · {} rows\n", view.title, view.rows.len());
    let keys: Vec<String> = view
        .fields
        .iter()
        .map(|f| match (f.editable, f.proven) {
            (true, true) => format!("{}*", f.key),
            (true, false) => format!("{}?", f.key),
            (false, _) => f.key.clone(),
        })
        .collect();
    out.push_str(&format!("{:>6} | {:28} | {}\n", "id", "row", keys.join(" | ")));
    for r in &view.rows {
        let cells: Vec<&str> = r.cells.iter().map(|c| c.text.as_str()).collect();
        out.push_str(&format!("{:>6} | {:28} | {}\n", r.id, r.label, cells.join(" | ")));
    }
    out.push_str("* can be changed with career edit <save> <section> <id> <field> <value>\n");
    if view.fields.iter().any(|f| f.editable && !f.proven) {
        out.push_str("? can be changed the same way, but no box run has shown the game takes it yet\n");
    }
    let ops = view.row_ops;
    if ops.add || ops.remove {
        let what = match (ops.add, ops.remove) {
            (true, true) => "added (career add-row) and removed (career remove-row)",
            (true, false) => "added (career add-row)",
            _ => "removed (career remove-row)",
        };
        let proven = match ops.proven {
            true => "",
            false => ", not shown in a box run yet",
        };
        out.push_str(&format!("rows can be {what}{proven}\n"));
    }
    for c in &view.children {
        out.push_str(&format!(
            "list {} under each row: --section {}/{}/<id>\n",
            c.title, view.id, c.key
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_times_read_as_utc() {
        assert_eq!(stamp(0), "1970-01-01 00:00");
        assert_eq!(stamp(1_765_500_000), "2025-12-12 00:40");
    }

    #[test]
    fn the_list_marks_a_rooms_career_and_only_that() {
        let mut l = saves::Listed {
            path: PathBuf::from("save4.sav"),
            name: "save4".into(),
            modified: 0,
            size: 1,
            meta: None,
            career: None,
            room: true,
        };
        assert!(list_line(&l).contains("[room career]"));
        l.room = false;
        assert!(list_line(&l).starts_with("save4") && !list_line(&l).contains("room"));
    }

    #[test]
    fn start_and_release_leave_the_save_of_the_room_the_launcher_is_in_alone() {
        let dir = std::env::temp_dir().join(format!("swofty-cli-room-start-{}", std::process::id()));
        let mp = dir.join("games/f1_manager_24/mp");
        let saves = dir.join("saves");
        std::fs::create_dir_all(&mp).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        for name in ["save4.sav", "save5.sav"] {
            std::fs::write(saves.join(name), b"a save").unwrap();
        }
        std::fs::write(
            mp.join("room.json"),
            serde_json::json!({ "code": "F1-ABC123", "slot": saves.join("save4.sav") }).to_string(),
        )
        .unwrap();
        let starter = Starter::at(
            &dir,
            Place {
                saves: Some(saves.clone()),
                volta: None,
            },
        );
        for named in ["4", "save4", "save4.sav"] {
            let why = own_slot(&dir, &starter, Some(named.into())).unwrap_err();
            assert!(why.to_string().contains("F1-ABC123"), "{named}: {why}");
        }
        assert_eq!(own_slot(&dir, &starter, Some("5".into())).unwrap(), "save5.sav");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_write_into_the_career_of_the_room_the_launcher_is_in_is_refused() {
        let dir = std::env::temp_dir().join(format!("swofty-cli-room-save-{}", std::process::id()));
        let mp = dir.join("games/f1_manager_24/mp");
        std::fs::create_dir_all(&mp).unwrap();
        let slot = dir.join("save4.sav");
        std::fs::write(
            mp.join("room.json"),
            serde_json::json!({ "code": "F1-ABC123", "slot": slot, "career_key": "K1" }).to_string(),
        )
        .unwrap();
        let why = not_a_rooms(&dir, "K1", &slot).unwrap_err().to_string();
        assert!(why.contains("F1-ABC123") && why.contains("--room"), "{why}");
        assert!(not_a_rooms(&dir, "K2", &dir.join("save5.sav")).is_ok());
        std::fs::remove_file(mp.join("room.json")).unwrap();
        assert!(not_a_rooms(&dir, "K1", &slot).is_ok(), "the room was left");
        std::fs::remove_dir_all(&dir).ok();
    }
}
