//! The game's name keys and days as a player reads them.

use super::game_names::{NAMES, TEAMS};

/// The day the game counts from, as days since the Unix epoch: day 25569 is 1 January 1970, the way spreadsheets
/// count, so 45737 is 21 March 2025.
const EPOCH_DAY: i64 = 25_569;

/// How the game writes a name that is text rather than a key: `[STRING_LITERAL:Value=|Custom|]`.
const LITERAL: (&str, &str) = ("[STRING_LITERAL:Value=|", "|]");

/// How the season packs end the name keys of their own drivers: `[StaffName_Surname_Sutil_sw]`.
const PACK_NAME: &str = "_sw";

/// The text a name key such as `[StaffName_Forename_Male_Lewis]` stands for: the game's spelling when it differs
/// from the key, else its last part, with a driver code in capitals. A literal comes back as its text, and text that isn't a key as it is.
pub fn pretty(key: &str) -> String {
    if let Some(text) = key
        .strip_prefix(LITERAL.0)
        .and_then(|k| k.strip_suffix(LITERAL.1))
    {
        return text.to_owned();
    }
    let Some(inner) = key.strip_prefix('[').and_then(|k| k.strip_suffix(']')) else {
        return key.to_owned();
    };
    let last = inner.rsplit('_').next().unwrap_or(inner);
    if inner.starts_with("DriverCode_") {
        return last.to_uppercase();
    }
    if inner.starts_with("TeamName_")
        && let Ok(i) = TEAMS.binary_search_by(|(k, _)| (*k).cmp(inner))
    {
        return TEAMS[i].1.to_owned();
    }
    if !inner.starts_with("StaffName_") {
        return last.to_owned();
    }
    if let Ok(i) = NAMES.binary_search_by(|(k, _)| (*k).cmp(inner)) {
        return NAMES[i].1.to_owned();
    }
    let last = match inner.strip_suffix(PACK_NAME) {
        Some(own) => own.rsplit('_').next().unwrap_or(own),
        None => last,
    };
    let name = match last.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "" => last,
        trimmed => trimmed,
    };
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some('O'), Some(c)) if c.is_uppercase() && inner.starts_with("StaffName_Surname_") => {
            format!("O'{}", &name[1..])
        }
        _ => name.to_owned(),
    }
}

/// A name as the game writes text in a name key's place.
pub fn literal(text: &str) -> String {
    format!("{}{text}{}", LITERAL.0, LITERAL.1)
}

/// Whether `text` can be a [`literal`]: the game's literal ends at the first `|`.
pub fn literal_ok(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains(['|', '[', ']'])
}

/// The words of a search, each [`folded`].
pub fn terms(search: &str) -> Vec<String> {
    folded(search).split_whitespace().map(str::to_owned).collect()
}

/// Whether folded text holds every word of a search.
pub fn found(hay: &str, terms: &[String]) -> bool {
    terms.iter().all(|t| hay.contains(t.as_str()))
}

/// Text in lower case with its accents taken off, so that `perez` finds Pérez.
pub fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'ß' => {
                out.push_str("ss");
                continue;
            }
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ē' | 'ę' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'ø' | 'ő' => 'o',
            'ś' | 'š' | 'ş' => 's',
            'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ž' | 'ź' | 'ż' => 'z',
            'ł' => 'l',
            'ř' => 'r',
            'ť' => 't',
            'ď' => 'd',
            c => c,
        };
        out.push(plain);
    }
    out
}

/// Words a name keeps in lower case after its first word.
const SMALL_WORDS: [&str; 7] = ["and", "of", "the", "de", "del", "da", "la"];

/// Names whose game key lost an accent or a hyphen.
const PROPER: [(&str, &str); 2] = [
    ("Hermanos Rodriguez", "Hermanos Rodríguez"),
    ("Spa Francorchamps", "Spa-Francorchamps"),
];

/// `FrontWingAndNose` as `Front Wing and Nose`, `CircuitOfTheAmericas` as `Circuit of the Americas`.
/// The game's own labels for the staff stats (`STAFF_STAT_<id>` in its English string table), by stat id.
const STAT_LABELS: [&str; 44] = [
    "Chassis",
    "Front Wing",
    "Cornering",
    "Braking",
    "Control",
    "Smoothness",
    "Adaptability",
    "Overtaking",
    "Defending",
    "Reactions",
    "Accuracy",
    "Training",
    "Pit Crew Management",
    "Communication",
    "Rear Wing",
    "Sidepods",
    "Underfloor",
    "Suspension",
    "Roll Reduction",
    "Cooling",
    "DRS Delta",
    "Improved Development",
    "Aptitude",
    "Leadership",
    "Processes",
    "Feedback",
    "High Speed Downforce",
    "Medium Speed Downforce",
    "Low Speed Downforce",
    "Drag Reduction",
    "Airflow Management",
    "Airflow Sensitivity",
    "Front and Rear Jacks",
    "Tyre Changes",
    "Wing Adjustment",
    "Car Release",
    "Speed",
    "Consistency",
    "Fatigue",
    "Car Setup",
    "Wheel Gun",
    "Wheel Off",
    "Wheel On",
    "Composure",
];

/// A staff stat's label as the game's screens show it, or its enum name spaced out for an id the game has no label
/// for.
pub fn stat(id: i64, name: &str) -> String {
    usize::try_from(id)
        .ok()
        .and_then(|i| STAT_LABELS.get(i))
        .map_or_else(|| spaced(name), |l| (*l).to_owned())
}

/// A pit crew stat's label as the game's pit crew screens show it (`TM_PITCREW_*`), where they differ from the
/// staff labels.
pub fn crew_stat(id: i64, name: &str) -> String {
    match id {
        32 => "Jacks".to_owned(),
        39 => "Car Building".to_owned(),
        41 => "Used Tyres Off".to_owned(),
        42 => "New Tyres On".to_owned(),
        _ => stat(id, name),
    }
}

pub fn spaced(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let after_mc = i >= 2 && chars[i - 2] == 'M' && chars[i - 1] == 'c';
        let boundary = c.is_uppercase()
            && !after_mc
            && prev
                .is_some_and(|p| p.is_lowercase() || p.is_ascii_digit() || (p.is_uppercase() && next_lower));
        if boundary || (c == '_' && i > 0) {
            out.push(' ');
        }
        if c != '_' {
            out.push(c);
        }
    }
    let out = out
        .split(' ')
        .enumerate()
        .map(|(i, w)| {
            match i > 0 && SMALL_WORDS.iter().any(|s| w.eq_ignore_ascii_case(s)) && w != w.to_uppercase() {
                true => w.to_lowercase(),
                false => w.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    PROPER
        .iter()
        .find(|(key, _)| *key == out)
        .map_or(out, |(_, proper)| (*proper).to_owned())
}

/// A game day as `YYYY-MM-DD`.
pub fn date(day: i64) -> String {
    let z = day - EPOCH_DAY + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A game day as the game's top bar writes it: `18 Feb, 2024`.
pub fn shown(day: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let iso = date(day);
    let n = |r: std::ops::Range<usize>| iso[r].parse::<usize>().unwrap_or(1);
    format!("{} {}, {}", n(8..10), MONTHS[n(5..7).clamp(1, 12) - 1], &iso[..4])
}

/// The game day a `YYYY-MM-DD` date is.
pub fn day(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1900..=2200).contains(&y) {
        return None;
    }
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let out = era * 146_097 + doe - 719_468 + EPOCH_DAY;
    (self::date(out) == format!("{:04}-{m:02}-{d:02}", y + i64::from(m <= 2))).then_some(out)
}

/// The week of the year (1 to 52) a game day falls in, as `Races_Templates.WeekOfYear` counts them.
pub fn week(day: i64) -> i64 {
    let year = &date(day)[..4];
    let first = self::day(&format!("{year}-01-01")).unwrap_or(day);
    ((day - first) / 7 + 1).clamp(1, 52)
}

/// Whole years from the day `born` to the day `on`.
pub fn age(born: i64, on: i64) -> i64 {
    let (b, o) = (date(born), date(on));
    let n = |s: &str, r: std::ops::Range<usize>| s[r].parse::<i64>().unwrap_or(0);
    let years = n(&o, 0..4) - n(&b, 0..4);
    match (n(&o, 5..7), n(&o, 8..10)) < (n(&b, 5..7), n(&b, 8..10)) {
        true => years - 1,
        false => years,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_keys_read_as_their_last_part() {
        assert_eq!(pretty("[StaffName_Forename_Male_Lewis]"), "Lewis");
        assert_eq!(pretty("[StaffName_Surname_Hamilton]"), "Hamilton");
        assert_eq!(pretty("[TeamName_F1_McLaren]"), "McLaren");
        assert_eq!(pretty("[DriverCode_Ham]"), "HAM");
        assert_eq!(pretty("[StaffName_Surname_Perez1]"), "Pérez");
        assert_eq!(pretty("[StaffName_Surname_Hulkenberg1]"), "Hülkenberg");
        assert_eq!(pretty("[StaffName_Surname_Marti1]"), "Martí");
        assert_eq!(pretty("[StaffName_Surname_deVries]"), "de Vries");
        assert_eq!(pretty("[StaffName_Forename_Male_AndreaKimi]"), "Andrea Kimi");
        assert_eq!(pretty("[StaffName_Forename_Male_Theo1]"), "Théo");
        assert_eq!(pretty("[StaffName_Forename_Male_Theo2]"), "Theo");
        assert_eq!(pretty("[StaffName_Forename_Male_Adrian_sw]"), "Adrian");
        assert_eq!(pretty("[StaffName_Surname_Sutil_sw]"), "Sutil");
        assert_eq!(pretty("[StaffName_Surname_diGrassi_sw]"), "di Grassi");
        assert_eq!(pretty("[StaffName_Forename_Male_JeanÉric_sw]"), "Jean-Éric");
        assert!(NAMES.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(pretty("[TeamName_F1_AlphaTauri]"), "RB");
        assert_eq!(pretty("[TeamName_F1_AlfaRomeoRacing]"), "Kick Sauber");
        assert_eq!(pretty("[TeamName_F2_RodinCarlin]"), "Rodin Motorsport");
        assert_eq!(pretty("[TeamName_F2_Unknown]"), "Unknown");
        assert!(super::TEAMS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(pretty("[StaffName_Surname_OWard]"), "O'Ward");
        assert_eq!(pretty("[StaffName_Forename_Male_Oliver]"), "Oliver");
        assert_eq!(pretty("Jacob"), "Jacob");
        assert_eq!(pretty("[STRING_LITERAL:Value=|Custom|]"), "Custom");
        assert_eq!(pretty(&literal("Max Verstappen")), "Max Verstappen");
        assert!(literal_ok("Kimi") && !literal_ok("a|b") && !literal_ok(" "));
        assert_eq!(folded("Sergio PÉREZ"), "sergio perez");
        assert_eq!(folded("Timo Groß, Bölükbaşı"), "timo gross, bolukbasi");
        assert_eq!(spaced("FrontWingAndNose"), "Front Wing and Nose");
        assert_eq!(spaced("CircuitOfTheAmericas"), "Circuit of the Americas");
        assert_eq!(spaced("HermanosRodriguez"), "Hermanos Rodríguez");
        assert_eq!(spaced("TheBoard"), "The Board");
        assert_eq!(spaced("DRS"), "DRS");
        assert_eq!(spaced("CFDSimulator"), "CFD Simulator");
        assert_eq!(spaced("Car_Part_Test"), "Car Part Test");
        assert_eq!(spaced("RedBullRacing"), "Red Bull Racing");
        assert_eq!(spaced("McLaren"), "McLaren");
        assert_eq!(spaced("TeamMcLaren"), "Team McLaren");
    }

    #[test]
    fn game_days_are_spreadsheet_days() {
        assert_eq!(date(45737), "2025-03-21");
        assert_eq!(date(31054), "1985-01-07");
        assert_eq!(shown(day("2024-02-18").unwrap()), "18 Feb, 2024");
        assert_eq!(shown(31054), "7 Jan, 1985");
        assert_eq!(day("2025-03-21"), Some(45737));
        assert_eq!(day("1985-01-07"), Some(31054));
        assert_eq!(day("2025-02-30"), None);
        assert_eq!(day("soon"), None);
        assert_eq!(age(31054, 45737), 40);
        assert_eq!(age(day("1985-03-22").unwrap(), 45737), 39);
        assert_eq!(age(day("1985-03-21").unwrap(), 45737), 40);
    }
}
