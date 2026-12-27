//! Whether Windows has the memory left that a game needs, for the line beside Play.
//!
//! What counts is the commit limit: physical memory plus the page file. Physical memory alone says little, as
//! games run for hours with nearly all of it in use. A page file that Windows manages grows while a game runs,
//! up to a size Windows sets and the room its drive has, so that counts as well.

use std::time::Duration;

use crate::game::GameId;
use crate::platform::disk::Space;

const GB: u64 = 1 << 30;

/// Memory that has to become available again, on top of what the game needs, before the line goes away.
const MARGIN: u64 = GB;

/// Physical memory that has to be free before the page file is named as what falls short, rather than memory.
const RAM_FREE: u64 = 3 * GB;

/// What a game reserves.
struct Need {
    /// Nearly every session goes above this.
    least: u64,
    /// With less than this left, more sessions ran out than were played through.
    risky: u64,
    /// With this much left, few sessions run out.
    ample: u64,
}

/// 9 in 10 sessions of F1 25 over ten minutes went above 13 GB. 1 in 4 with less than 17 GB left for the game came
/// close to the limit, and 1 in 17 with more. Between 13 and 15 GB, 14 of 38 crashed with under 1 GB left and 5 were
/// played for 20 minutes or more; the installed memory and the graphics card's made no difference there. Every
/// measured session of F1 Manager 2024 went above 3 GB.
fn need(game: GameId) -> Option<Need> {
    let of = |least, risky, ample| {
        Some(Need {
            least: least * GB,
            risky: risky * GB,
            ample: ample * GB,
        })
    };
    match game {
        GameId::F1_25 => of(13, 15, 17),
        GameId::F1Manager24 => of(3, 3, 3),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Less than nearly every session takes.
    Short,
    /// Enough to start, but more sessions ran out than were played through.
    Risky,
    /// Enough for many sessions, but not for all.
    Tight,
}

/// Too little memory is left for the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortage {
    pub game: GameId,
    pub level: Level,
    /// What is left for the game with the page file grown as far as it can, in GB.
    pub left_gb: u64,
    /// What the game can take, in GB.
    pub need_gb: u64,
    /// The letter of the drive whose lack of room keeps the page file from growing.
    pub full_drive: Option<char>,
    /// Physical memory is still free and only the page file is too small, which more room for it would mend.
    pub page_file: bool,
}

impl Shortage {
    /// Whether `other` says the same but for the amount left.
    pub fn same_kind(&self, other: &Self) -> bool {
        *self
            == Self {
                left_gb: self.left_gb,
                ..other.clone()
            }
    }
}

/// `left` in whole GB; `before` stays until the amount is a quarter of a GB past it, so the figure doesn't flicker.
#[cfg_attr(not(windows), allow(dead_code))]
fn whole_gb(left: u64, before: Option<u64>) -> u64 {
    before
        .filter(|b| (b * GB).saturating_sub(GB / 4) <= left && left < (b + 1) * GB + GB / 4)
        .unwrap_or(left / GB)
}

/// How far the page files can grow.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Growth {
    /// As they are set now.
    left: u64,
    /// The drive that sets the end to it.
    full_drive: Option<char>,
    /// If Windows managed them.
    managed: u64,
}

/// A page file as Windows is set to keep it.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PageFile {
    drive: char,
    /// The size it may reach, None when Windows manages it.
    max: Option<u64>,
}

/// The `PagingFiles` registry value, one file an entry: `C:\pagefile.sys 4096 8192` with its sizes in MB, both 0
/// or left out for a file Windows manages, and `?:` for a drive Windows picks, which `existing` names. None for
/// an entry that reads as neither.
#[cfg_attr(not(windows), allow(dead_code))]
fn page_files(set: &[String], existing: &[String]) -> Option<Vec<PageFile>> {
    let drive = |path: &str| {
        let mut chars = path.trim_start_matches(r"\??\").chars();
        let letter = chars.next()?;
        (chars.next() == Some(':')).then(|| letter.to_ascii_uppercase())
    };
    set.iter()
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let mut words = entry.split_whitespace();
            let letter = match drive(words.next()?)? {
                '?' => existing.iter().find_map(|e| drive(e)).unwrap_or('C'),
                letter => letter,
            };
            let max = match words.nth(1) {
                None => 0,
                Some(max) => max.parse::<u64>().ok()?,
            };
            letter.is_ascii_alphabetic().then_some(PageFile {
                drive: letter,
                max: (max > 0).then_some(max << 20),
            })
        })
        .collect()
}

/// The size a page file Windows manages grows to with `ram` bytes of physical memory on a drive of `size` bytes:
/// <https://learn.microsoft.com/en-us/troubleshoot/windows-client/performance/introduction-to-the-page-file>.
#[cfg_attr(not(windows), allow(dead_code))]
fn managed_max(ram: u64, size: u64) -> u64 {
    ram.saturating_mul(3).max(4 * GB).min(size / 8)
}

/// How far the page files, `now` bytes together, can still grow with `ram` bytes of physical memory. None when a
/// drive's room can't be read.
#[cfg_attr(not(windows), allow(dead_code))]
fn growth(files: &[PageFile], now: u64, ram: u64, room: impl Fn(char) -> Option<Space>) -> Option<Growth> {
    let mut drives: Vec<char> = files.iter().map(|f| f.drive).collect();
    drives.sort_unstable();
    drives.dedup();
    if drives.is_empty() {
        return Some(Growth {
            left: 0,
            full_drive: None,
            managed: room('C').map_or(0, |r| managed_max(ram, r.size).min(r.free)),
        });
    }
    let (mut free, mut managed) = (0, 0);
    for drive in drives {
        let r = room(drive)?;
        free += r.free;
        managed += managed_max(ram, r.size);
    }
    let mut most = 0;
    for file in files {
        most += match file.max {
            Some(max) => max,
            None => managed_max(ram, room(file.drive)?.size),
        };
    }
    let left = most.saturating_sub(now);
    let named = files.iter().find(|f| f.max.is_none()).or(files.first());
    Some(Growth {
        left: left.min(free),
        full_drive: named.filter(|_| free < left).map(|f| f.drive),
        managed: managed.saturating_sub(now).min(free),
    })
}

/// The shortage for `game` with `free` bytes left to reserve and `ram` bytes of physical memory free; `more` is
/// only asked when `free` alone is too little.
#[cfg_attr(not(windows), allow(dead_code))]
fn shortage(
    game: GameId,
    free: u64,
    ram: u64,
    before: Option<&Shortage>,
    more: impl FnOnce() -> Option<Growth>,
) -> Option<Shortage> {
    let before = before.filter(|b| b.game == game);
    let Need { least, risky, ample } = need(game)?;
    let short_before = before.is_some_and(|b| b.level == Level::Short);
    let least_now = least + if short_before { MARGIN } else { 0 };
    let risky_before = before.is_some_and(|b| b.level != Level::Tight);
    let risky_now = risky + if risky_before { MARGIN } else { 0 };
    let ample_now = ample + before.map_or(0, |_| MARGIN);
    if free >= ample_now {
        return None;
    }
    let growth = more()?;
    let left = free.saturating_add(growth.left);
    if left >= ample_now {
        return None;
    }
    let (level, need, need_now) = if left < least_now {
        (Level::Short, least, least_now)
    } else if left < risky_now {
        (Level::Risky, ample, ample_now)
    } else {
        (Level::Tight, ample, ample_now)
    };
    let left_gb = whole_gb(left, before.map(|b| b.left_gb));
    let left_gb = match level {
        // The margin keeps a shortage a little past the need, where the figure would deny it.
        Level::Short => left_gb.min(need / GB - 1),
        Level::Risky | Level::Tight => left_gb,
    };
    let ram_free = RAM_FREE - before.filter(|b| b.page_file).map_or(0, |_| MARGIN);
    let mends = growth.full_drive.is_some() || free.saturating_add(growth.managed) >= need_now;
    Some(Shortage {
        game,
        level,
        left_gb,
        need_gb: need / GB,
        full_drive: growth.full_drive,
        page_file: ram >= ram_free && mends,
    })
}

#[cfg(windows)]
fn growth_now(status: &super::live_memory::MemoryStatus) -> Option<Growth> {
    use crate::platform::{disk, registry};

    const KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    let key = registry::read(KEY, registry::Ask::default())?;
    let list = |name| match key.value(name) {
        Some(registry::Data::MultiSz(items)) => Some(items.clone()),
        _ => None,
    };
    let files = page_files(
        &list("PagingFiles")?,
        &list("ExistingPageFiles").unwrap_or_default(),
    )?;
    let used = status.total_page_file.saturating_sub(status.total_phys);
    growth(&files, used, status.total_phys, |drive| {
        disk::space(std::path::Path::new(&format!(r"{drive}:\")))
    })
}

/// The letter of the drive whose lack of room keeps the page file from growing now.
#[cfg(windows)]
pub(crate) fn full_drive() -> Option<char> {
    growth_now(&super::live_memory::status()?)?.full_drive
}

#[cfg(not(windows))]
pub(crate) fn full_drive() -> Option<char> {
    None
}

const LONG_UP: Duration = Duration::from_secs(3 * 24 * 60 * 60);

fn long_up(up: Duration) -> Option<u64> {
    (up > LONG_UP).then_some(up.as_secs() / (24 * 60 * 60))
}

/// For how many whole days Windows has run without a restart, None up to three days. Shut down doesn't count as one
/// where Windows keeps its kernel for a fast start: only Restart gives back what drivers hold.
pub fn days_up() -> Option<u64> {
    super::live_memory::uptime().and_then(long_up)
}

/// The shortage for `game` at the moment, None when there is enough or it can't be told; `before` is the last
/// answer.
#[cfg(windows)]
pub fn now(game: GameId, before: Option<&Shortage>) -> Option<Shortage> {
    let status = super::live_memory::status()?;
    shortage(game, status.avail_page_file, status.avail_phys, before, || {
        growth_now(&status)
    })
}

#[cfg(not(windows))]
pub fn now(_: GameId, _: Option<&Shortage>) -> Option<Shortage> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_is_due_after_more_than_three_days() {
        let hours = |h: u64| long_up(Duration::from_secs(h * 60 * 60));
        assert_eq!(hours(5), None);
        assert_eq!(hours(72), None);
        assert_eq!(hours(73), Some(3));
        assert_eq!(hours(366), Some(15));
    }

    fn files(set: &[&str], existing: &[&str]) -> Option<Vec<PageFile>> {
        let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        page_files(&own(set), &own(existing))
    }

    fn file(drive: char, max: Option<u64>) -> PageFile {
        PageFile { drive, max }
    }

    #[test]
    fn a_page_file_windows_manages_is_on_the_drive_it_exists_on() {
        assert_eq!(
            files(&[r"?:\pagefile.sys"], &[r"\??\D:\pagefile.sys"]),
            Some(vec![file('D', None)])
        );
        assert_eq!(files(&[r"?:\pagefile.sys"], &[]), Some(vec![file('C', None)]));
        assert_eq!(files(&[r"c:\pagefile.sys 0 0"], &[]), Some(vec![file('C', None)]));
    }

    #[test]
    fn a_page_file_with_set_sizes_ends_at_its_maximum() {
        assert_eq!(
            files(&[r"C:\pagefile.sys 4096 8192", r"E:\pagefile.sys 0 0"], &[]),
            Some(vec![file('C', Some(8 * GB)), file('E', None)])
        );
        assert_eq!(files(&[""], &[]), Some(vec![]));
        assert_eq!(files(&["pagefile"], &[]), None);
        assert_eq!(files(&[r"C:\pagefile.sys 1 x"], &[]), None);
    }

    fn grows(left: u64, full_drive: Option<char>, managed: u64) -> Option<Growth> {
        Some(Growth {
            left,
            full_drive,
            managed,
        })
    }

    /// 16 GB of memory, so a page file Windows manages ends at 48 GB on a drive of 1000 GB.
    const RAM: u64 = 16 * GB;

    fn free(free: u64) -> impl Fn(char) -> Option<Space> {
        move |_| {
            Some(Space {
                size: 1000 * GB,
                free,
            })
        }
    }

    #[test]
    fn a_page_file_windows_manages_ends_at_three_times_the_memory_or_an_eighth_of_the_drive() {
        assert_eq!(managed_max(RAM, 1000 * GB), 48 * GB);
        assert_eq!(managed_max(RAM, 120 * GB), 15 * GB);
        assert_eq!(managed_max(GB, 1000 * GB), 4 * GB);
    }

    #[test]
    fn a_page_file_grows_into_the_room_on_its_drive() {
        let managed = [file('C', None)];
        assert_eq!(
            growth(&managed, 8 * GB, RAM, free(5 * GB)),
            grows(5 * GB, Some('C'), 5 * GB)
        );
        assert_eq!(growth(&managed, 8 * GB, RAM, |_| None), None);
    }

    #[test]
    fn a_page_file_windows_manages_stops_at_its_end_with_room_left() {
        let managed = [file('C', None)];
        assert_eq!(
            growth(&managed, 8 * GB, RAM, free(90 * GB)),
            grows(40 * GB, None, 40 * GB)
        );
        assert_eq!(growth(&managed, 50 * GB, RAM, free(90 * GB)), grows(0, None, 0));
    }

    #[test]
    fn a_page_file_with_set_sizes_grows_to_its_maximum_only() {
        let set = [file('C', Some(8 * GB))];
        assert_eq!(growth(&set, 8 * GB, RAM, free(90 * GB)), grows(0, None, 40 * GB));
        assert_eq!(
            growth(&set, 2 * GB, RAM, free(90 * GB)),
            grows(6 * GB, None, 46 * GB)
        );
        assert_eq!(growth(&set, 2 * GB, RAM, free(GB)), grows(GB, Some('C'), GB));
    }

    #[test]
    fn no_page_file_cannot_grow_until_windows_manages_one() {
        assert_eq!(growth(&[], 0, RAM, free(90 * GB)), grows(0, None, 48 * GB));
        assert_eq!(growth(&[], 0, RAM, |_| None), grows(0, None, 0));
    }

    #[test]
    fn enough_memory_never_looks_at_the_page_file() {
        let asked = std::cell::Cell::new(false);
        let more = || {
            asked.set(true);
            grows(0, None, 0)
        };
        assert_eq!(shortage(GameId::F1_25, 17 * GB, GB, None, more), None);
        assert!(!asked.get());
    }

    #[test]
    fn a_page_file_with_room_to_grow_is_no_shortage() {
        let more = || grows(60 * GB, Some('C'), 60 * GB);
        assert_eq!(shortage(GameId::F1_25, 2 * GB, GB, None, more), None);
    }

    fn short(left_gb: u64, full_drive: Option<char>, page_file: bool) -> Shortage {
        Shortage {
            game: GameId::F1_25,
            level: Level::Short,
            left_gb,
            need_gb: 13,
            full_drive,
            page_file,
        }
    }

    #[test]
    fn a_full_drive_and_a_fixed_page_file_are_told_apart() {
        let with = |ram, more: Option<Growth>| shortage(GameId::F1_25, 8 * GB, ram, None, || more);
        let full = grows(4 * GB, Some('C'), 4 * GB);
        assert_eq!(with(GB, full), Some(short(12, Some('C'), false)));
        assert_eq!(with(8 * GB, full), Some(short(12, Some('C'), true)));
        assert_eq!(with(GB, grows(0, None, 90 * GB)), Some(short(8, None, false)));
    }

    #[test]
    fn a_small_fixed_page_file_is_named_while_memory_is_free() {
        let with = |ram, managed| shortage(GameId::F1_25, 12 * GB, ram, None, || grows(0, None, managed));
        assert_eq!(with(12 * GB, 90 * GB), Some(short(12, None, true)));
        assert_eq!(with(3 * GB, 90 * GB), Some(short(12, None, true)));
        assert_eq!(with(2 * GB, 90 * GB), Some(short(12, None, false)));
        assert_eq!(
            with(12 * GB, GB / 2),
            Some(short(12, None, false)),
            "Windows managing it on a full drive wouldn't help"
        );
    }

    #[test]
    fn what_is_named_does_not_flip_around_the_limit() {
        let after = |before: &Shortage, ram| {
            shortage(GameId::F1_25, 8 * GB, ram, Some(before), || {
                grows(0, None, 90 * GB)
            })
            .map(|s| s.page_file)
        };
        assert_eq!(after(&short(8, None, true), 2 * GB), Some(true));
        assert_eq!(after(&short(8, None, true), 2 * GB - 1), Some(false));
        assert_eq!(after(&short(8, None, false), 3 * GB - 1), Some(false));
    }

    #[test]
    fn what_cannot_be_read_is_no_shortage() {
        assert_eq!(shortage(GameId::F1_25, GB, GB, None, || None), None);
    }

    #[test]
    fn each_game_has_its_own_need() {
        let left = |game, free| shortage(game, free, GB, None, || grows(0, None, 0)).is_some();
        assert!(left(GameId::F1_25, 8 * GB));
        assert!(!left(GameId::F1Manager24, 8 * GB));
        assert!(left(GameId::F1Manager24, 2 * GB));
        assert!(!left(GameId::Overcooked2, 0));
    }

    #[test]
    fn the_shortage_stays_until_a_gigabyte_more_is_free() {
        let after = |before: &Shortage, game, free| {
            shortage(game, free, GB, Some(before), || grows(0, None, 0)).map(|s| s.level)
        };
        let was_short = short(12, None, false);
        let was_tight = Shortage {
            level: Level::Tight,
            ..was_short.clone()
        };
        let f1 = GameId::F1_25;
        assert_eq!(after(&was_short, f1, 14 * GB - 1), Some(Level::Short));
        assert_eq!(after(&was_short, f1, 14 * GB), Some(Level::Risky));
        assert_eq!(after(&was_short, f1, 16 * GB), Some(Level::Tight));
        let was_risky = Shortage {
            level: Level::Risky,
            ..was_short.clone()
        };
        assert_eq!(after(&was_risky, f1, 16 * GB - 1), Some(Level::Risky));
        assert_eq!(after(&was_risky, f1, 16 * GB), Some(Level::Tight));
        assert_eq!(after(&was_tight, f1, 15 * GB), Some(Level::Tight));
        assert_eq!(after(&was_tight, f1, 13 * GB), Some(Level::Risky));
        assert_eq!(after(&was_tight, f1, 13 * GB - 1), Some(Level::Short));
        assert_eq!(after(&was_tight, f1, 18 * GB - 1), Some(Level::Tight));
        assert_eq!(after(&was_tight, f1, 18 * GB), None);
        assert_eq!(after(&was_short, GameId::F1Manager24, 3 * GB), None);
    }

    #[test]
    fn between_what_most_and_what_nearly_all_sessions_take_it_is_tight() {
        let at = |free| shortage(GameId::F1_25, free, 9 * GB, None, || grows(0, None, 0));
        assert_eq!(at(13 * GB - 1).unwrap().level, Level::Short);
        let risky = at(13 * GB).unwrap();
        assert_eq!(
            (risky.level, risky.left_gb, risky.need_gb),
            (Level::Risky, 13, 17)
        );
        assert_eq!(at(15 * GB - 1).unwrap().level, Level::Risky);
        assert_eq!(at(15 * GB).unwrap().level, Level::Tight);
        assert_eq!(at(17 * GB - 1).unwrap().level, Level::Tight);
        assert_eq!(at(17 * GB), None);
        let manager = |free| shortage(GameId::F1Manager24, free, GB, None, || grows(0, None, 0));
        assert_eq!(manager(3 * GB - 1).unwrap().level, Level::Short);
        assert_eq!(manager(3 * GB), None);
    }

    /// Two starts of one PC that both ran out: 12392 MB free before Play, and the page file grew by no more than
    /// 4129 MB before its drive was full.
    #[test]
    fn a_pc_whose_game_ran_out_minutes_later_is_told_before_the_start() {
        let s = shortage(GameId::F1_25, 12392 << 20, 8856 << 20, None, || {
            grows(4129 << 20, Some('C'), 4129 << 20)
        })
        .unwrap();
        assert_eq!((s.level, s.left_gb, s.need_gb), (Level::Tight, 16, 17));
        assert_eq!(s.full_drive, Some('C'));
    }

    #[test]
    fn the_amount_left_does_not_flicker_between_two_figures() {
        assert_eq!(whole_gb(15 * GB - 1, None), 14);
        assert_eq!(whole_gb(15 * GB - 1, Some(15)), 15);
        assert_eq!(whole_gb(16 * GB + GB / 4 - 1, Some(15)), 15);
        assert_eq!(whole_gb(16 * GB + GB / 4, Some(15)), 16);
        assert_eq!(whole_gb(14 * GB, Some(15)), 14);
    }

    #[test]
    fn a_shortage_never_says_that_what_the_game_needs_is_left() {
        let left = |game, free, before: &Shortage| {
            let s = shortage(game, free, GB, Some(before), || grows(0, None, 0)).unwrap();
            (s.level, s.left_gb, s.need_gb)
        };
        let before = short(12, None, false);
        assert_eq!(left(GameId::F1_25, 14 * GB - 1, &before), (Level::Short, 12, 13));
        let tight = Shortage {
            level: Level::Tight,
            left_gb: 13,
            ..before.clone()
        };
        assert_eq!(left(GameId::F1_25, 13 * GB - 1, &tight), (Level::Short, 12, 13));
        let manager = Shortage {
            game: GameId::F1Manager24,
            left_gb: 2,
            need_gb: 3,
            ..before
        };
        assert_eq!(
            left(GameId::F1Manager24, 4 * GB - 1, &manager),
            (Level::Short, 2, 3)
        );
    }

    #[test]
    fn another_amount_left_is_the_same_kind_of_shortage() {
        assert!(short(8, None, true).same_kind(&short(9, None, true)));
        assert!(!short(8, None, true).same_kind(&short(8, None, false)));
        assert!(!short(8, None, true).same_kind(&short(8, Some('C'), true)));
    }
}
