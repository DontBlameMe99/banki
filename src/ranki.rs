use std::error::Error as StdError;
use std::fmt;
use std::result::Result as StdResult;
use std::str;

pub type Result<T> = StdResult<T, Error>;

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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub new: i64,
    pub learning: i64,
    pub review: i64,
}

impl Stats {
    /// Cards learnable now. The `total` from ranki is all cards, not a daily
    /// total, so it is deliberately absent here.
    pub const fn due(&self, include_new: bool) -> i64 {
        let learning = self.learning.saturating_add(self.review);
        if include_new {
            learning.saturating_add(self.new)
        } else {
            learning
        }
    }
}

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

/// Reads `new=N learning=N review=N total=N` from ranki's stdout. Other
/// fields are ignored; `total` is validated but never reported as a count.
#[derive(Default)]
struct Parsed {
    new: Option<i64>,
    learning: Option<i64>,
    review: Option<i64>,
    total: Option<i64>,
}

impl Parsed {
    fn record(&mut self, token: &str) -> Result<()> {
        if let Some(value) = token.strip_prefix("new=") {
            self.new = Some(count("new", value)?);
        } else if let Some(value) = token.strip_prefix("learning=") {
            self.learning = Some(count("learning", value)?);
        } else if let Some(value) = token.strip_prefix("review=") {
            self.review = Some(count("review", value)?);
        } else if let Some(value) = token.strip_prefix("total=") {
            self.total = Some(count("total", value)?);
        }
        Ok(())
    }

    fn into_stats(self) -> Result<Stats> {
        if self.total.is_none() {
            return Err(incomplete_stats());
        }
        Ok(Stats {
            new: self.new.ok_or_else(incomplete_stats)?,
            learning: self.learning.ok_or_else(incomplete_stats)?,
            review: self.review.ok_or_else(incomplete_stats)?,
        })
    }
}

fn incomplete_stats() -> Error {
    Error(
        "ranki stats did not report new, learning, review, and total"
            .to_owned(),
    )
}

pub fn parse(stdout: &str) -> Result<Stats> {
    let mut parsed = Parsed::default();
    for token in stdout.split_whitespace() {
        parsed.record(token)?;
    }
    parsed.into_stats()
}

fn count(key: &str, value: &str) -> Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|number| *number >= 0)
        .ok_or_else(|| {
            Error(format!("invalid {key} count from ranki: {value}"))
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
        assert_eq!(stats.due(false), 5);
        assert_eq!(stats.due(true), 12);
    }

    #[test]
    fn test_parse_rejects_incomplete_stats() {
        assert!(parse("new=1 learning=2 review=3 total=9\nextra=4").is_ok());
        assert!(parse("new=1 learning=2 review=3").is_err());
        assert!(parse("new=-1 learning=2 review=3 total=9").is_err());
    }

    #[test]
    fn test_include_new_adds_new_to_due() {
        let stats =
            parse_sample(successful("new=4 learning=1 review=2 total=99"))
                .expect("stats");

        assert_eq!(stats.due(false), 3);
        assert_eq!(stats.due(true), 7);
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
}
