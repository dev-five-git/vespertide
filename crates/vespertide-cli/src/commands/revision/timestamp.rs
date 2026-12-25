//! The `created_at` of a new migration.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `time` in UTC as `2026-12-25T06:40:00Z`. A clock set before 1970 reads as
/// the epoch.
pub(super) fn rfc3339(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let (year, month, day) = civil_date(seconds / 86_400);
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Gregorian date of the given day since 1970-01-01.
///
/// Counts from 0000-03-01 so the leap day is the last day of a year
/// (<https://howardhinnant.github.io/date_algorithms.html#civil_from_days>).
fn civil_date(days_since_epoch: u64) -> (u64, u64, u64) {
    let days = days_since_epoch + 719_468;
    let (era, day_of_era) = (days / 146_097, days % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = (from_march + 2) % 12 + 1;
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::epoch(0, "1970-01-01T00:00:00Z")]
    #[case::end_of_day(86_399, "1970-01-01T23:59:59Z")]
    #[case::leap_day_of_a_century(951_782_400, "2000-02-29T00:00:00Z")]
    #[case::day_after_it(951_868_800, "2000-03-01T00:00:00Z")]
    #[case::end_of_a_leap_year(1_735_689_599, "2024-12-31T23:59:59Z")]
    #[case::today(1_798_180_711, "2026-12-25T06:38:31Z")]
    #[case::century_without_a_leap_day(4_107_542_400, "2100-03-01T00:00:00Z")]
    fn known_moments(#[case] seconds: u64, #[case] expected: &str) {
        assert_eq!(rfc3339(UNIX_EPOCH + Duration::from_secs(seconds)), expected);
    }

    #[test]
    fn a_clock_before_the_epoch_reads_as_the_epoch() {
        let before = UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(rfc3339(before), "1970-01-01T00:00:00Z");
    }
}
