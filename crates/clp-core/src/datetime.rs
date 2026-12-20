//! Deterministic UTC calendar conversions for the virtual real-time clock.
//!
//! The calendar is the proleptic Gregorian calendar over a fixed epoch,
//! `1970-01-01T00:00:00 UTC`. It never reads the system clock or a local time
//! zone: callers pass the virtual instant in milliseconds since the epoch.
//! Leap seconds are ignored; every minute has 60 seconds.

/// Milliseconds in one UTC day.
const MS_PER_DAY: u64 = 86_400_000;
const MS_PER_HOUR: u64 = 3_600_000;
const MS_PER_MINUTE: u64 = 60_000;
const MS_PER_SECOND: u64 = 1000;

/// Calendar fields of an instant in UTC.
///
/// `weekday` follows the convention `0 = Sunday .. 6 = Saturday`.
/// Use [`DateTime::from_epoch_ms`] or [`DateTime::from_fields`] to obtain a
/// validated value; the fields are public so callers can read and match them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
}

/// Why a set of calendar fields is not a valid UTC date and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DateTimeError {
    #[error("ano inválido {0}: use 1970 a 9999")]
    Year(i32),
    #[error("mês inválido {0}: use 1 a 12")]
    Month(i32),
    #[error("dia inválido {day} para {year:04}-{month:02}: mês tem {days} dias")]
    Day {
        year: i32,
        month: i32,
        day: i32,
        days: u8,
    },
    #[error("hora inválida {0}: use 0 a 23")]
    Hour(i32),
    #[error("minuto inválido {0}: use 0 a 59")]
    Minute(i32),
    #[error("segundo inválido {0}: use 0 a 59")]
    Second(i32),
    #[error("milissegundo inválido {0}: use 0 a 999")]
    Millisecond(i32),
}

impl DateTime {
    /// Converts milliseconds since `1970-01-01T00:00:00 UTC` into UTC fields.
    ///
    /// Accepts every `u64`; values far beyond year 9999 are still converted
    /// deterministically by the proleptic Gregorian calendar.
    pub fn from_epoch_ms(ms: u64) -> Self {
        let days = (ms / MS_PER_DAY) as i64;
        let rem = ms % MS_PER_DAY;
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (rem / MS_PER_HOUR) as u8,
            minute: ((rem % MS_PER_HOUR) / MS_PER_MINUTE) as u8,
            second: ((rem % MS_PER_MINUTE) / MS_PER_SECOND) as u8,
            millisecond: (rem % MS_PER_SECOND) as u16,
        }
    }

    /// Builds a validated UTC date and time.
    ///
    /// Fields are integer arguments so callers can report exact values in
    /// errors. Valid years are `1970..=9999`, months `1..=12`, days within
    /// the month (leap years included), hours `0..=23`, minutes and seconds
    /// `0..=59`, and milliseconds `0..=999`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_fields(
        year: i32,
        month: i32,
        day: i32,
        hour: i32,
        minute: i32,
        second: i32,
        millisecond: i32,
    ) -> Result<Self, DateTimeError> {
        let value = Self {
            year,
            month: u8::try_from(month).unwrap_or(0),
            day: u8::try_from(day).unwrap_or(0),
            hour: u8::try_from(hour).unwrap_or(0),
            minute: u8::try_from(minute).unwrap_or(0),
            second: u8::try_from(second).unwrap_or(0),
            millisecond: u16::try_from(millisecond).unwrap_or(0),
        };
        value.validate_fields(month, day, hour, minute, second, millisecond)?;
        Ok(value)
    }

    /// Validates the stored fields again, useful after struct construction.
    pub fn validate(self) -> Result<(), DateTimeError> {
        self.validate_fields(
            i32::from(self.month),
            i32::from(self.day),
            i32::from(self.hour),
            i32::from(self.minute),
            i32::from(self.second),
            i32::from(self.millisecond),
        )
    }

    fn validate_fields(
        self,
        month: i32,
        day: i32,
        hour: i32,
        minute: i32,
        second: i32,
        millisecond: i32,
    ) -> Result<(), DateTimeError> {
        if !(1970..=9999).contains(&self.year) {
            return Err(DateTimeError::Year(self.year));
        }
        if !(1..=12).contains(&month) {
            return Err(DateTimeError::Month(month));
        }
        let days = days_in_month(self.year, month as u8);
        if day < 1 || day > i32::from(days) {
            return Err(DateTimeError::Day {
                year: self.year,
                month,
                day,
                days,
            });
        }
        if !(0..=23).contains(&hour) {
            return Err(DateTimeError::Hour(hour));
        }
        if !(0..=59).contains(&minute) {
            return Err(DateTimeError::Minute(minute));
        }
        if !(0..=59).contains(&second) {
            return Err(DateTimeError::Second(second));
        }
        if !(0..=999).contains(&millisecond) {
            return Err(DateTimeError::Millisecond(millisecond));
        }
        Ok(())
    }

    /// Converts validated fields to milliseconds since the fixed UTC epoch.
    pub fn to_epoch_ms(self) -> Result<u64, DateTimeError> {
        self.validate()?;
        let days = days_from_civil(
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        );
        let day_ms = u64::from(self.hour) * MS_PER_HOUR
            + u64::from(self.minute) * MS_PER_MINUTE
            + u64::from(self.second) * MS_PER_SECOND
            + u64::from(self.millisecond);
        let days_ms = u64::try_from(days)
            .map_err(|_| DateTimeError::Year(self.year))?
            .saturating_mul(MS_PER_DAY);
        Ok(days_ms + day_ms)
    }

    /// Day of the week, `0 = Sunday .. 6 = Saturday`, in UTC.
    pub fn weekday(self) -> u8 {
        let days = days_from_civil(
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        );
        // 1970-01-01 was a Thursday (4 with Sunday = 0).
        (days + 4).rem_euclid(7) as u8
    }

    /// Whether `year` is a Gregorian leap year.
    pub fn is_leap_year(year: i32) -> bool {
        year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
    }
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if DateTime::is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Proleptic Gregorian date from days since 1970-01-01.
fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u8, day as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_known_dates_match_the_gregorian_calendar() -> Result<(), DateTimeError> {
        let epoch = DateTime::from_epoch_ms(0);
        assert_eq!(
            (
                epoch.year,
                epoch.month,
                epoch.day,
                epoch.hour,
                epoch.minute,
                epoch.second
            ),
            (1970, 1, 1, 0, 0, 0)
        );
        assert_eq!(epoch.weekday(), 4, "1970-01-01 was Thursday");

        let sunday = DateTime::from_fields(2026, 12, 20, 8, 30, 15, 250)?;
        assert_eq!(sunday.weekday(), 0, "2026-12-20 was Sunday");
        let ms = sunday.to_epoch_ms()?;
        assert_eq!(DateTime::from_epoch_ms(ms), sunday);

        let leap = DateTime::from_fields(2000, 2, 29, 23, 59, 59, 999)?;
        assert_eq!(leap.weekday(), 2, "2000-02-29 was Tuesday");
        assert_eq!(
            DateTime::from_epoch_ms(leap.to_epoch_ms()? + 1),
            DateTime::from_fields(2000, 3, 1, 0, 0, 0, 0)?
        );
        Ok(())
    }

    #[test]
    fn day_boundaries_and_leap_rules() -> Result<(), DateTimeError> {
        let new_year = DateTime::from_fields(2024, 12, 31, 23, 59, 59, 999)?;
        assert_eq!(
            DateTime::from_epoch_ms(new_year.to_epoch_ms()? + 1),
            DateTime::from_fields(2025, 1, 1, 0, 0, 0, 0)?
        );
        let feb28 = DateTime::from_fields(2024, 2, 28, 12, 0, 0, 0)?.to_epoch_ms()?;
        let feb29 = DateTime::from_epoch_ms(feb28 + MS_PER_DAY);
        assert_eq!((feb29.month, feb29.day), (2, 29));
        let mar1 = DateTime::from_epoch_ms(feb28 + 2 * MS_PER_DAY);
        assert_eq!((mar1.month, mar1.day), (3, 1));

        assert!(DateTime::is_leap_year(2000));
        assert!(DateTime::is_leap_year(2024));
        assert!(!DateTime::is_leap_year(2100));
        assert!(!DateTime::is_leap_year(2023));
        assert!(DateTime::from_fields(2100, 2, 29, 0, 0, 0, 0).is_err());
        assert!(DateTime::from_fields(2023, 2, 29, 0, 0, 0, 0).is_err());
        Ok(())
    }

    #[test]
    fn rejects_invalid_fields_with_specific_errors() {
        assert_eq!(
            DateTime::from_fields(1969, 12, 31, 23, 59, 59, 0),
            Err(DateTimeError::Year(1969))
        );
        assert_eq!(
            DateTime::from_fields(10000, 1, 1, 0, 0, 0, 0),
            Err(DateTimeError::Year(10000))
        );
        assert_eq!(
            DateTime::from_fields(2026, 13, 1, 0, 0, 0, 0),
            Err(DateTimeError::Month(13))
        );
        assert_eq!(
            DateTime::from_fields(2026, 0, 1, 0, 0, 0, 0),
            Err(DateTimeError::Month(0))
        );
        assert_eq!(
            DateTime::from_fields(2026, 2, 29, 0, 0, 0, 0),
            Err(DateTimeError::Day {
                year: 2026,
                month: 2,
                day: 29,
                days: 28,
            })
        );
        assert_eq!(
            DateTime::from_fields(2026, 4, 31, 0, 0, 0, 0),
            Err(DateTimeError::Day {
                year: 2026,
                month: 4,
                day: 31,
                days: 30,
            })
        );
        assert_eq!(
            DateTime::from_fields(2026, 1, 1, 24, 0, 0, 0),
            Err(DateTimeError::Hour(24))
        );
        assert_eq!(
            DateTime::from_fields(2026, 1, 1, 0, 60, 0, 0),
            Err(DateTimeError::Minute(60))
        );
        assert_eq!(
            DateTime::from_fields(2026, 1, 1, 0, 0, 60, 0),
            Err(DateTimeError::Second(60))
        );
        assert_eq!(
            DateTime::from_fields(2026, 1, 1, 0, 0, 0, 1000),
            Err(DateTimeError::Millisecond(1000))
        );
    }

    #[test]
    fn extremes_round_trip_without_panicking() -> Result<(), DateTimeError> {
        let max = DateTime::from_fields(9999, 12, 31, 23, 59, 59, 999)?;
        assert_eq!(DateTime::from_epoch_ms(max.to_epoch_ms()?), max);

        let huge = DateTime::from_epoch_ms(u64::MAX);
        assert!(huge.year > 9999);
        assert!(huge.weekday() < 7);

        let epoch = DateTime::from_epoch_ms(0);
        let round_trip = DateTime::from_fields(
            epoch.year,
            i32::from(epoch.month),
            i32::from(epoch.day),
            i32::from(epoch.hour),
            i32::from(epoch.minute),
            i32::from(epoch.second),
            i32::from(epoch.millisecond),
        )?;
        assert_eq!(round_trip.to_epoch_ms()?, 0);
        Ok(())
    }
}
