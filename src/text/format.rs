//! Locale-neutral formatting of exact integers.
use crate::base::Probability;

/// `1234567` becomes `1,234,567`.
pub fn number(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() * 4 / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// One decimal, rounded down: `1.2K`, `3.4M`.
pub fn compact(value: u64) -> String {
    for (unit, suffix) in [
        (1_000_000_000_000, 'T'),
        (1_000_000_000, 'B'),
        (1_000_000, 'M'),
        (1_000, 'K'),
    ] {
        if value >= unit {
            let tenth = value % unit * 10 / unit;
            return if tenth == 0 {
                format!("{}{suffix}", number(value / unit))
            } else {
                format!("{}.{tenth}{suffix}", number(value / unit))
            };
        }
    }
    value.to_string()
}

/// Amount in minor units with a fixed number of decimals.
pub fn currency(minor: u64, decimals: u8, symbol: &str) -> String {
    let scale = 10u64.saturating_pow(u32::from(decimals));
    let whole = number(minor / scale);
    if decimals == 0 {
        format!("{whole} {symbol}")
    } else {
        format!(
            "{whole}.{:0w$} {symbol}",
            minor % scale,
            w = usize::from(decimals)
        )
    }
}

pub fn percent(p: Probability) -> String {
    let (whole, part) = (p.ppm() / 10_000, p.ppm() % 10_000);
    if part == 0 {
        format!("{whole}%")
    } else {
        format!("{whole}.{}%", format!("{part:04}").trim_end_matches('0'))
    }
}

/// The two largest units: `1d 2h`, `5m 3s`, `0s`.
pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    let units = [
        (s / 86_400, 'd'),
        (s / 3600 % 24, 'h'),
        (s / 60 % 60, 'm'),
        (s % 60, 's'),
    ];
    let Some(first) = units.iter().position(|u| u.0 > 0) else {
        return "0s".into();
    };
    units[first..]
        .iter()
        .take(2)
        .filter(|u| u.0 > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn relative(at_ms: u64, now_ms: u64) -> String {
    if at_ms.abs_diff(now_ms) < 1000 {
        "now".into()
    } else if at_ms > now_ms {
        format!("in {}", duration(at_ms - now_ms))
    } else {
        format!("{} ago", duration(now_ms - at_ms))
    }
}

/// `YYYY-MM-DD HH:MM` at a fixed UTC offset (WIB is +420).
pub fn date(ms: u64, offset_minutes: i32) -> String {
    let minutes = (ms / 60_000) as i64 + i64::from(offset_minutes);
    let (days, minute) = (minutes.div_euclid(1440), minutes.rem_euclid(1440));
    // Days to civil date, proleptic Gregorian, with years starting in March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{:02} {:02}:{:02}",
        doy - (153 * mp + 2) / 5 + 1,
        minute / 60,
        minute % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(
            [number(0), number(999), number(1_000), number(u64::MAX)],
            ["0", "999", "1,000", "18,446,744,073,709,551,615"]
        );
        assert_eq!(
            [compact(999), compact(1_250), compact(2_000_000)],
            ["999", "1.2K", "2M"]
        );
        assert_eq!(currency(123_405, 2, "PRL"), "1,234.05 PRL");
        assert_eq!(
            [
                percent(Probability::percent(5)),
                percent(Probability::from_ppm(12_500).unwrap())
            ],
            ["5%", "1.25%"]
        );
        assert_eq!(
            [duration(0), duration(93_600_000), duration(3_605_000)],
            ["0s", "1d 2h", "1h"]
        );
        assert_eq!(
            [relative(5000, 0), relative(0, 5000), relative(5, 0)],
            ["in 5s", "5s ago", "now"]
        );
        assert_eq!(date(0, 0), "1970-01-01 00:00");
        assert_eq!(date(951_782_400_000, 0), "2000-02-29 00:00");
        assert_eq!(date(1_798_736_400_000, 420), "2027-01-01 00:00");
    }
}
