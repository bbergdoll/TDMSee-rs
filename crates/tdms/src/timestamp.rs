use std::fmt;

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

    /// `yyyy-MM-dd HH:mm:ss.SSS` in UTC, as shown in the table and CSV export.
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
}
