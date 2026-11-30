//! `swofty --game overcooked_2 levels ...`: the custom levels players uploaded, the ones made in the editor here,
//! and Play in game.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use swofty_core::games::overcooked_2::inbox::{self, Command};
use swofty_core::games::overcooked_2::levels::addons::{self as level_addons, LevelAddon};
use swofty_core::games::overcooked_2::levels::api::{Client, Level, Sort};
use swofty_core::games::overcooked_2::levels::{self, Local, Origin, Store, package};

use crate::commands::{Execute, Invocation};

#[derive(Subcommand)]
pub(crate) enum LevelsCommand {
    #[command(about = "List the levels players uploaded")]
    List {
        #[arg(long, help = "Only the levels whose name, description or author has this")]
        search: Option<String>,
        #[arg(long, value_parser = parse_sort, help = "new, plays or stars")]
        sort: Option<Sort>,
        #[arg(long, help = "Print the server's answer as JSON")]
        json: bool,
    },
    #[command(about = "List the levels made in the editor on this computer, then the downloaded ones")]
    Mine,
    #[command(about = "Download a level from the server into levels/downloaded/<id>")]
    Download { id: String },
    #[command(
        about = "Upload a level folder (or the id of a level made here) with the launcher's Discord sign-in"
    )]
    Upload { level: String },
    #[command(
        about = "Play a level (an id or a folder) in the running game, or start the game with it; downloads it first when needed"
    )]
    Play {
        level: String,
        #[arg(
            long,
            help = "Game folder (default: the copy the launcher plays, else the first one found)"
        )]
        game_dir: Option<PathBuf>,
        #[command(flatten)]
        how: crate::commands::play::HowArgs,
    },
    #[command(about = "Delete a level you uploaded from the server")]
    Delete { id: String },
}

fn parse_sort(s: &str) -> Result<Sort, String> {
    Sort::parse(s).ok_or_else(|| format!("{s} is not a sort: new, plays or stars"))
}

impl Execute for LevelsCommand {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        let game = invocation.game;
        if !game.caps().levels {
            bail!(
                "{} has no custom levels; levels are for Overcooked 2: swofty --game overcooked_2 levels",
                game.info.name
            );
        }
        let root = &invocation.store.root;
        let store = Store::new(root);
        let client = Client::here(root);
        match self {
            Self::List { search, sort, json } => {
                let levels = client.list(search.as_deref(), sort)?;
                match json {
                    true => println!("{}", serde_json::to_string_pretty(&levels)?),
                    false => print!("{}", list(&levels, &client.base)),
                }
            }
            Self::Mine => print!("{}", mine(&store)),
            Self::Download { id } => {
                let local = download(&client, &store, &id)?;
                println!(
                    "downloaded {} v{} to {}",
                    local.id(),
                    local.envelope.version,
                    local.dir.display()
                );
            }
            Self::Upload { level } => {
                if !client.signed_in() {
                    bail!(
                        "sign in with Discord in Swofty Launcher first (the account button in the top right); levels upload with that sign-in"
                    );
                }
                let dir = level_dir(&store, &level)
                    .with_context(|| format!("{level} is not a level folder or a level made here"))?;
                let (envelope, zip) = package::pack(&dir)?;
                published(invocation, &envelope.addons)?;
                let uploaded = client.upload(&zip)?;
                println!(
                    "uploaded {} v{} {} ({} bytes)",
                    uploaded.id(),
                    uploaded.envelope.version,
                    envelope.name,
                    zip.len()
                );
            }
            Self::Play { level, game_dir, how } => play(invocation, &client, &store, &level, game_dir, how)?,
            Self::Delete { id } => {
                client.delete(&id)?;
                println!("deleted {id} from {}", client.base);
            }
        }
        Ok(ExitCode::SUCCESS)
    }
}

fn list(levels: &[Level], base: &str) -> String {
    if levels.is_empty() {
        return format!("no levels uploaded to {base} yet\n");
    }
    let mut out = format!(
        "{:12} {:>4} {:>6} {:>9}  {}\n",
        "id", "ver", "plays", "downloads", "name"
    );
    for l in levels {
        let e = &l.envelope;
        out.push_str(&format!(
            "{:12} {:>4} {:>6} {:>9}  {} by {} ({}, {}-{} players)\n",
            e.id,
            e.version,
            l.plays,
            l.downloads,
            e.name,
            l.author(),
            e.kitchen(),
            e.players.min,
            e.players.max
        ));
        out.push_str(&needs_line(&e.addons));
    }
    out
}

/// `  needs Taco Stand 1.0.0, ...` under a level that lists addons.
fn needs_line(addons: &[LevelAddon]) -> String {
    match addons.is_empty() {
        true => String::new(),
        false => format!(
            "{:12} needs {}\n",
            "",
            addons
                .iter()
                .map(|a| format!("{} {}", a.label(), a.version))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Refuses an upload whose addons the registry doesn't publish at the versions the level lists.
fn published(invocation: &Invocation, addons: &[LevelAddon]) -> Result<()> {
    if addons.is_empty() {
        return Ok(());
    }
    let root = &invocation.store.root;
    let shelf = invocation.game.addons.context("this game has no addons")?;
    let listed = swofty_core::catalog::fetch_feed(root, &shelf.feed(root))
        .map_err(|e| anyhow::anyhow!("checking the level's addons against the registry: {e}"))?;
    let missing = level_addons::unpublished(addons, &listed, &|id| {
        swofty_core::catalog::fetch_one(root, id).ok()
    });
    if !missing.is_empty() {
        bail!(
            "every addon a level lists has to be published in the registry first: {}",
            missing.join("; ")
        );
    }
    Ok(())
}

/// Refuses to play a level whose addons aren't all installed and on.
fn addons_ready(invocation: &Invocation, envelope: &levels::Envelope) -> Result<()> {
    if envelope.addons.is_empty() {
        return Ok(());
    }
    let root = &invocation.store.root;
    let shelf = invocation.game.addons.context("this game has no addons")?;
    let needs = level_addons::needs(&envelope.addons, &shelf.list(root).addons);
    let missing = level_addons::missing_text(&needs);
    if !missing.is_empty() {
        bail!(
            "{} needs addons that aren't installed and on: {}. Install them from Discover in Swofty Launcher, or turn them on with: swofty --game {} addons enable <id>",
            envelope.name,
            missing.join(", "),
            invocation.game.info.id
        );
    }
    Ok(())
}

fn mine(store: &Store) -> String {
    let (local, unreadable) = store.read();
    let mut out = String::new();
    if local.is_empty() && unreadable.is_empty() {
        out.push_str(&format!(
            "no levels in {}; make one in the game: MODS > LEVEL EDITOR\n",
            store.dir.display()
        ));
    }
    for l in &local {
        let e = &l.envelope;
        let origin = match l.origin {
            Origin::Mine => "mine",
            Origin::Downloaded => "downloaded",
        };
        out.push_str(&format!(
            "{:12} v{:<4} {origin:10} {} ({}, {}-{} players)  {}\n",
            e.id,
            e.version,
            e.name,
            e.kitchen(),
            e.players.min,
            e.players.max,
            l.dir.display()
        ));
        out.push_str(&needs_line(&e.addons));
    }
    for u in &unreadable {
        out.push_str(&format!("{:12} {:5} {:10} {}\n", u.id, "?", "unusable", u.reason));
    }
    out
}

/// The level folder `level` names: a folder, or the id of a level on this computer.
fn level_dir(store: &Store, level: &str) -> Option<PathBuf> {
    let path = Path::new(level);
    if path.join(levels::LEVEL_FILE).is_file() {
        return Some(path.to_path_buf());
    }
    store.find(level).map(|l| l.dir)
}

fn download(client: &Client, store: &Store, id: &str) -> Result<Local> {
    if !levels::valid_id(id) {
        bail!("{id:?} is not a level id: 12 lowercase hex characters");
    }
    let level = client.get(id)?;
    let zip = client.download(&level)?;
    Ok(store.install(&zip, Some(id))?)
}

fn play(
    invocation: &Invocation,
    client: &Client,
    store: &Store,
    level: &str,
    game_dir: Option<PathBuf>,
    how: crate::commands::play::HowArgs,
) -> Result<()> {
    let game = invocation.game;
    let root = &invocation.store.root;
    let dir = match level_dir(store, level) {
        Some(dir) => dir,
        None if levels::valid_id(level) => download(client, store, level)?.dir,
        None => bail!("{level} is not a level folder or a level id"),
    };
    let envelope = levels::read(&dir)?;
    addons_ready(invocation, &envelope)?;
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    let launch = game.launch.context("this game has no Play")?;
    if let Some(session) = launch.running_session(root) {
        let sent = inbox::send(&session, &Command::PlayLevel { dir: dir.clone() })?;
        println!("sent {} to the running game ({})", envelope.name, sent.display());
        return Ok(());
    }
    let copy = match game_dir {
        Some(dir) => dir,
        None => crate::commands::play::copy(invocation, game)?,
    };
    let started = crate::commands::play::start(invocation, launch, &copy, Some(&dir), how)
        .with_context(|| format!("starting {} with {}", game.info.name, envelope.name))?;
    crate::commands::usage::report_in_background(invocation, started.pid(), &copy);
    println!(
        "started {} (pid {}) to play {}",
        game.info.name,
        started.game_pid(),
        envelope.name
    );
    println!("session {}", started.session.display());
    Ok(())
}
