//! Local wall-clock time for chat stamps: the computer's UTC offset, and a unix time split into a local date and
//! time of day.

/// A moment as the computer's clock shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    /// Days since 1970-01-01 in local time, so two stamps on the same local day share it.
    pub day: i64,
    pub year: i64,
    pub month: u32,
    pub day_of_month: u32,
    /// 0 is Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
}

/// `at` (unix seconds) on the computer's clock.
pub fn local(at: i64) -> Local {
    at_offset(at, offset(at))
}

/// `at` (unix seconds) on a clock `offset` seconds ahead of UTC.
pub fn at_offset(at: i64, offset: i64) -> Local {
    let t = at + offset;
    let day = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let (year, month, day_of_month) = civil(day);
    Local {
        day,
        year,
        month: month as u32,
        day_of_month: day_of_month as u32,
        weekday: (day + 4).rem_euclid(7) as u32,
        hour: (secs / 3600) as u32,
        minute: (secs % 3600 / 60) as u32,
    }
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// How many seconds the computer's clock is ahead of UTC at `at`.
#[cfg(target_os = "linux")]
pub fn offset(at: i64) -> i64 {
    let t = at as libc::time_t;
    // SAFETY: an all-zero `tm` is a valid value for localtime_r to overwrite.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r reads `t` and writes only into `tm`, which both outlive the call.
    let filled = !unsafe { libc::localtime_r(&t, &mut tm) }.is_null();
    if filled { tm.tm_gmtoff } else { 0 }
}

/// How many seconds the computer's clock is ahead of UTC now.
#[cfg(windows)]
pub fn offset(_: i64) -> i64 {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SystemTime {
        parts: [u16; 8],
    }
    #[repr(C)]
    struct TimeZone {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(zone: *mut TimeZone) -> u32;
    }
    let mut zone = TimeZone {
        bias: 0,
        standard_name: [0; 32],
        standard_date: SystemTime::default(),
        standard_bias: 0,
        daylight_name: [0; 32],
        daylight_date: SystemTime::default(),
        daylight_bias: 0,
    };
    // SAFETY: `zone` is a TIME_ZONE_INFORMATION that outlives the call.
    let which = unsafe { GetTimeZoneInformation(&mut zone) };
    let extra = match which {
        1 => zone.standard_bias,
        2 => zone.daylight_bias,
        _ => 0,
    };
    -i64::from(zone.bias + extra) * 60
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn offset(_: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_stamp_into_a_local_date_and_time() {
        let at = 1_765_500_000;
        let utc = at_offset(at, 0);
        assert_eq!(
            (
                utc.year,
                utc.month,
                utc.day_of_month,
                utc.hour,
                utc.minute,
                utc.weekday
            ),
            (2025, 12, 12, 0, 40, 5)
        );
        let sydney = at_offset(at, 11 * 3600);
        assert_eq!(
            (sydney.day_of_month, sydney.hour, sydney.day - utc.day),
            (12, 11, 0)
        );
        let la = at_offset(at, -8 * 3600);
        assert_eq!((la.day_of_month, la.hour, la.weekday), (11, 16, 4));
        assert!(offset(at).abs() <= 14 * 3600);
    }
}
