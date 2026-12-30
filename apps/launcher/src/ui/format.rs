//! Numbers, sizes and times as the launcher shows them, so every page words them the same.

use swofty_core::games::f1_manager_24::career::names;
use swofty_i18n::{tr, trf, trn};

const KB: f64 = 1024.;

/// `bytes` the way Explorer shows them: whole KB, then MB and GB with decimals.
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / KB / KB)
    } else {
        format!("{:.2} GB", b / KB / KB / KB)
    }
}

/// `bytes` for disk space: GB from one gigabyte, else MB.
pub fn size_coarse(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{} GB", swofty_core::platform::disk::gb(bytes))
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

/// A fraction (0 to 1) as a whole percent: `0.42` is `42%`.
pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", fraction * 100.)
}

/// A count in short form: `950`, `1.2k`, `41k`, `3.4M`.
pub fn compact(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..10_000 => format!("{:.1}k", n as f64 / 1000.),
        10_000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// `path` in at most `max` characters: the drive or first folder and as many of the last folders as fit, with `…`
/// for what is left out. A path has no spaces to wrap at, so a long one would be cut off instead.
pub fn short_path(path: &str, max: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max {
        return path.to_owned();
    }
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let lead = path.len() - path.trim_start_matches(sep).len();
    let head = path[lead..].find(sep).map_or("", |i| &path[..=lead + i]);
    let mut short = None;
    for (i, _) in path.trim_end_matches(sep).rmatch_indices(sep) {
        let longer = format!("{head}…{}", &path[i..]);
        if i < head.len() || longer.chars().count() > max {
            break;
        }
        short = Some(longer);
    }
    short.unwrap_or_else(|| {
        // The last folder alone is too long: its end still tells it from others.
        let front = max.saturating_sub(1) / 2;
        let back = max.saturating_sub(1) - front;
        let start: String = chars[..front].iter().collect();
        let end: String = chars[chars.len() - back..].iter().collect();
        format!("{start}…{end}")
    })
}

/// A length of time: `12 s`, `5 min`, `2 h 5 min`.
pub fn duration(secs: u64) -> String {
    match secs {
        0..60 => trf!("{count} s", count = secs),
        60..3600 => trf!("{count} min", count = secs / 60),
        _ => trf!("{h} h {m} min", h = secs / 3600, m = secs % 3600 / 60),
    }
}

/// How long ago something was, from the seconds that have passed.
pub fn ago(elapsed_secs: f64) -> String {
    let mins = (elapsed_secs.max(0.) / 60.) as u64;
    match mins {
        0 => tr("just now").to_owned(),
        1..60 => trn(mins, "{count} minute ago", "{count} minutes ago"),
        60..1440 => trn(mins / 60, "{count} hour ago", "{count} hours ago"),
        _ => trn(mins / 1440, "{count} day ago", "{count} days ago"),
    }
}

/// [`ago`] for a Unix timestamp in seconds.
pub fn ago_since(epoch_secs: f64) -> String {
    ago(swofty_core::time::now_secs() as f64 - epoch_secs)
}

/// The text with its first letter in upper case.
pub fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A heading written in capitals as a sentence: `OPEN ROOMS` becomes `Open rooms`. One whose first word is not all
/// capitals is shown as it is, for a language whose nouns keep theirs.
pub fn heading(text: &str) -> String {
    let first = text.split(' ').next().unwrap_or_default();
    match first.contains(char::is_lowercase) {
        true => text.to_owned(),
        false => capitalised(&text.to_lowercase()),
    }
}

/// A game day of F1 Manager 24 as the game's top bar writes it, `18 Feb, 2024`, in the launcher's language.
pub fn game_day(day: i64) -> String {
    let iso = names::date(day);
    let (year, day) = (&iso[..4], iso[8..].trim_start_matches('0'));
    match &iso[5..7] {
        "01" => trf!("{day} Jan, {year}", day = day, year = year),
        "02" => trf!("{day} Feb, {year}", day = day, year = year),
        "03" => trf!("{day} Mar, {year}", day = day, year = year),
        "04" => trf!("{day} Apr, {year}", day = day, year = year),
        "05" => trf!("{day} May, {year}", day = day, year = year),
        "06" => trf!("{day} Jun, {year}", day = day, year = year),
        "07" => trf!("{day} Jul, {year}", day = day, year = year),
        "08" => trf!("{day} Aug, {year}", day = day, year = year),
        "09" => trf!("{day} Sep, {year}", day = day, year = year),
        "10" => trf!("{day} Oct, {year}", day = day, year = year),
        "11" => trf!("{day} Nov, {year}", day = day, year = year),
        _ => trf!("{day} Dec, {year}", day = day, year = year),
    }
}

/// An id as words: `team_simplified` becomes `Team Simplified`.
pub fn title_case(word: &str) -> String {
    word.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(capitalised)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_path_keeps_its_drive_and_last_folders() {
        use super::short_path;
        assert_eq!(short_path(r"D:\Games\Swofty", 40), r"D:\Games\Swofty");
        assert_eq!(
            short_path(r"D:\SteamLibrary\steamapps\common\Launcher\AddonsAndSaves", 30),
            r"D:\…\Launcher\AddonsAndSaves"
        );
        assert_eq!(
            short_path(r"C:\Users\SomebodyWithALongName\AppData\Local\Swofty", 28),
            r"C:\…\AppData\Local\Swofty"
        );
        assert_eq!(
            short_path("/home/player/.local/share/swofty/data", 22),
            "/home/…/swofty/data"
        );
        assert_eq!(
            short_path(r"\\server\backups\players\2025\Swofty", 24),
            r"\\server\…\2025\Swofty"
        );
        let one = format!(r"E:\{}end", "x".repeat(80));
        let short = short_path(&one, 21);
        assert_eq!(short.chars().count(), 21);
        assert!(
            short.starts_with(r"E:\") && short.ends_with("end") && short.contains('…'),
            "{short}"
        );
    }

    use super::*;

    #[test]
    fn sizes_step_up_like_explorer() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(2048), "2 KB");
        assert_eq!(size(5 << 20), "5.0 MB");
        assert_eq!(size(3 << 30), "3.00 GB");
    }

    #[test]
    fn disk_sizes_are_coarse() {
        assert_eq!(size_coarse(0), "0 MB");
        assert_eq!(size_coarse(1), "1 MB");
        assert_eq!(size_coarse(5 << 20), "5 MB");
        assert_eq!(size_coarse(3 << 29), "1.5 GB");
    }

    #[test]
    fn counts_and_percent_are_short() {
        assert_eq!(compact(999), "999");
        assert_eq!(compact(1500), "1.5k");
        assert_eq!(compact(2_500_000), "2.5M");
        assert_eq!(percent(0.426), "43%");
    }

    #[test]
    fn durations_and_ages_read_in_english() {
        assert_eq!(duration(42), "42 s");
        assert_eq!(duration(300), "5 min");
        assert_eq!(duration(7500), "2 h 5 min");
        assert_eq!(ago(10.), "just now");
        assert_eq!(ago(60.), "1 minute ago");
        assert_eq!(ago(5. * 3600.), "5 hours ago");
        assert_eq!(ago(3. * 86_400.), "3 days ago");
    }

    #[test]
    fn a_game_day_reads_as_the_game_writes_it() {
        for day in (45_292..45_658).step_by(5) {
            assert_eq!(game_day(day), names::shown(day));
        }
    }

    #[test]
    fn a_heading_keeps_the_capitals_of_a_translation() {
        assert_eq!(heading("OPEN ROOMS \u{00b7} 3"), "Open rooms \u{00b7} 3");
        assert_eq!(heading("TEAMS \u{00b7} 2 of 10"), "Teams \u{00b7} 2 of 10");
        assert_eq!(heading("ОТКРЫТЫЕ КОМНАТЫ"), "Открытые комнаты");
        assert_eq!(heading("Offene Räume \u{00b7} 3"), "Offene Räume \u{00b7} 3");
        assert_eq!(heading("Zwei-Spieler-Karriere"), "Zwei-Spieler-Karriere");
        assert_eq!(heading("열린 방"), "열린 방");
    }

    #[test]
    fn capitalises_only_the_first_letter() {
        assert_eq!(capitalised("waiting for the host"), "Waiting for the host");
        assert_eq!(capitalised("éclair"), "Éclair");
        assert_eq!(capitalised(""), "");
        assert_eq!(title_case("team_simplified-mode"), "Team Simplified Mode");
    }
}

/// A lap time from milliseconds: `1:31.234`, or `58.815` under a minute.
pub fn lap_time(ms: u64) -> String {
    let (mins, rest) = (ms / 60_000, ms % 60_000);
    match mins {
        0 => format!("{}.{:03}", rest / 1000, rest % 1000),
        _ => format!("{mins}:{:02}.{:03}", rest / 1000, rest % 1000),
    }
}

/// A sector time from milliseconds: `29.001`.
pub fn sector_time(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// The date part of an ISO-8601 timestamp: `2026-11-10`.
pub fn iso_date(stamp: &str) -> &str {
    stamp.split('T').next().unwrap_or(stamp)
}

#[cfg(test)]
mod lap_tests {
    use super::*;

    #[test]
    fn formats_lap_times() {
        assert_eq!(lap_time(91_234), "1:31.234");
        assert_eq!(lap_time(58_815), "58.815");
        assert_eq!(lap_time(60_005), "1:00.005");
        assert_eq!(sector_time(29_001), "29.001");
        assert_eq!(iso_date("2026-11-10T04:10:11Z"), "2026-11-10");
    }
}
