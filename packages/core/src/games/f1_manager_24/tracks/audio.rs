//! The audio scene manager, `Audio/Components/BP_AC_AudioSceneManager`, which loads a track's pass-by sound banks (the
//! cars on the trackside and TV cameras) from tables keyed by the track. A level the stock game doesn't know loads no
//! bank, so its cars are silent there. A slot built from a base track gets the base's entries in all of them:
//!
//! - the default object holds the tables: five maps from the level's name (`Bahrain`, `GillesVilleneuve`) to a bank,
//!   and one from `ERaceTrack` to the struct of banks. An entry's value is copied byte for byte from the base's, so
//!   its object references keep pointing at the base's banks;
//! - `GetTrackEnumFromLevelName` holds the map from a level's name (`Lvl_Bahrain`) to its `ERaceTrack` as a literal in
//!   its bytecode, where each entry is a string and a byte constant. Adding entries moves what comes after them, so
//!   the jumps that land after the entries are moved with it.
//!
//! The export's layout isn't in the game's mappings (the class is a Blueprint), so the tables are found by their shape
//! and the bytecode is walked instruction by instruction; either the walk comes out at exactly the sizes the function
//! states or nothing is changed.

use swofty_formats::unreal::zen::Package;

use super::Slot;
use crate::{Error, Result};

pub const SCENE_MANAGER: &str = "F1Manager24/Content/Audio/Components/BP_AC_AudioSceneManager.uasset";

const DEFAULTS: &str = "Default__BP_AC_AudioSceneManager_C";
const LEVEL_FUNCTION: &str = "GetTrackEnumFromLevelName";
const LEVEL_PREFIX: &str = "Lvl_";
const ENUM_KEY: &str = "ERaceTrack::";
/// The most entries a table can say it has, and the longest a level name is.
const MAX_ENTRIES: usize = 512;
const MAX_NAME: usize = 64;
/// The bytes of a map entry's value in the string-keyed tables: an object reference.
const REFERENCE: usize = 4;

/// A slot the scene manager is to know, and the base whose entries it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Job {
    id: u32,
    track: String,
    base_track: String,
    level: String,
    base_level: String,
}

fn jobs(pairs: &[(&Slot, &Slot)], levels: &[(&Slot, &str)]) -> Result<Vec<Job>> {
    let mut jobs: Vec<Job> = Vec::new();
    let mut sorted: Vec<&(&Slot, &Slot)> = pairs.iter().filter(|(s, b)| s != b).collect();
    sorted.sort_by_key(|(s, _)| s.id);
    for (slot, base) in sorted {
        if jobs.iter().any(|j| j.id == slot.id) {
            continue;
        }
        let own = levels.iter().find(|(s, _)| **s == **slot).map(|(_, l)| *l);
        let level = own.map_or_else(
            || format!("{LEVEL_PREFIX}{}", slot.folder),
            |l| l.rsplit('/').next().unwrap_or(l).to_owned(),
        );
        if u8::try_from(slot.id).is_err() {
            return Err(Error::Other(format!("{} has no byte-sized id", slot.name)));
        }
        jobs.push(Job {
            id: slot.id,
            track: slot.name.to_owned(),
            base_track: base.name.to_owned(),
            level,
            base_level: format!("{LEVEL_PREFIX}{}", base.folder),
        });
    }
    Ok(jobs)
}

impl Job {
    fn short(&self) -> &str {
        self.level.strip_prefix(LEVEL_PREFIX).unwrap_or(&self.level)
    }

    fn base_short(&self) -> &str {
        self.base_level
            .strip_prefix(LEVEL_PREFIX)
            .unwrap_or(&self.base_level)
    }
}

fn int(data: &[u8], at: usize) -> Option<i32> {
    data.get(at..at + 4)
        .map(|b| i32::from_le_bytes(b.try_into().expect("4 bytes")))
}

fn wrong(what: &str) -> Error {
    Error::Other(format!(
        "the export isn't laid out as the game's audio scene manager: {what}"
    ))
}

/// `BP_AC_AudioSceneManager` with each slot of `pairs` past the base's own track given its base's entries in every
/// table, and the slots' levels known to `GetTrackEnumFromLevelName`. `levels` names the persistent level of a slot
/// that has one of its own. A slot whose entries are in already is left as it is, so building again changes nothing.
pub fn scene_manager(stock: &[u8], pairs: &[(&Slot, &Slot)], levels: &[(&Slot, &str)]) -> Result<Vec<u8>> {
    let jobs = jobs(pairs, levels)?;
    if jobs.is_empty() {
        return Ok(stock.to_vec());
    }
    let zen = Package::parse(stock)?;
    let find = |name: &str| {
        zen.exports()
            .iter()
            .position(|e| e.name == name)
            .ok_or_else(|| wrong(&format!("no {name}")))
    };
    let (defaults, function) = (find(DEFAULTS)?, find(LEVEL_FUNCTION)?);
    let mut names = zen.names.clone();
    let new_defaults = add_defaults(zen.export_data(defaults)?, &mut names, &jobs)?;
    let new_function = add_levels(zen.export_data(function)?, &jobs)?;
    if new_defaults.is_none() && new_function.is_none() {
        return Ok(stock.to_vec());
    }
    let mut bytes = if names.len() == zen.names.len() {
        stock.to_vec()
    } else {
        zen.with_names(&names)?
    };
    for (export, new) in [(defaults, new_defaults), (function, new_function)] {
        if let Some(new) = new {
            bytes = Package::parse(&bytes)?.replace_export(export, &new)?;
        }
    }
    Ok(bytes)
}

/// A map in the default object: where its entry count is, where its entries start and end, and each entry's start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Table {
    count: usize,
    end: usize,
    starts: Vec<usize>,
    stride: Option<usize>,
}

fn level_key(data: &[u8], at: usize) -> Option<(&str, usize)> {
    let len = usize::try_from(int(data, at)?).ok()?;
    let bytes = data.get(at + 4..at + 4 + len.checked_sub(1)?.min(MAX_NAME + 1))?;
    let end = at + 4 + len;
    let text = std::str::from_utf8(bytes).ok()?;
    let ok = (2..=MAX_NAME + 1).contains(&len)
        && data.get(end - 1) == Some(&0)
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    ok.then_some((text, end))
}

/// The maps from a level's name to a reference, in order.
fn string_tables(data: &[u8]) -> Vec<(Table, Vec<String>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let Some(n) = (int(data, at) == Some(0))
            .then(|| int(data, at + 4))
            .flatten()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MAX_ENTRIES).contains(n))
        else {
            at += 1;
            continue;
        };
        let mut pos = at + 8;
        let mut starts = Vec::new();
        let mut keys = Vec::new();
        let mut whole = true;
        for _ in 0..n {
            let Some((key, end)) = level_key(data, pos) else {
                whole = false;
                break;
            };
            starts.push(pos);
            keys.push(key.to_owned());
            pos = end + REFERENCE;
            if pos > data.len() {
                whole = false;
                break;
            }
        }
        if whole {
            out.push((
                Table {
                    count: at + 4,
                    end: pos,
                    starts,
                    stride: None,
                },
                keys,
            ));
            at = pos;
        } else {
            at += 1;
        }
    }
    out
}

fn track_key(data: &[u8], names: &[String], at: usize) -> Option<String> {
    let index = usize::try_from(int(data, at)?).ok()?;
    let number = int(data, at + 4)?;
    let name = names.get(index)?;
    (number == 0 && name.starts_with(ENUM_KEY)).then(|| name[ENUM_KEY.len()..].to_owned())
}

/// The maps from an `ERaceTrack` to a struct of fixed size, in order.
fn track_tables(data: &[u8], names: &[String]) -> Vec<(Table, Vec<String>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 16 <= data.len() {
        let n = (int(data, at) == Some(0))
            .then(|| int(data, at + 4))
            .flatten()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (2..=MAX_ENTRIES).contains(n));
        let found = n
            .filter(|_| track_key(data, names, at + 8).is_some())
            .and_then(|n| {
                (9..=MAX_ENTRIES).find_map(|stride| {
                    let keys: Option<Vec<String>> = (0..n)
                        .map(|k| track_key(data, names, at + 8 + k * stride))
                        .collect();
                    let end = at + 8 + n * stride;
                    keys.filter(|_| end <= data.len()).map(|keys| (stride, end, keys))
                })
            });
        match found {
            Some((stride, end, keys)) => {
                out.push((
                    Table {
                        count: at + 4,
                        end,
                        starts: (0..keys.len()).map(|k| at + 8 + k * stride).collect(),
                        stride: Some(stride),
                    },
                    keys,
                ));
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

fn name_at(names: &mut Vec<String>, name: String) -> usize {
    names.iter().position(|n| *n == name).unwrap_or_else(|| {
        names.push(name);
        names.len() - 1
    })
}

/// One change to the default object: the bytes to put at `at` and the table's entry count, at `count`, becoming `to`.
struct Insert {
    at: usize,
    bytes: Vec<u8>,
    count: usize,
    to: i32,
}

fn add_defaults(data: &[u8], names: &mut Vec<String>, jobs: &[Job]) -> Result<Option<Vec<u8>>> {
    let strings = string_tables(data);
    let tracks = track_tables(data, names);
    if strings.is_empty() || tracks.is_empty() {
        return Err(wrong("the default object has no per-track tables"));
    }
    let mut inserts: Vec<Insert> = Vec::new();
    for (table, keys) in &strings {
        let mut bytes = Vec::new();
        let mut added = 0;
        for job in jobs {
            let Some(base) = keys.iter().position(|k| k == job.base_short()) else {
                continue;
            };
            if keys.iter().any(|k| k == job.short()) {
                continue;
            }
            let (_, end) = level_key(data, table.starts[base]).ok_or_else(|| wrong("a table entry"))?;
            let name = job.short();
            bytes.extend_from_slice(&(name.len() as i32 + 1).to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(&data[end..end + REFERENCE]);
            added += 1;
        }
        if added > 0 {
            inserts.push(Insert {
                at: table.end,
                bytes,
                count: table.count,
                to: keys.len() as i32 + added,
            });
        }
    }
    for (table, keys) in &tracks {
        let stride = table
            .stride
            .ok_or_else(|| wrong("a table without an entry size"))?;
        let mut bytes = Vec::new();
        let mut added = 0;
        for job in jobs {
            let Some(base) = keys.iter().position(|k| *k == job.base_track) else {
                continue;
            };
            if keys.contains(&job.track) {
                continue;
            }
            let at = table.starts[base];
            bytes.extend_from_slice(
                &(name_at(names, format!("{ENUM_KEY}{}", job.track)) as u32).to_le_bytes(),
            );
            bytes.extend_from_slice(&[0; 4]);
            bytes.extend_from_slice(&data[at + 8..at + stride]);
            added += 1;
        }
        if added > 0 {
            inserts.push(Insert {
                at: table.end,
                bytes,
                count: table.count,
                to: keys.len() as i32 + added,
            });
        }
    }
    Ok((!inserts.is_empty()).then(|| apply(data, inserts)))
}

/// `data` with each insert's count written and its bytes put in, from the last place to the first so the places hold.
fn apply(data: &[u8], mut inserts: Vec<Insert>) -> Vec<u8> {
    let mut new = data.to_vec();
    for i in &inserts {
        new[i.count..i.count + 4].copy_from_slice(&i.to.to_le_bytes());
    }
    inserts.sort_by_key(|i| std::cmp::Reverse(i.at));
    for i in inserts {
        new.splice(i.at..i.at, i.bytes);
    }
    new
}

/// What a walk of the function's bytecode learned: the offsets of the places that hold a jump target, the memory spans
/// a skip count covers, and the map literals.
#[derive(Debug, Default)]
struct Walked {
    targets: Vec<usize>,
    spans: Vec<(usize, usize)>,
    maps: Vec<Literal>,
    starts: Vec<usize>,
}

/// A map literal (`EX_SetMap`): where its entry count is, where its entries end (the `EX_EndMap`) in the stored script
/// and in memory, and the string and byte of each entry when every entry is that.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Literal {
    count: usize,
    end: usize,
    end_mem: usize,
    entries: Option<Vec<(String, u8)>>,
}

struct Walk<'a> {
    code: &'a [u8],
    pos: usize,
    mem: usize,
    walked: Walked,
}

/// The sizes of a pointer in the stored script (an object index) and in memory.
const POINTER: (usize, usize) = (4, 8);
/// A name: an index and a number stored, and in memory the script's name of three words.
const NAME: (usize, usize) = (8, 12);

const END_FUNCTION_PARMS: u8 = 0x16;
const END_STRUCT: u8 = 0x30;
const END_ARRAY: u8 = 0x32;
const END_SET: u8 = 0x3a;
const END_MAP: u8 = 0x3c;
const END_SET_CONST: u8 = 0x3e;
const END_MAP_CONST: u8 = 0x40;
const END_ARRAY_CONST: u8 = 0x66;
const STRING_CONST: u8 = 0x1f;
const BYTE_CONST: u8 = 0x24;
const END_OF_SCRIPT: u8 = 0x53;

impl<'a> Walk<'a> {
    fn new(code: &'a [u8]) -> Self {
        Self {
            code,
            pos: 0,
            mem: 0,
            walked: Walked::default(),
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T> {
        Err(Error::Other(format!("bytecode at {}: {what}", self.pos)))
    }

    fn take(&mut self, stored: usize, mem: usize) -> Result<&'a [u8]> {
        let Some(bytes) = self.code.get(self.pos..self.pos + stored) else {
            return self.fail("runs past the script");
        };
        self.pos += stored;
        self.mem += mem;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1, 1)?[0])
    }

    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4, 4)?.try_into().expect("4 bytes")))
    }

    fn target(&mut self) -> Result<()> {
        self.walked.targets.push(self.pos);
        self.take(4, 4).map(drop)
    }

    fn property(&mut self) -> Result<()> {
        let n = self.int()?;
        self.mem -= 4;
        let Ok(n) = usize::try_from(n) else {
            return self.fail("a property path with a negative length");
        };
        self.take(8 * n + 4, 8).map(drop)
    }

    fn pointer(&mut self) -> Result<()> {
        self.take(POINTER.0, POINTER.1).map(drop)
    }

    fn name(&mut self) -> Result<()> {
        self.take(NAME.0, NAME.1).map(drop)
    }

    fn until(&mut self, end: u8) -> Result<()> {
        while self.expr()? != end {}
        Ok(())
    }

    fn text(&mut self) -> Result<()> {
        match self.byte()? {
            0 => Ok(()),
            1 => (0..3).try_for_each(|_| self.expr().map(drop)),
            2 | 3 => self.expr().map(drop),
            4 => {
                self.pointer()?;
                self.expr()?;
                self.expr().map(drop)
            }
            other => self.fail(&format!("a text literal of kind {other}")),
        }
    }

    fn string(&mut self, wide: bool) -> Result<()> {
        let width = if wide { 2 } else { 1 };
        loop {
            let unit = self.take(width, width)?;
            if unit.iter().all(|&b| b == 0) {
                return Ok(());
            }
        }
    }

    fn skip_count(&mut self) -> Result<()> {
        let skip = self.int()?;
        let Ok(skip) = usize::try_from(skip) else {
            return self.fail("a negative skip");
        };
        self.walked.spans.push((self.mem, self.mem + skip));
        Ok(())
    }

    fn map(&mut self) -> Result<()> {
        self.expr()?;
        let count = self.pos;
        let n = self.int()?;
        let mut shape: Option<Vec<(String, u8)>> = Some(Vec::new());
        loop {
            let (end, end_mem) = (self.pos, self.mem);
            if self.code.get(self.pos) == Some(&END_MAP) {
                self.expr()?;
                let entries = shape.filter(|e| usize::try_from(n).is_ok_and(|n| e.len() == n));
                self.walked.maps.push(Literal {
                    count,
                    end,
                    end_mem,
                    entries,
                });
                return Ok(());
            }
            let key = self.entry();
            let value = self.entry();
            shape = match (shape, key, value) {
                (Some(mut all), Some(Constant::String(k)), Some(Constant::Byte(v))) => {
                    all.push((k, v));
                    Some(all)
                }
                _ => None,
            };
        }
    }

    fn entry(&mut self) -> Option<Constant> {
        let at = self.pos;
        let op = self.expr().ok()?;
        match op {
            STRING_CONST => {
                let text = self.code.get(at + 1..self.pos - 1)?;
                Some(Constant::String(std::str::from_utf8(text).ok()?.to_owned()))
            }
            BYTE_CONST => self.code.get(at + 1).map(|&b| Constant::Byte(b)),
            _ => None,
        }
    }

    fn expr(&mut self) -> Result<u8> {
        self.walked.starts.push(self.mem);
        let op = self.byte()?;
        match op {
            0x00 | 0x01 | 0x02 | 0x48 | 0x6c => self.property()?,
            0x04 | 0x0e | 0x4e | 0x4f | 0x51 | 0x5d | 0x67 => {
                self.expr()?;
            }
            0x06 | 0x4c | 0x5b => self.target()?,
            0x07 => {
                self.target()?;
                self.expr()?;
            }
            0x09 => {
                self.take(2, 2)?;
                self.byte()?;
                self.expr()?;
            }
            0x0b | 0x15 | 0x16 | 0x17 | 0x25 | 0x26 | 0x27 | 0x28 | 0x2a | 0x2d | 0x30 | 0x32 | 0x3a
            | 0x3c | 0x3e | 0x40 | 0x4d | 0x50 | 0x53 | 0x5a | 0x5e | 0x66 => {}
            0x0f => {
                self.property()?;
                self.expr()?;
                self.expr()?;
            }
            0x10 => {
                self.property()?;
                self.byte()?;
            }
            0x12 | 0x19 | 0x1a => {
                self.expr()?;
                self.skip_count()?;
                self.property()?;
                self.expr()?;
            }
            0x13 | 0x2e | 0x52 | 0x54 | 0x55 => {
                self.pointer()?;
                self.expr()?;
            }
            0x14 | 0x43 | 0x44 | 0x5c | 0x5f | 0x60 | 0x62 | 0x6b => {
                self.expr()?;
                self.expr()?;
            }
            0x18 => {
                self.skip_count()?;
                self.expr()?;
            }
            0x1b | 0x45 => {
                self.name()?;
                self.until(END_FUNCTION_PARMS)?;
            }
            0x1c | 0x46 | 0x68 => {
                self.pointer()?;
                self.until(END_FUNCTION_PARMS)?;
            }
            0x1d | 0x1e => {
                self.take(4, 4)?;
            }
            STRING_CONST => self.string(false)?,
            0x34 => self.string(true)?,
            0x20 => self.pointer()?,
            0x21 | 0x4b => self.name()?,
            0x22 | 0x23 => {
                self.take(24, 24)?;
            }
            0x2b => {
                self.take(80, 80)?;
            }
            0x41 => {
                self.take(12, 12)?;
            }
            BYTE_CONST | 0x2c => {
                self.byte()?;
            }
            0x29 => self.text()?,
            0x2f => {
                self.pointer()?;
                self.int()?;
                self.until(END_STRUCT)?;
            }
            0x31 => {
                self.expr()?;
                self.until(END_ARRAY)?;
            }
            0x33 => self.property()?,
            0x42 | 0x64 => {
                self.property()?;
                self.expr()?;
            }
            0x35..=0x37 => {
                self.take(8, 8)?;
            }
            0x38 => {
                self.byte()?;
                self.expr()?;
            }
            0x39 => {
                self.expr()?;
                self.int()?;
                self.until(END_SET)?;
            }
            0x3b => self.map()?,
            0x3d => {
                self.property()?;
                self.int()?;
                self.until(END_SET_CONST)?;
            }
            0x3f => {
                self.property()?;
                self.property()?;
                self.int()?;
                self.until(END_MAP_CONST)?;
            }
            0x65 => {
                self.property()?;
                self.int()?;
                self.until(END_ARRAY_CONST)?;
            }
            0x61 => {
                self.name()?;
                self.expr()?;
                self.expr()?;
            }
            0x63 => {
                self.pointer()?;
                self.expr()?;
                self.until(END_FUNCTION_PARMS)?;
            }
            0x69 => {
                let cases = u16::from_le_bytes(self.take(2, 2)?.try_into().expect("2 bytes"));
                self.target()?;
                self.expr()?;
                for _ in 0..cases {
                    self.expr()?;
                    self.target()?;
                    self.expr()?;
                }
                self.expr()?;
            }
            0x6a => {
                if self.byte()? == 4 {
                    self.name()?;
                }
            }
            other => return self.fail(&format!("an instruction 0x{other:02x} this walk doesn't know")),
        }
        Ok(op)
    }
}

enum Constant {
    String(String),
    Byte(u8),
}

/// The script of a function export: where its two sizes are (the size in memory, then the size stored), and the
/// stored script, found as the place before a script that ends in `EX_EndOfScript` where a walk of the stored script
/// comes to exactly those two sizes.
#[derive(Debug)]
struct Script {
    sizes: usize,
    start: usize,
    walked: Walked,
}

fn script(data: &[u8]) -> Result<Script> {
    for sizes in 0..data.len().saturating_sub(8) {
        let (Some(mem), Some(stored)) = (int(data, sizes), int(data, sizes + 4)) else {
            continue;
        };
        let (Ok(mem), Ok(stored)) = (usize::try_from(mem), usize::try_from(stored)) else {
            continue;
        };
        let (start, end) = (sizes + 8, sizes + 8 + stored);
        if stored == 0 || end > data.len() || data[end - 1] != END_OF_SCRIPT {
            continue;
        }
        let mut walk = Walk::new(&data[start..end]);
        let done = loop {
            match walk.expr() {
                Ok(END_OF_SCRIPT) => break walk.pos == stored,
                Ok(_) if walk.pos < stored => {}
                _ => break false,
            }
        };
        if done && walk.mem == mem {
            return Ok(Script {
                sizes,
                start,
                walked: walk.walked,
            });
        }
    }
    Err(wrong(
        "a function whose bytecode doesn't walk to the sizes it states",
    ))
}

/// The function export with an entry for each job's level after the last of the literal map's, and the jumps that land
/// after them moved; `None` when every level is in.
fn add_levels(data: &[u8], jobs: &[Job]) -> Result<Option<Vec<u8>>> {
    let script = script(data)?;
    let literal = script
        .walked
        .maps
        .iter()
        .find(|m| {
            m.entries
                .as_ref()
                .is_some_and(|e| !e.is_empty() && e.iter().all(|(k, _)| k.starts_with(LEVEL_PREFIX)))
        })
        .ok_or_else(|| wrong("no map from a level's name to its track in the function"))?;
    let entries = literal
        .entries
        .as_ref()
        .expect("the literal was chosen for its entries");
    let mut bytes = Vec::new();
    let mut added = 0;
    for job in jobs {
        if !entries.iter().any(|(k, _)| *k == job.base_level) || entries.iter().any(|(k, _)| *k == job.level)
        {
            continue;
        }
        bytes.push(STRING_CONST);
        bytes.extend_from_slice(job.level.as_bytes());
        bytes.push(0);
        bytes.push(BYTE_CONST);
        bytes.push(job.id as u8);
        added += 1;
    }
    if added == 0 {
        return Ok(None);
    }
    if script
        .walked
        .spans
        .iter()
        .any(|&(from, to)| from <= literal.end_mem && literal.end_mem < to)
    {
        return Err(wrong("the map's entries sit inside a skipped span"));
    }
    let delta = bytes.len() as i32;
    let mut new = data.to_vec();
    for &at in &script.walked.targets {
        let at = script.start + at;
        let to = int(&new, at).ok_or_else(|| wrong("a jump target"))?;
        if to as usize > literal.end_mem {
            new[at..at + 4].copy_from_slice(&(to + delta).to_le_bytes());
        }
    }
    let count_at = script.start + literal.count;
    let count = int(&new, count_at).ok_or_else(|| wrong("the map's count"))?;
    new[count_at..count_at + 4].copy_from_slice(&(count + added).to_le_bytes());
    for at in [script.sizes, script.sizes + 4] {
        let size = int(&new, at).ok_or_else(|| wrong("a script size"))?;
        new[at..at + 4].copy_from_slice(&(size + delta).to_le_bytes());
    }
    let at = script.start + literal.end;
    new.splice(at..at, bytes);
    Ok(Some(new))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::games::f1_manager_24::build::stock::{Paks, Stock};

    fn put_string(v: &mut Vec<u8>, text: &str, value: u32) {
        v.extend_from_slice(&(text.len() as i32 + 1).to_le_bytes());
        v.extend_from_slice(text.as_bytes());
        v.push(0);
        v.extend_from_slice(&value.to_le_bytes());
    }

    fn names() -> Vec<String> {
        [
            "None",
            "ERaceTrack::Bahrain",
            "ERaceTrack::Hungaroring",
            "ERaceTrack::Monza",
            "Other",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    const STRUCT: usize = 18;

    fn struct_value(seed: u8) -> Vec<u8> {
        let mut v = vec![0x00, 0x09];
        for k in 0..4u8 {
            v.extend_from_slice(&(-(i32::from(seed) * 10 + i32::from(k))).to_le_bytes());
        }
        v
    }

    fn defaults() -> Vec<u8> {
        let mut v = vec![0x00, 0x02, 0x07, 0x02, 0x11, 0x22];
        v.extend_from_slice(&[0; 4]);
        v.extend_from_slice(&1i32.to_le_bytes());
        v.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        for (k, order) in [
            ["Hungaroring", "Bahrain", "Monza"],
            ["Monza", "Hungaroring", "Bahrain"],
        ]
        .iter()
        .enumerate()
        {
            v.extend_from_slice(&0i32.to_le_bytes());
            v.extend_from_slice(&3i32.to_le_bytes());
            for (i, name) in order.iter().enumerate() {
                put_string(&mut v, name, 0xffff_ff00 + (k * 16 + i * 2) as u32);
            }
        }
        v.extend_from_slice(&0i32.to_le_bytes());
        v.extend_from_slice(&2i32.to_le_bytes());
        v.extend_from_slice(&[9; 20]);
        v.extend_from_slice(&0i32.to_le_bytes());
        v.extend_from_slice(&3i32.to_le_bytes());
        for (i, key) in [3u32, 1, 2].iter().enumerate() {
            v.extend_from_slice(&key.to_le_bytes());
            v.extend_from_slice(&[0; 4]);
            v.extend_from_slice(&struct_value(i as u8 + 1));
        }
        v.extend_from_slice(&[0x33, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        v
    }

    struct Code {
        stored: Vec<u8>,
        mem: usize,
    }

    impl Code {
        fn op(&mut self, op: u8) {
            self.stored.push(op);
            self.mem += 1;
        }

        fn word(&mut self, v: u32) {
            self.stored.extend_from_slice(&v.to_le_bytes());
            self.mem += 4;
        }

        fn property(&mut self) {
            self.word(1);
            self.stored
                .extend_from_slice(&[0x46, 1, 0, 0, 0, 0, 0, 0, 0x17, 0, 0, 0]);
            self.mem += 4;
        }

        fn variable(&mut self) {
            self.op(0);
            self.property();
        }

        fn entry(&mut self, key: &str, value: u8) {
            self.op(STRING_CONST);
            self.stored.extend_from_slice(key.as_bytes());
            self.stored.push(0);
            self.mem += key.len() + 1;
            self.op(BYTE_CONST);
            self.op(value);
        }
    }

    fn function(levels: &[(&str, u8)]) -> (Vec<u8>, usize, usize) {
        let mut c = Code {
            stored: Vec::new(),
            mem: 0,
        };
        c.op(0x4c);
        let push = c.stored.len();
        c.word(0);
        c.op(0x0f);
        c.property();
        c.variable();
        c.op(0x3b);
        c.variable();
        c.word(levels.len() as u32);
        for (k, v) in levels {
            c.entry(k, *v);
        }
        c.op(END_MAP);
        c.op(0x06);
        let jump = c.stored.len();
        c.word(0);
        let target = c.mem as u32;
        c.op(0x04);
        c.op(0x0b);
        c.op(END_OF_SCRIPT);
        c.stored[push..push + 4].copy_from_slice(&target.to_le_bytes());
        c.stored[jump..jump + 4].copy_from_slice(&target.to_le_bytes());
        let mut data = vec![0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let sizes = data.len();
        data.extend_from_slice(&(c.mem as i32).to_le_bytes());
        data.extend_from_slice(&(c.stored.len() as i32).to_le_bytes());
        data.extend_from_slice(&c.stored);
        data.extend_from_slice(&[0, 0, 0, 0x0c, 0, 0, 0, 0, 0, 0, 0, 0]);
        (data, sizes, c.mem)
    }

    fn jobs_for(slots: &[(&str, &str, u32)]) -> Vec<Job> {
        slots
            .iter()
            .map(|&(track, base, id)| Job {
                id,
                track: track.to_owned(),
                base_track: base.to_owned(),
                level: format!("{LEVEL_PREFIX}{track}"),
                base_level: format!("{LEVEL_PREFIX}{base}"),
            })
            .collect()
    }

    fn string_value(data: &[u8], table: &Table, keys: &[String], key: &str) -> Vec<u8> {
        let at = table.starts[keys.iter().position(|k| k == key).unwrap()];
        let (_, end) = level_key(data, at).unwrap();
        data[end..end + REFERENCE].to_vec()
    }

    fn track_value(data: &[u8], table: &Table, keys: &[String], key: &str) -> Vec<u8> {
        let at = table.starts[keys.iter().position(|k| k == key).unwrap()];
        data[at + 8..at + table.stride.unwrap()].to_vec()
    }

    #[test]
    fn finds_the_tables_by_their_shape_and_putting_nothing_in_changes_nothing() {
        let data = defaults();
        let strings = string_tables(&data);
        assert_eq!(strings.len(), 2);
        assert_eq!(strings[0].1, ["Hungaroring", "Bahrain", "Monza"]);
        let tracks = track_tables(&data, &names());
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].0.stride, Some(8 + STRUCT));
        assert_eq!(tracks[0].1, ["Monza", "Bahrain", "Hungaroring"]);
        assert_eq!(apply(&data, Vec::new()), data);
    }

    #[test]
    fn gives_a_new_track_its_bases_value_in_every_table() {
        let data = defaults();
        let mut names = names();
        let jobs = jobs_for(&[("Swofty29", "Bahrain", 29)]);
        let new = add_defaults(&data, &mut names, &jobs).unwrap().unwrap();
        assert_eq!(names.last().unwrap(), "ERaceTrack::Swofty29");
        let (old_strings, new_strings) = (string_tables(&data), string_tables(&new));
        assert_eq!(new_strings.len(), old_strings.len());
        for ((_, old_keys), (table, keys)) in old_strings.iter().zip(&new_strings) {
            assert_eq!(keys.len(), old_keys.len() + 1);
            assert_eq!(
                string_value(&new, table, keys, "Swofty29"),
                string_value(&new, table, keys, "Bahrain")
            );
            for key in old_keys {
                let (old_table, _) = old_strings.iter().find(|(_, k)| k == old_keys).unwrap();
                assert_eq!(
                    string_value(&new, table, keys, key),
                    string_value(&data, old_table, old_keys, key)
                );
            }
        }
        let (table, keys) = &track_tables(&new, &names)[0];
        assert_eq!(keys.len(), 4);
        assert_eq!(
            track_value(&new, table, keys, "Swofty29"),
            track_value(&new, table, keys, "Bahrain")
        );
        assert_eq!(track_value(&new, table, keys, "Bahrain"), struct_value(2),);
        assert_eq!(new.len(), data.len() + 2 * (4 + 9 + 4) + 8 + STRUCT);
        assert_eq!(&new[new.len() - 8..], &data[data.len() - 8..]);
    }

    #[test]
    fn keeps_two_new_tracks_at_once_and_a_second_build_changes_nothing() {
        let data = defaults();
        let mut names = names();
        let jobs = jobs_for(&[("Swofty29", "Bahrain", 29), ("Swofty30", "Monza", 30)]);
        let new = add_defaults(&data, &mut names, &jobs).unwrap().unwrap();
        for (table, keys) in string_tables(&new) {
            assert_eq!(keys.len(), 5);
            assert_eq!(
                string_value(&new, &table, &keys, "Swofty29"),
                string_value(&new, &table, &keys, "Bahrain")
            );
            assert_eq!(
                string_value(&new, &table, &keys, "Swofty30"),
                string_value(&new, &table, &keys, "Monza")
            );
        }
        let (table, keys) = &track_tables(&new, &names)[0];
        assert_eq!(keys.len(), 5);
        assert_eq!(
            track_value(&new, table, keys, "Swofty30"),
            track_value(&new, table, keys, "Monza")
        );
        assert!(add_defaults(&new, &mut names, &jobs).unwrap().is_none());
    }

    #[test]
    fn leaves_a_table_without_the_base_alone_and_refuses_a_layout_it_doesnt_know() {
        let data = defaults();
        let jobs = jobs_for(&[("Swofty29", "Imola", 29)]);
        assert!(add_defaults(&data, &mut names(), &jobs).unwrap().is_none());
        assert!(add_defaults(&[0; 64], &mut names(), &jobs).is_err());
    }

    #[test]
    fn walks_a_function_to_the_sizes_it_states() {
        let (data, sizes, mem) = function(&[("Lvl_Bahrain", 2), ("Lvl_Monza", 14)]);
        let s = script(&data).unwrap();
        assert_eq!((s.sizes, s.start), (sizes, sizes + 8));
        assert_eq!(s.walked.targets.len(), 2);
        let [literal] = &s.walked.maps[..] else {
            panic!("one map")
        };
        assert_eq!(
            literal.entries,
            Some(vec![("Lvl_Bahrain".to_owned(), 2), ("Lvl_Monza".to_owned(), 14)])
        );
        assert!(literal.end_mem < mem);
        let mut short = data.clone();
        short[sizes..sizes + 4].copy_from_slice(&(mem as i32 + 5).to_le_bytes());
        assert!(script(&short).is_err());
    }

    #[test]
    fn adds_levels_to_the_literal_and_moves_the_jumps_past_them() {
        let (data, ..) = function(&[("Lvl_Bahrain", 2), ("Lvl_Monza", 14)]);
        let jobs = jobs_for(&[("Swofty29", "Bahrain", 29), ("Swofty30", "Monza", 30)]);
        let new = add_levels(&data, &jobs).unwrap().unwrap();
        let added = 2 * (1 + "Lvl_Swofty29".len() + 1 + 2);
        assert_eq!(new.len(), data.len() + added);
        let (old, now) = (script(&data).unwrap(), script(&new).unwrap());
        let entries = now.walked.maps[0].entries.clone().unwrap();
        assert_eq!(
            entries,
            [
                ("Lvl_Bahrain".to_owned(), 2),
                ("Lvl_Monza".to_owned(), 14),
                ("Lvl_Swofty29".to_owned(), 29),
                ("Lvl_Swofty30".to_owned(), 30)
            ]
        );
        let target = |d: &[u8], s: &Script, k: usize| int(d, s.start + s.walked.targets[k]).unwrap();
        assert_eq!(target(&new, &now, 0), target(&data, &old, 0) + added as i32);
        assert_eq!(target(&new, &now, 1), target(&data, &old, 1) + added as i32);
        assert_eq!(int(&new, now.start + now.walked.maps[0].count), Some(4));
        assert!(add_levels(&new, &jobs).unwrap().is_none());
    }

    #[test]
    fn refuses_a_function_with_no_level_map() {
        let (mut data, sizes, _) = function(&[("Lvl_Bahrain", 2)]);
        let at = data.windows(11).position(|w| w == b"Lvl_Bahrain").unwrap();
        data[at..at + 4].copy_from_slice(b"Xyz_");
        assert!(add_levels(&data, &jobs_for(&[("Swofty29", "Bahrain", 29)])).is_err());
        data.truncate(sizes);
        assert!(script(&data).is_err());
    }

    fn stock() -> Option<Vec<u8>> {
        let game_dir = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from)?;
        Some(Paks::new(&game_dir).package(SCENE_MANAGER).unwrap())
    }

    #[test]
    fn the_real_scene_manager_walks_and_rebuilds_as_the_game_ships_it() {
        let Some(stock) = stock() else {
            return;
        };
        let zen = Package::parse(&stock).unwrap();
        let mut walked = 0;
        for (i, e) in zen.exports().iter().enumerate() {
            let data = zen.export_data(i).unwrap();
            if script(data).is_ok() {
                walked += 1;
            } else {
                eprintln!("not a function or not walked: {} ({} bytes)", e.name, data.len());
            }
        }
        assert_eq!(walked, zen.exports().len() - 2);
        let defaults = zen.exports().iter().position(|e| e.name == DEFAULTS).unwrap();
        let data = zen.export_data(defaults).unwrap();
        assert_eq!(string_tables(data).len(), 5);
        let tracks = track_tables(data, &zen.names);
        assert_eq!(tracks.len(), 1);
        for (_, keys) in string_tables(data).iter().chain(&tracks) {
            assert_eq!(keys.len(), 25);
        }
        assert_eq!(apply(data, Vec::new()), data);
        assert_eq!(scene_manager(&stock, &[], &[]).unwrap(), stock);
        let bahrain = Slot::by_key("bahrain").unwrap();
        assert_eq!(scene_manager(&stock, &[(bahrain, bahrain)], &[]).unwrap(), stock);
    }

    #[test]
    fn the_real_scene_manager_gives_each_new_slot_its_bases_entries() {
        let Some(stock) = stock() else {
            return;
        };
        let (first, second) = (Slot::new_id(29).unwrap(), Slot::new_id(30).unwrap());
        let pairs = [
            (first, Slot::by_key("bahrain").unwrap()),
            (second, Slot::by_key("montreal").unwrap()),
            (Slot::by_key("sochi").unwrap(), Slot::by_key("monza").unwrap()),
        ];
        let built = scene_manager(&stock, &pairs, &[]).unwrap();
        assert_ne!(built, stock);
        assert_eq!(scene_manager(&built, &pairs, &[]).unwrap(), built);

        let (old, new) = (Package::parse(&stock).unwrap(), Package::parse(&built).unwrap());
        let find = |zen: &Package, name: &str| zen.exports().iter().position(|e| e.name == name).unwrap();
        let (old_data, new_data) = (
            old.export_data(find(&old, DEFAULTS)).unwrap(),
            new.export_data(find(&new, DEFAULTS)).unwrap(),
        );
        let (old_strings, new_strings) = (string_tables(old_data), string_tables(new_data));
        assert_eq!(new_strings.len(), 5);
        for ((old_table, old_keys), (table, keys)) in old_strings.iter().zip(&new_strings) {
            assert_eq!(keys.len(), old_keys.len() + 3);
            for (key, base) in [
                ("Swofty29", "Bahrain"),
                ("Swofty30", "GillesVilleneuve"),
                ("Sochi", "Monza"),
            ] {
                assert_eq!(
                    string_value(new_data, table, keys, key),
                    string_value(old_data, old_table, old_keys, base),
                    "{key}"
                );
            }
            for key in old_keys {
                assert_eq!(
                    string_value(new_data, table, keys, key),
                    string_value(old_data, old_table, old_keys, key)
                );
            }
        }
        let (old_table, old_keys) = &track_tables(old_data, &old.names)[0];
        let (table, keys) = &track_tables(new_data, &new.names)[0];
        assert_eq!(keys.len(), old_keys.len() + 3);
        for (key, base) in [
            ("Swofty29", "Bahrain"),
            ("Swofty30", "Montreal"),
            ("Sochi", "Monza"),
        ] {
            assert_eq!(
                track_value(new_data, table, keys, key),
                track_value(old_data, old_table, old_keys, base),
                "{key}"
            );
        }

        let function = |zen: &Package| zen.export_data(find(zen, LEVEL_FUNCTION)).unwrap().to_vec();
        let (old_fn, new_fn) = (function(&old), function(&new));
        let (old_script, new_script) = (script(&old_fn).unwrap(), script(&new_fn).unwrap());
        let literal = |s: &Script| {
            s.walked
                .maps
                .iter()
                .find_map(|m| m.entries.clone().filter(|e| e.len() > 3))
                .unwrap()
        };
        let (old_levels, new_levels) = (literal(&old_script), literal(&new_script));
        assert_eq!(new_levels[..old_levels.len()], old_levels[..]);
        assert_eq!(
            new_levels[old_levels.len()..],
            [
                ("Lvl_Sochi".to_owned(), 16),
                ("Lvl_Swofty29".to_owned(), 29),
                ("Lvl_Swofty30".to_owned(), 30)
            ]
        );
        assert_eq!(old_script.walked.targets.len(), new_script.walked.targets.len());
        for (data, s) in [(&old_fn, &old_script), (&new_fn, &new_script)] {
            for &at in &s.walked.targets {
                let to = int(data, s.start + at).unwrap() as usize;
                assert!(
                    s.walked.starts.contains(&to),
                    "a jump to {to} lands inside an instruction"
                );
            }
        }
        let added = new_fn.len() - old_fn.len();
        let end_mem = old_script.walked.maps.iter().map(|m| m.end_mem).max().unwrap();
        for (a, b) in old_script.walked.targets.iter().zip(&new_script.walked.targets) {
            let before = int(&old_fn, old_script.start + a).unwrap();
            let after = int(&new_fn, new_script.start + b).unwrap();
            let moved = if before as usize > end_mem {
                added as i32
            } else {
                0
            };
            assert_eq!(after, before + moved);
        }
        for e in 0..old.exports().len() {
            if ![find(&old, DEFAULTS), find(&old, LEVEL_FUNCTION)].contains(&e) {
                assert_eq!(
                    old.export_data(e).unwrap(),
                    new.export_data(e).unwrap(),
                    "export {e}"
                );
            }
        }
    }
}
