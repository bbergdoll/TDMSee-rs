use std::fmt;

/// The time zone timestamps are shown in. TDMS stores them in UTC and has no field for
/// the zone they were recorded in, so these are the only two a file can offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeZone {
    #[default]
    Utc,
    /// This computer's time zone.
    Local,
}

impl TimeZone {
    pub const ALL: [TimeZone; 2] = [Self::Utc, Self::Local];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utc => "UTC",
            Self::Local => "Local Time",
        }
    }
}

/// Seconds between the TDMS epoch (1904-01-01 UTC) and the Unix epoch.
pub const EPOCH_OFFSET: i64 = 2_082_844_800;

/// A TDMS timestamp: whole seconds since 1904-01-01 00:00:00 UTC plus a positive
/// fraction of a second in units of 2^-64 s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    pub seconds: i64,
    pub fraction: u64,
}

impl Timestamp {
    pub fn new(seconds: i64, fraction: u64) -> Self {
        Self { seconds, fraction }
    }

    /// Seconds since the Unix epoch, the numeric form timestamps are plotted with.
    pub fn unix_seconds(&self) -> f64 {
        self.seconds as f64 + self.fraction as f64 * 2f64.powi(-64) - EPOCH_OFFSET as f64
    }

    /// Seconds from `other` to this time, exact to well under a nanosecond for times
    /// near each other. Subtracting two [`unix_seconds`](Self::unix_seconds) is not.
    pub fn seconds_since(&self, other: &Self) -> f64 {
        let seconds = i128::from(self.seconds) - i128::from(other.seconds);
        let fraction = i128::from(self.fraction) - i128::from(other.fraction);
        seconds as f64 + fraction as f64 * 2f64.powi(-64)
    }

    /// The text shown in the table and CSV export: [`format`](Self::format) for UTC,
    /// and the same with the UTC offset appended for local time.
    pub fn format_in(&self, zone: TimeZone) -> String {
        match zone {
            TimeZone::Utc => self.format(),
            TimeZone::Local => self.format_with_offset(&jiff::tz::TimeZone::system()),
        }
    }

    /// Like [`format_in`](Self::format_in) but rounded to the microsecond, for the
    /// times of samples, which are often closer together than a millisecond.
    pub fn format_micros_in(&self, zone: TimeZone) -> String {
        const MICROS: u128 = 1_000_000;
        let micros = (u128::from(self.fraction) * MICROS + (1 << 63)) >> 64;
        let rounded = Self::new(
            self.seconds.saturating_add((micros / MICROS) as i64),
            // Rounded up, so that formatting, which truncates, gives these digits back.
            (((micros % MICROS) << 64).div_ceil(MICROS)) as u64,
        );
        let text = rounded.format_in(zone);
        if text.is_empty() {
            return text;
        }
        // The date, time and milliseconds end at the same place in either zone.
        let end = text.find('.').map_or(text.len(), |dot| dot + 1);
        format!(
            "{}{:06}{}",
            &text[..end],
            micros % MICROS,
            &text[(end + 3).min(text.len())..]
        )
    }

    /// The time this many seconds later (or earlier, when negative).
    pub fn plus_seconds(&self, seconds: f64) -> Self {
        let whole = seconds.floor();
        let part = ((seconds - whole) * 2f64.powi(64)) as u64;
        let (fraction, carry) = self.fraction.overflowing_add(part);
        Self::new(
            self.seconds
                .saturating_add(whole as i64)
                .saturating_add(i64::from(carry)),
            fraction,
        )
    }

    /// `yyyy-MM-dd HH:mm:ss.SSS±HH:MM`. The offset keeps times apart in the hour that
    /// repeats when daylight saving time ends.
    fn format_with_offset(&self, zone: &jiff::tz::TimeZone) -> String {
        // Dates jiff cannot represent (after the year 9999) stay in UTC.
        let offset = jiff::Timestamp::from_second(self.seconds.saturating_sub(EPOCH_OFFSET))
            .map_or(0, |t| zone.to_offset(t).seconds());
        let text = Self::new(
            self.seconds.saturating_add(i64::from(offset)),
            self.fraction,
        )
        .format();
        if text.is_empty() {
            return text;
        }
        let sign = if offset < 0 { '-' } else { '+' };
        let size = offset.unsigned_abs();
        let (hours, minutes, seconds) = (size / 3600, size % 3600 / 60, size % 60);
        if seconds == 0 {
            format!("{text}{sign}{hours:02}:{minutes:02}")
        } else {
            // Local mean time, before zones were standardised.
            format!("{text}{sign}{hours:02}:{minutes:02}:{seconds:02}")
        }
    }

    /// `yyyy-MM-dd HH:mm:ss.SSS` in UTC.
    pub fn format(&self) -> String {
        let total = self.unix_seconds();
        if !total.is_finite() || total.abs() >= 1e15 {
            return String::new();
        }
        let whole = total.floor() as i64;
        let millis = (((total - whole as f64) * 1000.0) as i64).clamp(0, 999);
        let days = whole.div_euclid(86_400);
        let secs_of_day = whole.rem_euclid(86_400);
        let (y, mo, d) = civil_from_days(days);
        format!(
            "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}.{millis:03}",
            secs_of_day / 3600,
            (secs_of_day % 3600) / 60,
            secs_of_day % 60
        )
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format())
    }
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_swift() {
        assert_eq!(Timestamp::new(0, 0).format(), "1904-01-01 00:00:00.000");
        assert_eq!(
            Timestamp::new(EPOCH_OFFSET, 1 << 63).format(),
            "1970-01-01 00:00:00.500"
        );
        // 2026-09-22 14:30:00 UTC, the generator's START.
        let secs = EPOCH_OFFSET + 1_790_087_400;
        assert_eq!(Timestamp::new(secs, 0).format(), "2026-09-22 14:30:00.000");
    }

    #[test]
    fn differences_keep_their_precision() {
        let earlier = Timestamp::new(3_872_932_200, u64::MAX);
        let later = Timestamp::new(3_872_932_201, 0);
        assert!(later.seconds_since(&earlier) < 1e-15);
        let half = Timestamp::new(3_872_932_201, 1 << 63);
        assert_eq!(half.seconds_since(&later), 0.5);
        assert_eq!(later.seconds_since(&half), -0.5);
    }

    #[test]
    fn formats_with_the_offset_in_force_at_that_time() {
        let zone = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        let at = |unix: i64| Timestamp::new(unix + EPOCH_OFFSET, 1 << 63).format_with_offset(&zone);
        assert_eq!(at(1_790_087_400), "2026-09-22 10:30:00.500-04:00");
        // The hour that repeats when daylight saving time ends.
        assert_eq!(at(1_793_511_000), "2026-11-01 01:30:00.500-04:00");
        assert_eq!(at(1_793_514_600), "2026-11-01 01:30:00.500-05:00");

        let india = jiff::tz::TimeZone::fixed(jiff::tz::Offset::from_seconds(19_800).unwrap());
        assert_eq!(
            Timestamp::new(0, 0).format_with_offset(&india),
            "1904-01-01 05:30:00.000+05:30"
        );
    }

    #[test]
    fn sample_times_are_rounded_to_the_microsecond() {
        let start = Timestamp::new(1_790_087_400 + EPOCH_OFFSET, 0);
        let at = |seconds| start.plus_seconds(seconds).format_micros_in(TimeZone::Utc);
        assert_eq!(at(0.0), "2026-09-22 14:30:00.000000");
        // 0.003 has no exact binary form and must not read as .002999.
        assert_eq!(at(0.003), "2026-09-22 14:30:00.003000");
        assert_eq!(at(0.00001), "2026-09-22 14:30:00.000010");
        assert_eq!(at(59.999_999_9), "2026-09-22 14:31:00.000000");
        assert_eq!(at(-0.25), "2026-09-22 14:29:59.750000");
        // The fraction carries into the seconds.
        let half = Timestamp::new(start.seconds, 1 << 63);
        assert_eq!(half.plus_seconds(0.5), start.plus_seconds(1.0));
    }

    #[test]
    fn out_of_range_times_do_not_panic() {
        for seconds in [i64::MIN, i64::MAX] {
            assert_eq!(Timestamp::new(seconds, 0).format_in(TimeZone::Local), "");
            let late =
                Timestamp::new(seconds, u64::MAX).plus_seconds(f64::MAX.copysign(seconds as f64));
            assert_eq!(late.format_micros_in(TimeZone::Local), "");
        }
        // Past the year 9999.
        let far = Timestamp::new(400_000_000_000, 0);
        assert_eq!(far.format_in(TimeZone::Local), far.format() + "+00:00");
    }
}
