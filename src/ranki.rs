//! The contract with the `ranki` binary.
//!
//! This is the only module that knows the shape of `ranki stats` stdout, so a
//! change on ranki's side lands here and nowhere else.
//!
//! The `Error` messages are user-visible: `main` stores them in the shared
//! cache and `render` prints them in the bar tooltip. Their precedence is
//! therefore part of the behaviour, not an implementation detail — when one
//! sample fails for several reasons at once, the first check in
//! [`parse_sample`] is the message the user reads.

use std::error::Error as StdError;
use std::fmt;
use std::result::Result as StdResult;
use std::str;

pub type Result<T> = StdResult<T, Error>;

/// A message destined for the bar tooltip.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl StdError for Error {}

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// The counts ranki reports, minus `total`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub new: i64,
    pub learning: i64,
    pub review: i64,
}

impl Stats {
    /// Cards learnable now: new, learning, and review from ranki. The `total`
    /// from ranki is all cards, not a daily total, so it is deliberately
    /// absent.
    pub const fn due(&self) -> i64 {
        self.new
            .saturating_add(self.learning)
            .saturating_add(self.review)
    }
}

/// How the `ranki stats` process ended, as reported by Noctalia's runner.
#[derive(Clone, Copy)]
pub enum Status {
    Complete,
    TimedOut,
    Truncated,
}

/// One completed `ranki stats` process from Noctalia's async runner.
#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub stdout: &'a [u8],
    pub stderr: &'a str,
    pub exit_code: i64,
    pub status: Status,
}

/// Turns one sample into stats.
///
/// The checks run in a fixed order — timeout, truncation, exit code, UTF-8,
/// then the body — because with several faults at once the earliest one is the
/// error the user sees.
pub fn parse_sample(sample: Sample<'_>) -> Result<Stats> {
    match sample.status {
        Status::TimedOut => return Err(Error::new("ranki stats timed out")),
        Status::Truncated => {
            return Err(Error::new("ranki stats output was truncated"));
        }
        Status::Complete => {}
    }
    if sample.exit_code != 0 {
        let detail = sample.stderr.trim();
        // Noctalia reports a missing binary as exit code 127 without stderr,
        // which is worth spelling out instead of echoing the code.
        if sample.exit_code == 127 && detail.is_empty() {
            return Err(Error::new("ranki is not installed or not on PATH"));
        }
        return Err(Error::new(if detail.is_empty() {
            format!("ranki stats exited with {}", sample.exit_code)
        } else {
            format!("ranki stats failed: {detail}")
        }));
    }
    let stdout = str::from_utf8(sample.stdout)
        .map_err(|_| Error::new("ranki stats printed invalid UTF-8"))?;
    parse(stdout)
}

/// Reads `new=N learning=N review=N total=N` from ranki's stdout. Other fields
/// are ignored.
pub fn parse(stdout: &str) -> Result<Stats> {
    let mut parsed = Parsed::default();
    for token in stdout.split_whitespace() {
        parsed.record(token)?;
    }
    parsed.into_stats()
}

/// The counts seen in one `ranki stats` output, before `into_stats` decides
/// which of them are required.
#[derive(Default)]
struct Parsed {
    new: Option<i64>,
    learning: Option<i64>,
    review: Option<i64>,
    total: Option<i64>,
}

impl Parsed {
    /// Reads one whitespace-separated `key=value` token. Unknown keys and
    /// tokens without `=` are ignored, and a repeated key keeps its last
    /// value. An invalid value for a known key fails the whole parse even
    /// when a later token repeats the key with a valid value, so the first
    /// invalid occurrence is the error reported.
    fn record(&mut self, token: &str) -> Result<()> {
        let Some((key, value)) = token.split_once('=') else {
            return Ok(());
        };
        let slot = match key {
            "new" => &mut self.new,
            "learning" => &mut self.learning,
            "review" => &mut self.review,
            "total" => &mut self.total,
            _ => return Ok(()),
        };
        *slot = Some(count(key, value)?);
        Ok(())
    }

    /// `total` is required by the contract but never reported: it counts every
    /// card in the collection, not the cards due today.
    fn into_stats(self) -> Result<Stats> {
        let (Some(new), Some(learning), Some(review), Some(_)) =
            (self.new, self.learning, self.review, self.total)
        else {
            return Err(incomplete_stats());
        };
        Ok(Stats {
            new,
            learning,
            review,
        })
    }
}

fn incomplete_stats() -> Error {
    Error::new("ranki stats did not report new, learning, review, and total")
}

/// Counts are non-negative integers; ranki prints nothing else, so anything
/// else is a contract violation reported with the offending value.
fn count(key: &str, value: &str) -> Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|number| *number >= 0)
        .ok_or_else(|| {
            Error::new(format!("invalid {key} count from ranki: {value}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn successful(stdout: &str) -> Sample<'_> {
        Sample {
            stdout: stdout.as_bytes(),
            stderr: "",
            exit_code: 0,
            status: Status::Complete,
        }
    }

    #[test]
    fn test_parse_valid_stats_ignores_total() {
        let stats =
            parse("new=7 learning=2 review=3 total=500").expect("valid stats");

        assert_eq!(stats.new, 7);
        assert_eq!(stats.learning, 2);
        assert_eq!(stats.review, 3);
        assert_eq!(stats.due(), 12);
    }

    #[test]
    fn test_parse_rejects_incomplete_stats() {
        assert!(parse("new=1 learning=2 review=3 total=9\nextra=4").is_ok());
        assert!(parse("new=1 learning=2 review=3").is_err());
        assert!(parse("new=-1 learning=2 review=3 total=9").is_err());
    }

    #[test]
    fn test_due_includes_new() {
        let stats =
            parse_sample(successful("new=4 learning=1 review=2 total=99"))
                .expect("stats");

        assert_eq!(stats.due(), 7);
    }

    #[test]
    fn test_command_failure_is_reported() {
        let error = parse_sample(Sample {
            stdout: b"",
            stderr: "bad credentials",
            exit_code: 1,
            status: Status::Complete,
        })
        .expect_err("failed sample");

        assert_eq!(error.to_string(), "ranki stats failed: bad credentials");
    }

    #[test]
    fn test_missing_ranki_exit_code_is_reported() {
        let error = parse_sample(Sample {
            stdout: b"",
            stderr: "",
            exit_code: 127,
            status: Status::Complete,
        })
        .expect_err("missing ranki");

        assert_eq!(error.to_string(), "ranki is not installed or not on PATH");
    }

    #[test]
    fn test_timeout_and_truncation_are_reported() {
        let timeout = parse_sample(Sample {
            stdout: b"",
            stderr: "",
            exit_code: -1,
            status: Status::TimedOut,
        })
        .expect_err("timeout");
        let truncated = parse_sample(Sample {
            stdout: b"new=4",
            stderr: "",
            exit_code: 0,
            status: Status::Truncated,
        })
        .expect_err("truncated output");

        assert_eq!(timeout.to_string(), "ranki stats timed out");
        assert_eq!(truncated.to_string(), "ranki stats output was truncated");
    }

    #[test]
    fn test_invalid_utf8_is_reported() {
        let error = parse_sample(Sample {
            stdout: &[0xff],
            stderr: "",
            exit_code: 0,
            status: Status::Complete,
        })
        .expect_err("invalid UTF-8");

        assert_eq!(error.to_string(), "ranki stats printed invalid UTF-8");
    }

    #[test]
    fn test_duplicate_keys_use_last_value() {
        let cases = [
            (
                "new=1 learning=2 review=3 total=9 new=7",
                Stats {
                    new: 7,
                    learning: 2,
                    review: 3,
                },
            ),
            (
                "new=1 learning=8 learning=2 review=3 total=9",
                Stats {
                    new: 1,
                    learning: 2,
                    review: 3,
                },
            ),
        ];

        for (stdout, expected) in cases {
            assert_eq!(parse(stdout).expect("valid stats"), expected);
        }
    }

    #[test]
    fn test_parse_rejects_nonnumeric_total() {
        assert_eq!(
            parse("new=1 learning=2 review=3 total=abc")
                .expect_err("invalid total")
                .to_string(),
            "invalid total count from ranki: abc"
        );
    }

    #[test]
    fn test_parse_rejects_empty_stdout() {
        for stdout in ["", "   \n", "extra=4"] {
            assert_eq!(
                parse(stdout).expect_err("empty stdout").to_string(),
                "ranki stats did not report new, learning, review, and total"
            );
        }
    }

    #[test]
    fn test_parse_rejects_invalid_duplicate_wherever_it_appears() {
        for stdout in [
            "new=abc new=7 learning=2 review=3 total=9",
            "new=7 new=abc learning=2 review=3 total=9",
        ] {
            assert_eq!(
                parse(stdout).expect_err("invalid duplicate").to_string(),
                "invalid new count from ranki: abc"
            );
        }
    }

    #[test]
    fn test_parse_rejects_negative_and_overflowing_counts() {
        for stdout in [
            "new=1 learning=-2 review=3 total=9",
            "new=1 learning=2 review=-3 total=9",
            "new=1 learning=2 review=3 total=-9",
            "new=99999999999999999999 learning=2 review=3 total=9",
            "new=1 learning=2 review=3 total=99999999999999999999",
        ] {
            assert!(parse(stdout).is_err(), "{stdout}");
        }
    }

    #[test]
    fn test_due_saturates_instead_of_wrapping() {
        let stats = Stats {
            new: i64::MAX,
            learning: i64::MAX,
            review: i64::MAX,
        };

        assert_eq!(stats.due(), i64::MAX);
    }

    #[test]
    fn test_sample_error_precedence_under_simultaneous_faults() {
        let timed_out = parse_sample(Sample {
            stdout: &[0xff],
            stderr: "",
            exit_code: 127,
            status: Status::TimedOut,
        })
        .expect_err("timeout wins");
        let truncated = parse_sample(Sample {
            stdout: &[0xff],
            stderr: "",
            exit_code: 1,
            status: Status::Truncated,
        })
        .expect_err("truncation wins over exit code");
        let exited = parse_sample(Sample {
            stdout: &[0xff],
            stderr: "boom",
            exit_code: 1,
            status: Status::Complete,
        })
        .expect_err("exit code wins over UTF-8");

        assert_eq!(timed_out.to_string(), "ranki stats timed out");
        assert_eq!(truncated.to_string(), "ranki stats output was truncated");
        assert_eq!(exited.to_string(), "ranki stats failed: boom");
    }

    #[test]
    fn test_missing_ranki_with_stderr_reports_the_stderr() {
        let error = parse_sample(Sample {
            stdout: b"",
            stderr: "shellenum failed",
            exit_code: 127,
            status: Status::Complete,
        })
        .expect_err("failed sample");

        assert_eq!(error.to_string(), "ranki stats failed: shellenum failed");
    }

    #[test]
    fn test_success_ignores_stderr_and_lenient_count_spellings() {
        let stats = parse_sample(Sample {
            stdout: b"new=+7 learning=007 review=3 total=9",
            stderr: "a warning ranki printed anyway",
            exit_code: 0,
            status: Status::Complete,
        })
        .expect("stats");

        assert_eq!(stats.due(), 17);
    }
}
