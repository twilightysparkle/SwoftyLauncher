//! The words and stamps the social screens show: status names, "Last seen", clock times, day separators and how
//! messages group.

use swofty_core::online::server::sign_in::Ends;
use swofty_core::social::clock::{self, Local};
use swofty_core::social::{Message, Status, UserCard};
use swofty_i18n::{tr, trf};

/// Messages from one sender within this long of each other share one header.
pub(crate) const GROUP_GAP_MS: i64 = 5 * 60 * 1000;

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub(crate) fn status_name(status: Status) -> &'static str {
    match status {
        Status::Online => tr("Online"),
        Status::Away => tr("Away"),
        Status::Dnd => tr("Do not disturb"),
        Status::Invisible => tr("Invisible"),
        Status::Offline => tr("Offline"),
    }
}

/// What an F1 Manager 2024 room is called wherever a friend's room, an invite or a recent player shows.
pub(crate) fn shared_career() -> &'static str {
    tr("F1 Manager 2024 · shared career")
}

/// The line under a friend's name: what they are doing when online, their status, or when they were last seen.
pub(crate) fn status_line(user: &UserCard, now: i64) -> String {
    let Some(p) = user.presence.as_ref() else {
        return tr("Offline").to_owned();
    };
    match p.status {
        Status::Offline | Status::Invisible => last_seen(p.since, now),
        Status::Online => p
            .activity
            .as_ref()
            .map(|a| match a.room.as_ref().is_some_and(|r| r.shared_career()) {
                true => shared_career().to_owned(),
                false => a.text.clone(),
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| tr("Online").to_owned()),
        status => status_name(status).to_owned(),
    }
}

/// "Last seen 2 h ago", from the unix time they went offline.
pub(crate) fn last_seen(since: i64, now: i64) -> String {
    if since <= 0 {
        return tr("Offline").to_owned();
    }
    let mins = (now - since).max(0) / 60;
    match mins {
        0 => tr("Last seen just now").to_owned(),
        1..60 => trf!("Last seen {count} min ago", count = mins),
        60..1440 => trf!("Last seen {count} h ago", count = mins / 60),
        _ => trf!("Last seen {count} d ago", count = mins / 1440),
    }
}

/// A short "how long ago" for a request or notification: `now`, `5 min`, `3 h`, `2 d`.
pub(crate) fn short_ago(at: i64, now: i64) -> String {
    let mins = (now - at).max(0) / 60;
    match mins {
        0 => tr("now").to_owned(),
        1..60 => trf!("{count} min", count = mins),
        60..1440 => trf!("{count} h", count = mins / 60),
        _ => trf!("{count} d", count = mins / 1440),
    }
}

/// A message's time of day on this computer's clock, `14:05`.
pub(crate) fn clock_time(at_ms: i64) -> String {
    let local = clock::local(at_ms.div_euclid(1000));
    format!("{:02}:{:02}", local.hour, local.minute)
}

/// The separator above a day's messages: "Today", "Yesterday", or "Friday 12 December".
pub(crate) fn day_label(day: Local, today: Local) -> String {
    match today.day - day.day {
        0 => tr("Today").to_owned(),
        1 => tr("Yesterday").to_owned(),
        _ => {
            let weekday = tr(WEEKDAYS[day.weekday as usize % 7]);
            let month = tr(MONTHS[(day.month as usize).saturating_sub(1) % 12]);
            if day.year == today.year {
                format!("{weekday} {} {month}", day.day_of_month)
            } else {
                format!("{weekday} {} {month} {}", day.day_of_month, day.year)
            }
        }
    }
}

/// A moment ahead on this clock, for when a ban or a mute ends: "today at 14:05", "tomorrow at 09:00" or
/// "Friday 19 December at 14:05". `at` and `now` are unix seconds, `offset` the clock's seconds ahead of UTC.
pub(crate) fn when(at: i64, now: i64, offset: i64) -> String {
    let day = clock::at_offset(at, offset);
    let today = clock::at_offset(now, offset);
    let time = format!("{:02}:{:02}", day.hour, day.minute);
    match day.day - today.day {
        0 => trf!("today at {time}", time = time),
        1 => trf!("tomorrow at {time}", time = time),
        _ => trf!("{day} at {time}", day = day_label(day, today), time = time),
    }
}

/// How long a ban or a mute lasts: "until today at 14:05" or "permanently", nothing when the server didn't say.
pub(crate) fn ends(until: Ends, now: i64, offset: i64) -> Option<String> {
    match until {
        Ends::At(at) => Some(trf!("until {when}", when = when(at, now, offset))),
        Ends::Never => Some(tr("permanently").to_owned()),
        Ends::Unsaid => None,
    }
}

/// A month and year, "December 2026".
pub(crate) fn month_year(day: Local) -> String {
    let month = tr(MONTHS[(day.month as usize).saturating_sub(1) % 12]);
    format!("{month} {}", day.year)
}

/// One line of a conversation as drawn: a day separator, or a message that may start a group.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line<'a> {
    Day(String),
    Message { message: &'a Message, first: bool },
}

/// Lays out a conversation: a separator wherever the local day changes, and a header on the first message of
/// each run from one sender less than five minutes apart. `offset` is the clock's seconds ahead of UTC.
pub(crate) fn lines(messages: &[Message], now_ms: i64, offset: i64) -> Vec<Line<'_>> {
    let today = clock::at_offset(now_ms.div_euclid(1000), offset);
    let mut out = Vec::with_capacity(messages.len() + 4);
    let mut last: Option<(&Message, i64)> = None;
    for m in messages {
        let day = clock::at_offset(m.at.div_euclid(1000), offset);
        let new_day = last.is_none_or(|(_, d)| d != day.day);
        if new_day {
            out.push(Line::Day(day_label(day, today)));
        }
        let first =
            new_day || last.is_none_or(|(prev, _)| prev.from != m.from || m.at - prev.at > GROUP_GAP_MS);
        out.push(Line::Message { message: m, first });
        last = Some((m, day.day));
    }
    out
}

/// The parts of a message body: plain text and the web links in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    Text(&'a str),
    Link(&'a str),
}

/// Splits `body` into text and `http://` / `https://` links, trailing punctuation left out of a link.
pub(crate) fn parts(body: &str) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(start) = ["https://", "http://"].iter().filter_map(|p| rest.find(p)).min() {
        if start > 0 {
            out.push(Part::Text(&rest[..start]));
        }
        let tail = &rest[start..];
        let mut end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        while end > 0 && tail[..end].ends_with(['.', ',', '!', '?', ')', ';', ':']) {
            end -= 1;
        }
        out.push(Part::Link(&tail[..end]));
        rest = &tail[end..];
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest));
    }
    out
}
