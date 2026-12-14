//! F1 Manager 2024 multiplayer end to end against a real room server, without the game. A host and a member, each
//! with a data folder and a saves folder of their own, play a round of a shared career through the
//! `mp-f1m-launcher` module, which each opens the way the launcher does (`games::f1_manager_24::multiplayer`): the
//! host opens a room from the new career the game just made (F1M_MP_E2E_SAVE must be a fresh one), the member joins and picks a team, changes their team in the save with the
//! career editor and syncs, the host's module merges the change when the room's websocket says it arrived, and the
//! member's takes the new version the same way. The saves the modules write go through this launcher's save
//! container, and are checked the way the game reads them.
//!
//! It needs a debug build of the module (unsigned, as a debug launcher takes it from `SWOFTY_MODULE_MP_F1M_LAUNCHER`),
//! a room server with the dev sign-in on this computer and a copy of a real career save, never a save in the game's
//! own folder:
//!
//! ```text
//! SWOFTY_MODULE_MP_F1M_LAUNCHER=<server repo target>/debug/libswofty_f1m_mp_launcher.so \
//! F1M_MP_E2E_SERVER=http://127.0.0.1:18571 F1M_MP_E2E_SAVE=/tmp/e2e/save1.sav F1M_MP_E2E_DIR=/tmp/e2e/work \
//!     cargo nextest run -p swofty-core --test f1m_mp_e2e --run-ignored only
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use md5::Digest as _;
use serde_json::{Value, json};
use swofty_core::games::f1_manager_24::career::Career;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Client, Here, Link, Live, Plays, Room};
use swofty_core::games::f1_manager_24::saves::{self, Meta};
use swofty_core::online::modules;

/// How long the watcher waits between syncs when no notice came: a sync well within it was woken by a notice.
const FALLBACK: Duration = Duration::from_secs(300);

fn env(name: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("{name} is not set: see the top of this file"))
}

struct Account {
    id: String,
    name: String,
    token: String,
}

/// Signs in with the room server's dev sign-in, which only a server on this computer started with `--dev-auth` has.
fn sign_in(server: &str, member: bool) -> Account {
    let url = match member {
        true => format!("{server}/v1/auth/dev/token?as=member"),
        false => format!("{server}/v1/auth/dev/token"),
    };
    let text = ureq::post(&url)
        .send_empty()
        .unwrap_or_else(|e| panic!("{url}: {e}"))
        .body_mut()
        .read_to_string()
        .unwrap();
    let got: Value = serde_json::from_str(&text).unwrap();
    let field = |p: &str| got.pointer(p).and_then(Value::as_str).unwrap().to_owned();
    Account {
        id: field("/user/id"),
        name: field("/user/name"),
        token: field("/token"),
    }
}

/// A room of F1 25, which a launcher from before F1 Manager 2024 rooms makes: no game in its settings.
fn f1_25_room(server: &str, a: &Account) -> String {
    let text = ureq::post(&format!("{server}/v1/mp/lobbies"))
        .header("Authorization", &format!("Bearer {}", a.token))
        .header("X-Swofty-Room", "4")
        .header("Content-Type", "application/json")
        .send(json!({ "name": "An F1 25 room" }).to_string())
        .unwrap()
        .body_mut()
        .read_to_string()
        .unwrap();
    let got: Value = serde_json::from_str(&text).unwrap();
    got.pointer("/lobby/code")
        .and_then(Value::as_str)
        .unwrap()
        .to_owned()
}

/// The server's record of the career `id`, as its owner reads it.
fn career_doc(server: &str, a: &Account, id: &str) -> Value {
    let text = ureq::get(&format!("{server}/v1/mp/careers/{id}?game={}", mp::GAME))
        .header("Authorization", &format!("Bearer {}", a.token))
        .header("X-Swofty-Room", "4")
        .call()
        .unwrap()
        .body_mut()
        .read_to_string()
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The career save the server keeps for the career `id`.
fn career_save(server: &str, a: &Account, id: &str) -> Vec<u8> {
    ureq::get(&format!("{server}/v1/mp/careers/{id}/save?game={}", mp::GAME))
        .header("Authorization", &format!("Bearer {}", a.token))
        .header("X-Swofty-Room", "4")
        .header("Accept-Encoding", "identity")
        .call()
        .unwrap()
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .unwrap()
}

fn leave_room(server: &str, a: &Account, code: &str) {
    ureq::post(&format!("{server}/v1/mp/lobbies/{code}/leave"))
        .header("Authorization", &format!("Bearer {}", a.token))
        .header("X-Swofty-Room", "4")
        .send_empty()
        .unwrap();
}

/// One player's computer: the launcher's data folder with the module opened for it, the game's saves folder and the
/// player's sign-in.
struct Pc {
    root: PathBuf,
    saves: PathBuf,
    client: Client,
    account: Account,
}

impl Pc {
    fn new(dir: &Path, name: &str, server: &str, account: Account) -> Self {
        let (root, saves) = (dir.join(name).join("data"), dir.join(name).join("SaveGames"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let module = modules::local(mp::MODULE)
            .expect(
                "SWOFTY_MODULE_MP_F1M_LAUNCHER names a debug build of the module: see the top of this file",
            )
            .unwrap();
        let client = Client::open(&module, &root, server).unwrap();
        Self {
            root,
            saves,
            client,
            account,
        }
    }

    fn here(&self) -> Here {
        Here {
            saves: self.saves.clone(),
            ..Here::default()
        }
    }

    fn token(&self) -> &str {
        &self.account.token
    }

    fn room(&self) -> Room {
        self.client.room().expect("a room")
    }

    fn live(&self) -> Live {
        self.client.live()
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.saves)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256(bytes: &[u8]) -> String {
    hex(&sha2::Sha256::digest(bytes))
}

fn meta(path: &Path) -> Meta {
    saves::read(path).unwrap().meta().unwrap()
}

/// The career database of the save at `path`, in a file of its own.
fn database(path: &Path, dir: &Path) -> rusqlite::Connection {
    let file = dir.join(format!("{}.db", sha256(path.to_string_lossy().as_bytes())));
    std::fs::write(&file, saves::read(path).unwrap().db).unwrap();
    rusqlite::Connection::open(&file).unwrap()
}

/// The rows pointing at nothing in the career database `db`, counted by table and the table they point at.
fn broken_links(db: &rusqlite::Connection) -> BTreeMap<(String, String), usize> {
    let mut out = BTreeMap::new();
    let mut check = db.prepare("PRAGMA foreign_key_check").unwrap();
    let rows = check
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(2)?)))
        .unwrap();
    for row in rows {
        *out.entry(row.unwrap()).or_insert(0) += 1;
    }
    out
}

/// Checks the save at `path` the way the game reads it: its MetaData's checksum is the md5 of the career database
/// and each backup block's the md5 of the older copy it describes, and the database passes SQLite's integrity
/// check. Gives what it has pointing at nothing that the career it came from (`before`) didn't, which the test
/// reports at its end, after the rest of the round ran.
fn sound(path: &Path, dir: &Path, before: &BTreeMap<(String, String), usize>) -> Vec<String> {
    let save = saves::read(path).unwrap();
    let said = |name: &str, index: i32| {
        save.gvas
            .get(name, index)
            .and_then(|p| p.field("Checksum"))
            .and_then(|v| v.str())
            .unwrap_or_default()
            .to_owned()
    };
    let md5 = |bytes: &[u8]| hex(&md5::Md5::digest(bytes));
    assert_eq!(said("MetaData", 0), md5(&save.db), "{}", path.display());
    assert_eq!(said("m_metadataBackup", 0), md5(&save.older[0]));
    assert_eq!(said("m_metadataBackup", 1), md5(&save.older[1]));
    let db = database(path, dir);
    let check: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(check, "ok", "{}", path.display());
    broken_links(&db)
        .into_iter()
        .filter(|(k, n)| *n > before.get(k).copied().unwrap_or(0))
        .map(|((table, parent), n)| {
            let had = before.get(&(table.clone(), parent.clone())).copied().unwrap_or(0);
            format!(
                "{}: {n} rows of {table} point at no {parent} (the career had {had})",
                path.display()
            )
        })
        .collect()
}

/// The manager's team in the save at `path`, and the manager's first name.
fn manager(path: &Path, dir: &Path) -> (i64, String) {
    database(path, dir)
        .query_row("SELECT TeamID, FirstName FROM Player", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
}

/// The race seat and car number of each of `drivers` in the save at `path`.
fn seats(path: &Path, dir: &Path, drivers: &[i64]) -> Vec<(i64, i64, i64)> {
    let db = database(path, dir);
    drivers
        .iter()
        .map(|d| {
            db.query_row(
                "SELECT c.StaffID, c.PosInTeam, d.AssignedCarNumber FROM Staff_Contracts c \
                 JOIN Staff_DriverData d ON d.StaffID = c.StaffID WHERE c.StaffID = ?1 AND c.ContractType = 0",
                [d],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
        })
        .collect()
}

/// The two race drivers of the team `team`, car 1 first.
fn race_drivers(path: &Path, dir: &Path, team: i64) -> [i64; 2] {
    let db = database(path, dir);
    let found: Vec<i64> = db
        .prepare(
            "SELECT c.StaffID FROM Staff_Contracts c JOIN Staff_GameData g ON g.StaffID = c.StaffID \
             WHERE c.TeamID = ?1 AND c.ContractType = 0 AND g.StaffType = 0 AND c.PosInTeam IN (1, 2) \
             ORDER BY c.PosInTeam",
        )
        .unwrap()
        .query_map([team], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    [found[0], found[1]]
}

fn wait_for(what: &str, limit: Duration, mut done: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < limit,
            "timed out after {limit:?} waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    start.elapsed()
}

fn settled(pc: &Pc, at_least: u64) -> bool {
    let live = pc.live();
    live.syncs >= at_least && !live.busy
}

#[test]
#[ignore = "needs a room server with the dev sign-in and a copy of a real career save: see the top of this file"]
fn a_round_of_a_shared_career_on_the_room_server() {
    let server = env("F1M_MP_E2E_SERVER");
    let source = PathBuf::from(env("F1M_MP_E2E_SAVE"));
    let dir = PathBuf::from(env("F1M_MP_E2E_DIR"));
    let scratch = dir.join("db");
    std::fs::create_dir_all(&scratch).unwrap();
    let links = broken_links(&database(&source, &scratch));
    let mut problems = Vec::new();
    let (host, member) = (sign_in(&server, false), sign_in(&server, true));
    let h = Pc::new(&dir, "host", &server, host);
    let m = Pc::new(&dir, "member", &server, member);

    let race = f1_25_room(&server, &h.account);
    assert_eq!(
        m.client.plays(m.token(), &race),
        Plays::Other,
        "a link to an F1 25 room opens F1 25's join"
    );
    leave_room(&server, &h.account, &race);
    eprintln!("link to F1 25 room {race}: F1 25's join");

    let mine = h.saves.join("save0.sav");
    std::fs::copy(&source, &mine).unwrap();
    let room = h
        .client
        .create_new(h.token(), &h.account.id, &h.here(), &mine, None, false)
        .unwrap();
    let id = room.career.clone().expect("the career is shared");
    let slot_h = room.slot.clone().unwrap();
    assert!(room.host && room.version == 1, "{room:?}");
    assert_eq!(slot_h, mine, "the game's new slot is the room's slot");
    let original = std::fs::read(&slot_h).unwrap();
    let doc = career_doc(&server, &h.account, &id);
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["save"]["sha256"], sha256(&original));
    assert_eq!(
        career_save(&server, &h.account, &id),
        original,
        "the server keeps the host's bytes"
    );
    problems.extend(sound(&slot_h, &scratch, &links));
    let started = meta(&slot_h);
    let host_team = started.team_id;
    eprintln!(
        "host: room {} career {id} version 1 from {} (team {host_team}, day {}) in {}",
        room.code,
        source.display(),
        started.day,
        slot_h.display()
    );

    h.client.live_start(h.token(), &h.here()).unwrap();
    wait_for("the host's live link", Duration::from_secs(20), || {
        h.live().link == Some(Link::Live)
    });
    wait_for("the host's first sync", Duration::from_secs(30), || {
        settled(&h, 1)
    });

    assert_eq!(
        m.client.plays(m.token(), &room.code),
        Plays::Manager,
        "a link to an F1 Manager 2024 room opens its team pick"
    );
    let look = m.client.look(m.token(), &m.here(), &room.code).unwrap();
    assert!(look.shared && look.problems.is_empty(), "{look:?}");
    assert_eq!(look.choices.len(), 10, "{look:?}");
    assert!(
        look.choices
            .iter()
            .any(|c| c.team == host_team && c.taken.is_some()),
        "{look:?}"
    );
    let team = look.choices.iter().find(|c| c.taken.is_none()).unwrap().team;
    let joined = m
        .client
        .join(
            m.token(),
            &m.account.id,
            &m.account.name,
            &m.here(),
            &room.code,
            team,
        )
        .unwrap();
    let slot_m = joined.slot.clone().expect("the member's seated save");
    assert_eq!(joined.version, 1, "{joined:?}");
    assert_eq!(slot_m, m.saves.join("save0.sav"));
    assert_eq!(
        m.files(),
        ["save0.sav"],
        "nothing else is written in the member's saves"
    );
    let seated = meta(&slot_m);
    assert_eq!(
        (seated.career_id.as_str(), seated.day, seated.team_id),
        (started.career_id.as_str(), started.day, team)
    );
    assert_eq!(manager(&slot_m, &scratch), (team, "player".to_owned()));
    problems.extend(sound(&slot_m, &scratch, &links));
    eprintln!(
        "member: joined with team {team}, seated save {} ({})",
        slot_m.display(),
        joined.status
    );

    m.client.live_start(m.token(), &m.here()).unwrap();
    wait_for("the member's live link", Duration::from_secs(20), || {
        m.live().link == Some(Link::Live)
    });
    wait_for("the member's first sync", Duration::from_secs(30), || {
        settled(&m, 1)
    });

    let [a, b] = race_drivers(&slot_m, &scratch, team);
    let before = seats(&slot_m, &scratch, &[a, b]);
    let mut career = Career::open(&slot_m).unwrap();
    let changes = career.swap_seats(a, b).unwrap();
    career.save(&m.root).unwrap();
    let swapped = vec![(a, before[1].1, before[1].2), (b, before[0].1, before[0].2)];
    assert_eq!(seats(&slot_m, &scratch, &[a, b]), swapped);
    eprintln!(
        "member: swapped drivers {a} and {b} of team {team} ({} cells): {before:?} -> {swapped:?}",
        changes.len()
    );

    let (host_syncs, member_syncs) = (h.live().syncs, m.live().syncs);
    m.client.want().unwrap();
    let sent = wait_for("the member's copy on the server", Duration::from_secs(30), || {
        career_doc(&server, &h.account, &id)["members"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| x["user_id"] == m.account.id.as_str() && x["save"]["base_version"] == 1)
    });
    let took = wait_for("the host's merge", Duration::from_secs(60), || {
        h.room().version == 2
    });
    assert!(h.live().syncs > host_syncs);
    assert!(
        took < FALLBACK / 10,
        "the host synced {took:?} after the member's copy arrived: its websocket notice woke it, not the timer"
    );
    let merged = h.room();
    eprintln!(
        "member sent its copy in {sent:?}; the host merged {took:?} later: {}",
        merged.status
    );
    assert!(merged.status.contains("sent version 2"), "{}", merged.status);
    assert_eq!(
        seats(&slot_h, &scratch, &[a, b]),
        swapped,
        "the member's change is in the host's career"
    );
    assert_eq!(manager(&slot_h, &scratch).0, host_team);
    assert_eq!(meta(&slot_h).team_id, host_team);
    problems.extend(sound(&slot_h, &scratch, &links));
    let doc = career_doc(&server, &h.account, &id);
    assert_eq!(doc["version"], 2);
    assert_eq!(
        doc["save"]["sha256"],
        sha256(&std::fs::read(&slot_h).unwrap()),
        "the server has the host's merged save"
    );
    assert_eq!(h.files(), ["save0.sav"]);

    let pulled = wait_for("the member's pull", Duration::from_secs(60), || {
        m.room().version == 2
    });
    assert!(m.live().syncs > member_syncs + 1);
    assert!(
        pulled < FALLBACK / 10,
        "the career_saved notice woke the member's launcher"
    );
    let back = m.room();
    eprintln!("the member took version 2 {pulled:?} later: {}", back.status);
    assert_eq!(seats(&slot_m, &scratch, &[a, b]), swapped);
    assert_eq!(manager(&slot_m, &scratch), (team, "player".to_owned()));
    assert_eq!(meta(&slot_m).team_id, team);
    problems.extend(sound(&slot_m, &scratch, &links));
    assert_eq!(m.files(), ["save0.sav"]);

    m.client.live_stop();
    h.client.live_stop();
    m.client.leave(m.token()).unwrap();
    h.client.leave(h.token()).unwrap();
    for p in &problems {
        eprintln!("problem: {p}");
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
