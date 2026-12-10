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
    fn test_junk_after_a_complete_set_is_ignored() {
        let stats =
            parse("new=1 learning=2 review=3 total=9 extra=4 hello extra=abc")
                .expect("valid stats");
        assert_eq!(
            stats,
            Stats {
                new: 1,
                learning: 2,
                review: 3,
            }
        );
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
    fn test_success_ignores_stderr_and_lenient_count_spellings() {
        let stats = parse_sample(Sample {
            stdout: b"new=+7 learning=007 review=3 total=9",
            stderr: "a warning ranki printed anyway",
            ..successful("")
        })
        .expect("stats");
        assert_eq!(stats.due(), 17);
    }

    /// One whitespace separated token of a `ranki stats` line, named by what
    /// the parser should do with it.
    #[derive(Clone, Debug)]
    enum Token {
        Valid(&'static str, i64),
        Signed(&'static str, i64),
        Invalid(&'static str, &'static str),
        Ignored(&'static str),
    }

    impl Token {
        fn text(&self) -> String {
            match self {
                Self::Valid(key, value) => format!("{key}={value}"),
                Self::Signed(key, value) => format!("{key}=+{value}"),
                Self::Invalid(key, value) => format!("{key}={value}"),
                Self::Ignored(text) => (*text).to_owned(),
            }
        }
    }

    /// Folds a token stream the way the contract reads: the first invalid
    /// count for a known key fails the parse, a repeated key keeps its last
    /// value, and every other token is ignored.
    fn oracle(tokens: &[Token]) -> StdResult<Stats, String> {
        let mut counts: [Option<i64>; 4] = [None, None, None, None];
        tokens
            .iter()
            .try_for_each(|token| record(&mut counts, token).map(|_| ()))?;
        match counts {
            [Some(new), Some(learning), Some(review), Some(_total)] => {
                Ok(Stats {
                    new,
                    learning,
                    review,
                })
            }
            _ => Err(
                "ranki stats did not report new, learning, review, and total"
                    .to_owned(),
            ),
        }
    }

    fn record(
        counts: &mut [Option<i64>; 4],
        token: &Token,
    ) -> StdResult<i64, String> {
        match token {
            Token::Valid(key, value) | Token::Signed(key, value) => {
                Ok(store(counts, key, *value))
            }
            Token::Invalid(key, value) => Err(invalid_count(key, value)),
            Token::Ignored(_) => Ok(0),
        }
    }

    fn store(counts: &mut [Option<i64>; 4], key: &str, value: i64) -> i64 {
        *slot(counts, key) = Some(value);
        value
    }

    fn slot<'a>(
        counts: &'a mut [Option<i64>; 4],
        key: &str,
    ) -> &'a mut Option<i64> {
        match key {
            "new" => &mut counts[0],
            "learning" => &mut counts[1],
            "review" => &mut counts[2],
            _ => &mut counts[3],
        }
    }

    fn invalid_count(key: &str, value: &str) -> String {
        format!("invalid {key} count from ranki: {value}")
    }

    /// The sample outcome the contract order dictates: timeout, truncation,
    /// exit code, then UTF-8, then the body.
    fn oracle_sample(sample: Sample<'_>) -> StdResult<Stats, String> {
        if sample.timed_out {
            return Err("ranki stats timed out".to_owned());
        }
        if sample.truncated {
            return Err("ranki stats output was truncated".to_owned());
        }
        if sample.exit_code != 0 {
            return Err(exit_message(sample));
        }
        oracle_body(sample.stdout)
    }

    fn exit_message(sample: Sample<'_>) -> String {
        let detail = sample.stderr.trim();
        if sample.exit_code == 127 && detail.is_empty() {
            return "ranki is not installed or not on PATH".to_owned();
        }
        if detail.is_empty() {
            format!("ranki stats exited with {}", sample.exit_code)
        } else {
            format!("ranki stats failed: {detail}")
        }
    }

    fn oracle_body(stdout: &[u8]) -> StdResult<Stats, String> {
        if stdout == b"new=1 learning=2 review=3 total=9" {
            return Ok(Stats {
                new: 1,
                learning: 2,
                review: 3,
            });
        }
        if stdout == b"new=1" {
            return Err(
                "ranki stats did not report new, learning, review, and total"
                    .to_owned(),
            );
        }
        if str::from_utf8(stdout).is_err() {
            return Err("ranki stats printed invalid UTF-8".to_owned());
        }
        Err("unmodeled stdout in test grid".to_owned())
    }

    fn check_sample(sample: Sample<'_>) {
        match (oracle_sample(sample), parse_sample(sample)) {
            (Ok(want), Ok(got)) => assert_eq!(got, want),
            (Err(want), Err(error)) => assert_eq!(error, want),
            (want, got) => panic!("sample mismatch: {want:?} vs {got:?}"),
        }
    }

    #[test]
    fn prop_sample_faults_are_reported_in_contract_order() {
        for code in 0_usize..180 {
            check_sample_at(code);
        }
    }

    fn check_sample_at(code: usize) {
        let stdouts: [&[u8]; 3] =
            [b"new=1 learning=2 review=3 total=9", b"new=1", &[0xff]];
        let stderrs = ["", " boom ", "bad credentials"];
        let exits = [-1, 0, 1, 127, 2];
        let flags = code.div_euclid(45);
        check_sample(Sample {
            stdout: stdouts[code.rem_euclid(3)],
            stderr: stderrs[code.div_euclid(3).rem_euclid(3)],
            exit_code: exits[code.div_euclid(9).rem_euclid(5)],
            timed_out: flags.rem_euclid(2) == 1,
            truncated: flags.div_euclid(2) == 1,
        });
    }

    #[test]
    fn prop_parse_matches_model_over_token_streams() {
        let alphabet = token_alphabet();
        for separator in [" ", "\n\t "] {
            check_alphabet(&alphabet, separator);
        }
    }

    fn token_alphabet() -> [Token; 13] {
        [
            Token::Valid("new", 1),
            Token::Valid("new", 7),
            Token::Valid("learning", 2),
            Token::Valid("review", 3),
            Token::Signed("review", 5),
            Token::Valid("total", 9),
            Token::Invalid("total", "abc"),
            Token::Invalid("new", "-1"),
            Token::Ignored("extra=4"),
            Token::Ignored("extra=abc"),
            Token::Ignored("hello"),
            Token::Ignored("=2"),
            Token::Ignored("NEW=3"),
        ]
    }

    fn check_alphabet(alphabet: &[Token], separator: &str) {
        let total = (0..5).fold((0_usize, 1_usize), |(sum, power), _| {
            (
                sum.saturating_add(power),
                power.saturating_mul(alphabet.len()),
            )
        });
        for code in 0..total.0 {
            check_token_stream(&decode(alphabet, code), separator);
        }
    }

    /// Every token stream of length up to four, and no longer ones: code 0
    /// is the empty stream, then lengths one to four in base `alphabet.len()`.
    /// Four is the shortest length that can satisfy the parse contract.
    fn decode(alphabet: &[Token], code: usize) -> Vec<Token> {
        let (len, mut rest) = stream_shape(code, alphabet.len());
        let mut tokens = Vec::with_capacity(len);
        for _ in 0..len {
            tokens.push(alphabet[rest.rem_euclid(alphabet.len())].clone());
            rest = rest.div_euclid(alphabet.len());
        }
        tokens
    }

    fn stream_shape(code: usize, base: usize) -> (usize, usize) {
        let pair = base.saturating_mul(base);
        let triple = pair.saturating_mul(base);
        if code == 0 {
            (0, 0)
        } else if code <= base {
            (1, code.saturating_sub(1))
        } else if code <= base.saturating_add(pair) {
            (2, code.saturating_sub(base.saturating_add(1)))
        } else if code <= base.saturating_add(pair).saturating_add(triple) {
            (
                3,
                code.saturating_sub(
                    base.saturating_add(pair).saturating_add(1),
                ),
            )
        } else {
            (
                4,
                code.saturating_sub(
                    base.saturating_add(pair)
                        .saturating_add(triple)
                        .saturating_add(1),
                ),
            )
        }
    }

    fn check_token_stream(tokens: &[Token], separator: &str) {
        let text = tokens
            .iter()
            .map(Token::text)
            .collect::<Vec<_>>()
            .join(separator);
        assert_eq!(
            parse(&text),
            oracle(tokens),
            "separator: {separator:?}, tokens: {tokens:?}"
        );
    }

    #[test]
    fn prop_due_sums_new_learning_and_review_and_ignores_total() {
        for code in 0..64 {
            check_counts_at(code);
        }
    }

    fn check_counts_at(code: usize) {
        let values = [0, 1, 7, i64::MAX];
        let new = values[code.div_euclid(16)];
        let learning = values[code.div_euclid(4).rem_euclid(4)];
        let review = values[code.rem_euclid(4)];
        check_counts(new, learning, review);
    }

    fn check_counts(new: i64, learning: i64, review: i64) {
        let totals = [0, 500, i64::MAX];
        let parsed: Vec<Stats> = totals
            .iter()
            .map(|total| {
                parse(&format!(
                    "new={new} learning={learning} review={review} total={total}"
                ))
                .expect("valid stats")
            })
            .collect();
        assert!(parsed.iter().all(|stats| *stats == parsed[0]));
        assert_eq!(
            parsed[0],
            Stats {
                new,
                learning,
                review,
            }
        );
        assert_eq!(
            parsed[0].due(),
            new.saturating_add(learning).saturating_add(review)
        );
    }

    #[test]
    fn prop_any_bad_count_for_any_key_is_named_in_the_error() {
        let keys = ["new", "learning", "review", "total"];
        let bad =
            ["-1", "abc", "1x", "", "1.5", "+", "99999999999999999999999"];
        for code in 0_usize..28 {
            check_bad_count(
                &keys,
                keys[code.div_euclid(7)],
                bad[code.rem_euclid(7)],
            );
        }
    }

    fn check_bad_count(keys: &[&'static str], key: &str, value: &str) {
        let mut parts: Vec<String> = keys
            .iter()
            .filter(|known| **known != key)
            .map(|known| format!("{known}=1"))
            .collect();
        parts.push(format!("{key}={value}"));
        let text = parts.join(" ");
        assert_eq!(
            parse(&text).expect_err("bad count"),
            format!("invalid {key} count from ranki: {value}"),
            "{text}"
        );
    }
}
