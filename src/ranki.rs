use std::error::Error as StdError;
use std::fmt;
use std::io::{self, ErrorKind};
use std::process::{Command, ExitStatus};
use std::result::Result as StdResult;

pub type Result<T> = StdResult<T, Error>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl StdError for Error {}

#[cfg(test)]
impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Runs `ranki stats`. Tests replace this with a fixed stdout or error.
pub trait Runner {
    fn stats(&self) -> Result<String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CommandRunner;

impl Runner for CommandRunner {
    fn stats(&self) -> Result<String> {
        let output = Command::new("ranki")
            .arg("stats")
            .output()
            .map_err(|error| command_error(&error))?;
        if !output.status.success() {
            let detail =
                String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(exit_error(output.status, &detail));
        }
        String::from_utf8(output.stdout)
            .map_err(|_| Error("ranki stats printed invalid UTF-8".to_owned()))
    }
}

fn command_error(error: &io::Error) -> Error {
    if error.kind() == ErrorKind::NotFound {
        Error("ranki is not installed or not on PATH".to_owned())
    } else {
        Error(format!("could not run ranki stats: {error}"))
    }
}

fn exit_error(status: ExitStatus, detail: &str) -> Error {
    if detail.is_empty() {
        Error(format!("ranki stats exited with {status}"))
    } else {
        Error(format!("ranki stats failed: {detail}"))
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

pub fn sample(runner: &impl Runner) -> Result<Stats> {
    let stdout = runner.stats()?;
    parse(&stdout)
}

/// Reads `new=N learning=N review=N total=N` from ranki's stdout. Other
/// fields are ignored; `total` is validated but never reported as a count.
pub fn parse(stdout: &str) -> Result<Stats> {
    let mut seen_new = None;
    let mut seen_learning = None;
    let mut seen_review = None;
    let mut seen_total = None;
    for token in stdout.split_whitespace() {
        if let Some(value) = token.strip_prefix("new=") {
            seen_new = Some(count("new", value)?);
        } else if let Some(value) = token.strip_prefix("learning=") {
            seen_learning = Some(count("learning", value)?);
        } else if let Some(value) = token.strip_prefix("review=") {
            seen_review = Some(count("review", value)?);
        } else if let Some(value) = token.strip_prefix("total=") {
            seen_total = Some(count("total", value)?);
        }
    }
    let (
        Some(new_count),
        Some(learning_count),
        Some(review_count),
        Some(total_count),
    ) = (seen_new, seen_learning, seen_review, seen_total)
    else {
        return Err(Error(
            "ranki stats did not report new, learning, review, and total"
                .to_owned(),
        ));
    };
    let _ = total_count;
    Ok(Stats {
        new: new_count,
        learning: learning_count,
        review: review_count,
    })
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

    #[derive(Clone)]
    struct FakeRunner {
        stdout: Result<String>,
    }

    impl FakeRunner {
        fn output(text: &str) -> Self {
            Self {
                stdout: Ok(text.to_owned()),
            }
        }

        fn error(message: &str) -> Self {
            Self {
                stdout: Err(Error(message.to_owned())),
            }
        }
    }

    impl Runner for FakeRunner {
        fn stats(&self) -> Result<String> {
            self.stdout.clone()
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
        let runner = FakeRunner::output("new=4 learning=1 review=2 total=99");

        let stats = sample(&runner).expect("stats");

        assert_eq!(stats.due(false), 3);
        assert_eq!(stats.due(true), 7);
    }

    #[test]
    fn test_command_failure_is_reported() {
        let runner = FakeRunner::error("ranki stats failed: bad credentials");

        let error = sample(&runner).expect_err("failed sample");

        assert_eq!(error.to_string(), "ranki stats failed: bad credentials");
    }

    #[test]
    fn test_missing_ranki_is_reported() {
        let runner = FakeRunner::error("ranki is not installed or not on PATH");

        let error = sample(&runner).expect_err("missing ranki");

        assert_eq!(error.to_string(), "ranki is not installed or not on PATH");
    }
}
