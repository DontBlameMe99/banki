//! The contract with the `ranki` binary: parsing `ranki stats` output.
//! Error strings reach the bar tooltip, and their precedence in
//! `parse_sample` (timeout, truncation, exit code, UTF-8, body) decides
//! which message the user sees when several faults coincide.

use std::result::Result as StdResult;
use std::str;

pub type Result<T> = StdResult<T, String>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub new: i64,
    pub learning: i64,
    pub review: i64,
}

impl Stats {
    /// Cards learnable now. Ranki's `total` counts every card, so it is
    /// required by the parse but never shown.
    pub const fn due(&self) -> i64 {
        self.new
            .saturating_add(self.learning)
            .saturating_add(self.review)
    }
}

/// One completed `ranki stats` process from Noctalia's async runner.
#[expect(
    clippy::struct_excessive_bools,
    reason = "timed_out and truncated are independent runner flags"
)]
#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub stdout: &'a [u8],
    pub stderr: &'a str,
    pub exit_code: i64,
    pub timed_out: bool,
    pub truncated: bool,
}

pub fn parse_sample(sample: Sample<'_>) -> Result<Stats> {
    if sample.timed_out {
        return Err("ranki stats timed out".to_owned());
    }
    if sample.truncated {
        return Err("ranki stats output was truncated".to_owned());
    }
    if sample.exit_code != 0 {
        let detail = sample.stderr.trim();
        // Exit 127 with no stderr is how a missing binary is reported.
        if sample.exit_code == 127 && detail.is_empty() {
            return Err("ranki is not installed or not on PATH".to_owned());
        }
        return Err(if detail.is_empty() {
            format!("ranki stats exited with {}", sample.exit_code)
        } else {
            format!("ranki stats failed: {detail}")
        });
    }
    let stdout = str::from_utf8(sample.stdout)
        .map_err(|_| "ranki stats printed invalid UTF-8".to_owned())?;
    parse(stdout)
}

/// Reads `new=N learning=N review=N total=N`. Unknown keys are ignored and
/// a repeated key keeps its last value. An invalid value for a known key
/// fails the whole parse even when a later token repeats the key, so the
/// first invalid occurrence is the error reported.
pub fn parse(stdout: &str) -> Result<Stats> {
    let (mut new, mut learning, mut review, mut total) =
        (None, None, None, None);
    for token in stdout.split_whitespace() {
        let Some((key, value)) = token.split_once('=') else {
            continue;
        };
        let slot = match key {
            "new" => &mut new,
            "learning" => &mut learning,
            "review" => &mut review,
            "total" => &mut total,
            _ => continue,
        };
        *slot = Some(count(key, value)?);
    }
    match (new, learning, review, total) {
        (
            Some(new_count),
            Some(learning_count),
            Some(review_count),
            Some(_),
        ) => Ok(Stats {
            new: new_count,
            learning: learning_count,
            review: review_count,
        }),
        _ => Err(
            "ranki stats did not report new, learning, review, and total"
                .to_owned(),
        ),
    }
}

fn count(key: &str, value: &str) -> Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|number| *number >= 0)
        .ok_or_else(|| format!("invalid {key} count from ranki: {value}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn successful(stdout: &str) -> Sample<'_> {
        Sample {
            stdout: stdout.as_bytes(),
            stderr: "",
            exit_code: 0,
            timed_out: false,
            truncated: false,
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
    fn test_sample_failures_are_reported() {
        let cases = [
            (
                Sample {
                    stderr: "bad credentials",
                    exit_code: 1,
                    ..successful("")
                },
                "ranki stats failed: bad credentials",
            ),
            (
                Sample {
                    exit_code: 127,
                    ..successful("")
                },
                "ranki is not installed or not on PATH",
            ),
            (
                Sample {
                    stderr: "shellenum failed",
                    exit_code: 127,
                    ..successful("")
                },
                "ranki stats failed: shellenum failed",
            ),
            (
                Sample {
                    exit_code: -1,
                    timed_out: true,
                    ..successful("")
                },
                "ranki stats timed out",
            ),
            (
                Sample {
                    stdout: b"new=4",
                    truncated: true,
                    ..successful("")
                },
                "ranki stats output was truncated",
            ),
            (
                Sample {
                    stdout: &[0xff],
                    ..successful("")
                },
                "ranki stats printed invalid UTF-8",
            ),
            (
                Sample {
                    exit_code: 3,
                    ..successful("")
                },
                "ranki stats exited with 3",
            ),
        ];
        for (sample, expected) in cases {
            assert_eq!(
                parse_sample(sample).expect_err("failed sample"),
                expected
            );
        }
    }

    #[test]
    fn test_duplicate_keys_use_last_value() {
        let one = parse("new=1 learning=2 review=3 total=9 new=7")
            .expect("valid stats");
        assert_eq!(one.new, 7);
        let two = parse("new=1 learning=8 learning=2 review=3 total=9")
            .expect("valid stats");
        assert_eq!(two.learning, 2);
    }

    #[test]
    fn test_parse_rejects_nonnumeric_total() {
        assert_eq!(
            parse("new=1 learning=2 review=3 total=abc")
                .expect_err("invalid total"),
            "invalid total count from ranki: abc"
        );
    }

    #[test]
    fn test_parse_rejects_empty_stdout() {
        for stdout in ["", "   \n", "extra=4"] {
            assert_eq!(
                parse(stdout).expect_err("empty stdout"),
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
                parse(stdout).expect_err("invalid duplicate"),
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
            exit_code: 127,
            timed_out: true,
            ..successful("")
        })
        .expect_err("timeout wins");
        let truncated = parse_sample(Sample {
            stdout: &[0xff],
            exit_code: 1,
            truncated: true,
            ..successful("")
        })
        .expect_err("truncation wins over exit code");
        let exited = parse_sample(Sample {
            stdout: &[0xff],
            stderr: "boom",
            exit_code: 1,
            ..successful("")
        })
        .expect_err("exit code wins over UTF-8");
        assert_eq!(timed_out, "ranki stats timed out");
        assert_eq!(truncated, "ranki stats output was truncated");
        assert_eq!(exited, "ranki stats failed: boom");
    }

    #[test]
    fn test_success_ignores_stderr_and_lenient_count_spellings() {
        let stats = parse_sample(Sample {
            stdout: b"new=+7 learning=007 review=3 total=9",
            stderr: "a warning ranki printed anyway",
            ..successful("")
        })
        .expect("stats");
        assert_eq!(stats.due(), 17);
    }
}
