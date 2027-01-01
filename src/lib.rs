#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

pub mod analysis;
pub mod cli;
pub mod json;
pub mod png;
pub mod run;
pub mod sha256;

use std::fmt;

pub use analysis::{
    Analysis, Finding, Kind, Limits, Region, analyze, contrast_ratio, parse_hex, parse_regions,
    read_limits,
};
pub use json::Json;
pub use run::{NamedFile, RunInput, RunOutput, run};

/// Tool name written to every report.
pub const TOOL_NAME: &str = "visual-legibility-report";

/// The single error type of the library. `code` is stable and machine readable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    code: &'static str,
    message: String,
}

impl Error {
    /// Builds an error; the message is cut to 200 characters.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message: String = message.into();
        Self {
            code,
            message: message.chars().take(200).collect(),
        }
    }

    /// Stable machine-readable code, for example `jpeg-input` or `invalid-json`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// Human-readable message (at most 200 characters).
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// Formats seconds since the Unix epoch as an ISO 8601 UTC date-time.
#[must_use]
pub fn iso_date(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
