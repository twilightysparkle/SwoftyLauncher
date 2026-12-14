use crate::{Error, Result};

pub const JAN_1_2024: i64 = 45292;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn serial(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m, d) - days_from_civil(1899, 12, 30)
}

pub fn civil(serial: i64) -> (i64, i64, i64) {
    let z = serial + days_from_civil(1899, 12, 30) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn week_1_monday(year: i64) -> i64 {
    let jan_4 = serial(year, 1, 4);
    jan_4 - (jan_4 - JAN_1_2024).rem_euclid(7)
}

pub fn delta(from: i64, to: i64) -> i64 {
    week_1_monday(from) - week_1_monday(to)
}

pub fn race_day(year: i64, week_of_year: i64, starting_week_day: i64) -> i64 {
    week_1_monday(year) + 7 * week_of_year + starting_week_day + 2
}

pub fn anchored(serial: i64) -> bool {
    let (_, m, d) = civil(serial);
    d == 1 || (m == 12 && d == 31)
}

pub fn shift_day(day: i64, delta: i64, year_delta: i64) -> i64 {
    match anchored(day) {
        true => {
            let (y, m, d) = civil(day);
            serial(y - year_delta, m, d)
        }
        false => day - delta,
    }
}

pub fn iso(secs: i64) -> String {
    let (y, m, d) =
        civil(secs.div_euclid(86_400) + days_from_civil(1970, 1, 1) - days_from_civil(1899, 12, 30));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn year_of(text: &str) -> Result<i64> {
    text.trim()
        .parse()
        .map_err(|_| Error::Other(format!("the season database's year is {text:?}, not a number")))
}
