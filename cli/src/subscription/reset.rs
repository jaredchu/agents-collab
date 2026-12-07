//! Validate provider reset times and format a countdown for the terminal.

use std::time::Duration;

struct Reset<'a> {
    timestamp: &'a str,
    unix_seconds: i64,
    nanoseconds: u32,
}

pub(super) fn utc_reset(value: &str) -> Option<String> {
    Some(format!("{}Z", parse(value)?.timestamp))
}

pub(super) fn period_is_active(start: &str, end: &str, now: Duration) -> bool {
    let Ok(seconds) = i64::try_from(now.as_secs()) else {
        return false;
    };
    let now = (seconds, now.subsec_nanos());
    parse(start).is_some_and(|start| (start.unix_seconds, start.nanoseconds) <= now)
        && parse(end).is_some_and(|end| now < (end.unix_seconds, end.nanoseconds))
}

pub(super) enum CountdownFormat {
    Full,
    Compact,
}

pub(super) fn countdown(value: &str, now: u64, format: CountdownFormat) -> Option<String> {
    let reset = parse(value)?;
    let now = i64::try_from(now).unwrap_or(i64::MAX);
    let fractional = reset.nanoseconds != 0;
    if reset.unix_seconds < now || (reset.unix_seconds == now && !fractional) {
        return Some("due".into());
    }

    let seconds = u64::try_from(reset.unix_seconds - now).ok()?;
    let minutes = (seconds + u64::from(fractional)).div_ceil(60);
    let hours = minutes / 60;
    let days = hours / 24;
    let minutes = minutes % 60;
    Some(if days > 0 {
        match format {
            CountdownFormat::Full => format!("in {days}d {}h {minutes}m", hours % 24),
            CountdownFormat::Compact => format!("in {days}d {}h", hours % 24),
        }
    } else if hours > 0 {
        format!("in {hours}h {minutes}m")
    } else {
        format!("in {minutes}m")
    })
}

fn parse(value: &str) -> Option<Reset<'_>> {
    // The adapters accept UTC and the equivalent zero offset.
    let timestamp = value
        .strip_suffix('Z')
        .or_else(|| value.strip_suffix("+00:00"))?;
    let (whole, fraction) = match timestamp.split_once('.') {
        Some((whole, fraction))
            if (1..=9).contains(&fraction.len())
                && fraction.bytes().all(|digit| digit.is_ascii_digit()) =>
        {
            (whole, fraction)
        }
        Some(_) => return None,
        None => (timestamp, ""),
    };
    let bytes = whole.as_bytes();
    if bytes.len() != 19 || [bytes[4], bytes[7], bytes[10], bytes[13], bytes[16]] != *b"--T::" {
        return None;
    }
    let year = digits(&bytes[..4])?;
    let month = digits(&bytes[5..7])?.checked_sub(1)? as usize;
    let day = digits(&bytes[8..10])?;
    let hour = digits(&bytes[11..13])?;
    let minute = digits(&bytes[14..16])?;
    let second = digits(&bytes[17..19])?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let month_days = [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let last_day = *month_days.get(month)?;
    if year == 0 || !(1..=last_day).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_before_year(year) - days_before_year(1970)
        + i64::from(month_days[..month].iter().sum::<u32>() + day - 1);
    let unix_seconds = days * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    let nanoseconds = digits(fraction.as_bytes())? * 10_u32.pow(9 - fraction.len() as u32);
    // The bare Unix epoch is a provider sentinel for a missing reset.
    if unix_seconds == 0 && nanoseconds == 0 {
        return None;
    }
    Some(Reset {
        timestamp,
        unix_seconds,
        nanoseconds,
    })
}

fn days_before_year(year: u32) -> i64 {
    let year = i64::from(year) - 1;
    year * 365 + year / 4 - year / 100 + year / 400
}

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0, |value, &byte| {
        byte.is_ascii_digit()
            .then(|| value * 10 + u32::from(byte - b'0'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_counts_days_hours_and_minutes_and_rounds_up() {
        let now = 1;
        for (instant, expected) in [
            ("1970-01-04T04:05:01Z", "in 3d 4h 5m"),
            ("1970-01-01T02:03:01+00:00", "in 2h 3m"),
            ("1970-01-01T00:01:01Z", "in 1m"),
            ("1970-01-01T00:01:01.001Z", "in 2m"),
            ("1970-01-01T00:00:02Z", "in 1m"),
            ("1970-01-01T00:00:01.001Z", "in 1m"),
            ("1970-01-01T00:00:01Z", "due"),
            ("1969-12-31T23:59:59Z", "due"),
        ] {
            assert_eq!(
                countdown(instant, now, CountdownFormat::Full).as_deref(),
                Some(expected)
            );
        }
        assert_eq!(
            countdown("2030-02-29T00:00:00Z", now, CountdownFormat::Full),
            None
        );
    }

    #[test]
    fn countdown_crosses_a_leap_day() {
        let reset = "2032-03-01T00:00:00Z";
        let now = 1_961_539_200; // 2032-02-28T00:00:00Z
        assert_eq!(
            countdown(reset, now, CountdownFormat::Full).as_deref(),
            Some("in 2d 0h 0m")
        );
    }
}
