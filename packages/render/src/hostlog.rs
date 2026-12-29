//! `<data>/render/host.log`: one line per job event.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Past this size at start, the log moves to `host.log.1`.
const ROTATE_AT: u64 = 1024 * 1024;

pub struct HostLog {
    path: PathBuf,
}

impl HostLog {
    pub fn open(path: PathBuf) -> Self {
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > ROTATE_AT) {
            let mut old = path.as_os_str().to_os_string();
            old.push(".1");
            let _ = std::fs::rename(&path, old);
        }
        Self { path }
    }

    pub fn line(&self, text: &str) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(mut file) =
            crate::file::no_follow(std::fs::OpenOptions::new().create(true).append(true)).open(&self.path)
        else {
            return;
        };
        let _ = writeln!(file, "{} {}", stamp(SystemTime::now()), clean(text));
    }
}

/// `text` on one line: line breaks, escape sequences' ESC, other control characters and bidirectional overrides
/// become spaces, so a page's error text can't forge or hide lines.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// `2026-12-29T11:15:03Z`.
pub fn stamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Year, month and day of `days` since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_line_stays_one_plain_line() {
        assert_eq!(
            clean("a\r\nb\u{1b}[31mc\u{7}d\u{202e}e\u{85}f\tg"),
            "a  b [31mc d e f g"
        );
        let dir = crate::testing::TempDir::new("hostlog-clean");
        let log = HostLog::open(dir.path().join("host.log"));
        log.line("page error: x\r\n2026-01-01T00:00:00Z done fake");
        let text = std::fs::read_to_string(dir.path().join("host.log")).unwrap();
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(!text.contains('\r'));
    }

    #[test]
    fn stamps_are_utc_iso_times() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            stamp(UNIX_EPOCH + Duration::from_secs(1_798_542_903)),
            "2026-12-29T11:15:03Z"
        );
        assert_eq!(
            stamp(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00Z"
        );
    }

    #[test]
    fn lines_append() {
        let dir = crate::testing::TempDir::new("hostlog");
        let log = HostLog::open(dir.path().join("render").join("host.log"));
        log.line("start a/b frame 0");
        log.line("two\nlines");
        let text = std::fs::read_to_string(dir.path().join("render/host.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("Z start a/b frame 0"));
        assert!(lines[1].ends_with("Z two lines"));
    }
}
