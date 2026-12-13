//! Philippine PhilHealth (`2-9-1` PIN/PEN, PAN, CF1-CF4 date/time) domain value objects.

use chrono::{NaiveDate, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors raised when validating Philippine PhilHealth identifiers.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PhilHealthValidationError {
    #[error("invalid PhilHealth PIN format; expected 12-digit 2-9-1 (NN-NNNNNNNNN-N)")]
    InvalidPinFormat,
    #[error("invalid PhilHealth Employer PEN format; expected 12-digit 2-9-1 (NN-NNNNNNNNN-N)")]
    InvalidPenFormat,
    #[error("invalid PhilHealth Accreditation Number (PAN) format")]
    InvalidPanFormat,
}

fn is_valid_2_9_1(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 14 || bytes[2] != b'-' || bytes[12] != b'-' {
        return false;
    }
    bytes
        .iter()
        .enumerate()
        .all(|(idx, b)| idx == 2 || idx == 12 || b.is_ascii_digit())
}

/// 12-digit PhilHealth Identification Number (PIN) in canonical `2-9-1` (`NN-NNNNNNNNN-N`) format.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhilHealthPin(String);

impl PhilHealthPin {
    /// Parses and validates a `2-9-1` PhilHealth PIN.
    pub fn parse(raw: &str) -> Result<Self, PhilHealthValidationError> {
        let trimmed = raw.trim();
        if !is_valid_2_9_1(trimmed) {
            return Err(PhilHealthValidationError::InvalidPinFormat);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Returns the canonical `2-9-1` PIN string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the last 4 digits (plus check digit) for non-sensitive tracking refs.
    #[must_use]
    pub fn last_four_digits(&self) -> String {
        let digits: String = self.0.chars().filter(char::is_ascii_digit).collect();
        digits[digits.len().saturating_sub(4)..].to_owned()
    }
}

/// 12-digit PhilHealth Employer Number (PEN) in canonical `2-9-1` (`NN-NNNNNNNNN-N`) format.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhilHealthPen(String);

impl PhilHealthPen {
    /// Parses and validates a `2-9-1` PhilHealth Employer PEN.
    pub fn parse(raw: &str) -> Result<Self, PhilHealthValidationError> {
        let trimmed = raw.trim();
        if !is_valid_2_9_1(trimmed) {
            return Err(PhilHealthValidationError::InvalidPenFormat);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Returns the canonical `2-9-1` PEN string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// PhilHealth Accreditation Number (PAN): Institutional (`H########`) or Professional (`NNNN-NNNNNNN-N`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhilHealthPan {
    Institutional(String),
    Professional(String),
}

impl PhilHealthPan {
    /// Parses either an institutional PAN (`[A-Z]\d{8}`) or professional PAN (`NNNN-NNNNNNN-N`).
    pub fn parse(raw: &str) -> Result<Self, PhilHealthValidationError> {
        let trimmed = raw.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() == 9
            && bytes[0].is_ascii_uppercase()
            && bytes[1..].iter().all(u8::is_ascii_digit)
        {
            return Ok(Self::Institutional(trimmed.to_owned()));
        }
        if bytes.len() == 14
            && bytes[4] == b'-'
            && bytes[12] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || i == 12 || b.is_ascii_digit())
        {
            return Ok(Self::Professional(trimmed.to_owned()));
        }
        Err(PhilHealthValidationError::InvalidPanFormat)
    }
}

/// Formats dates as `MM-DD-YYYY` for PhilHealth CF1–CF4 payloads.
#[must_use]
pub fn format_philhealth_date(date: NaiveDate) -> String {
    date.format("%m-%d-%Y").to_string()
}

/// Formats times in 12-hour `HH:MM AM/PM` for PhilHealth CF1–CF4 payloads.
#[must_use]
pub fn format_philhealth_time_12h(time: NaiveTime) -> String {
    let (is_pm, hour12) = time.hour12();
    let suffix = if is_pm { "PM" } else { "AM" };
    format!("{hour12:02}:{:02} {suffix}", time.minute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_and_pen_enforce_2_9_1_format() {
        let pin = PhilHealthPin::parse("12-345678901-2").expect("valid pin");
        assert_eq!(pin.as_str(), "12-345678901-2");
        assert_eq!(pin.last_four_digits(), "9012");

        assert_eq!(
            PhilHealthPin::parse("123456789012"),
            Err(PhilHealthValidationError::InvalidPinFormat)
        );
        assert_eq!(
            PhilHealthPin::parse("12-34567890A-2"),
            Err(PhilHealthValidationError::InvalidPinFormat)
        );

        let pen = PhilHealthPen::parse("01-987654321-0").expect("valid pen");
        assert_eq!(pen.as_str(), "01-987654321-0");
        assert_eq!(
            PhilHealthPen::parse("01-98765432-0"),
            Err(PhilHealthValidationError::InvalidPenFormat)
        );
    }

    #[test]
    fn pan_and_cf_datetime_formats_match_philhealth_spec() {
        assert_eq!(
            PhilHealthPan::parse("H12345678"),
            Ok(PhilHealthPan::Institutional("H12345678".to_owned()))
        );
        assert_eq!(
            PhilHealthPan::parse("1234-5678901-2"),
            Ok(PhilHealthPan::Professional("1234-5678901-2".to_owned()))
        );
        assert_eq!(
            PhilHealthPan::parse("BAD-PAN"),
            Err(PhilHealthValidationError::InvalidPanFormat)
        );

        let d = NaiveDate::from_ymd_opt(2026, 12, 9).expect("date");
        assert_eq!(format_philhealth_date(d), "12-09-2026");

        let morning = NaiveTime::from_hms_opt(7, 5, 0).expect("time");
        let afternoon = NaiveTime::from_hms_opt(15, 30, 0).expect("time");
        assert_eq!(format_philhealth_time_12h(morning), "07:05 AM");
        assert_eq!(format_philhealth_time_12h(afternoon), "03:30 PM");
    }
}
