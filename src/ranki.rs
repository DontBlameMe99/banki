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

/// Reads `new=N learning=N review=N total=N`. Unknown keys are ignored. An
/// invalid value for a known key fails the whole parse even when a later
/// token repeats the key, so the first invalid occurrence is the error
/// reported.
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
    fn test_parse_stats_contract() {
        let stats =
            parse("new=7 learning=2 review=3 total=500").expect("valid stats");
        assert_eq!(
            stats,
            Stats {
                new: 7,
                learning: 2,
                review: 3,
            }
        );
        assert_eq!(stats.due(), 12);
        // Unknown keys and bare words are ignored, even with bad values.
        let junk =
            parse("new=1 learning=2 review=3 total=9 extra=4 hello extra=abc")
                .expect("valid stats");
        assert_eq!(junk.due(), 6);
        // A repeated key keeps its last value.
        let repeated = parse("new=1 new=7 learning=2 review=3 total=9")
            .expect("valid stats");
        assert_eq!(repeated.new, 7);
        // The first invalid count fails the parse, even if a later token
        // repeats the key with a valid value.
        assert_eq!(
            parse("new=abc new=1 learning=2 review=3 total=9")
                .expect_err("bad count"),
            "invalid new count from ranki: abc"
        );
        // Every key must be reported, including an empty sample.
        for missing in ["new", "learning", "review", "total"] {
            let report = [
                ("new", "new=1"),
                ("learning", "learning=2"),
                ("review", "review=3"),
                ("total", "total=9"),
            ]
            .into_iter()
            .filter_map(|(key, token)| (key != missing).then_some(token))
            .collect::<Vec<_>>()
            .join(" ");
            assert_eq!(
                parse(&report).expect_err("missing key"),
                "ranki stats did not report new, learning, review, and total"
            );
        }
        assert_eq!(
            parse("").expect_err("empty sample"),
            "ranki stats did not report new, learning, review, and total"
        );
        // The due sum saturates instead of overflowing.
        let huge = parse("new=9223372036854775807 learning=1 review=1 total=9")
            .expect("valid stats");
        assert_eq!(huge.due(), i64::MAX);
    }

    #[test]
    fn test_sample_failures_are_reported() {
        let cases = [
            (
                Sample {
                    stdout: &[0xff],
                    exit_code: 127,
                    timed_out: true,
                    truncated: true,
                    ..successful("")
                },
                "ranki stats timed out",
            ),
            (
                Sample {
                    stdout: &[0xff],
                    stderr: "bad credentials",
                    exit_code: 1,
                    truncated: true,
                    ..successful("")
                },
                "ranki stats output was truncated",
            ),
            (
                Sample {
                    stdout: &[0xff],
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
    fn test_bad_count_names_its_key() {
        for key in ["new", "learning", "review", "total"] {
            let mut parts: Vec<String> = ["new", "learning", "review", "total"]
                .into_iter()
                .filter(|known| *known != key)
                .map(|known| format!("{known}=1"))
                .collect();
            parts.push(format!("{key}=-1"));
            assert_eq!(
                parse(&parts.join(" ")).expect_err("bad count"),
                format!("invalid {key} count from ranki: -1")
            );
        }
    }
}
