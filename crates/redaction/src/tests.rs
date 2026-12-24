use super::account::HarnessAccountIdentifiers;
use super::{
    Match, PatternRefused, Piece, Redacted, Redactor, SCAN_LIMIT_MARKER, extra_pattern, index,
    literal_end, merged, pieces,
};

const AWS: &str = "AKIAIOSFODNN7EXAMPLE";

fn redactor(extra: &[&str]) -> Redactor {
    let extra: Vec<String> = extra.iter().map(|p| (*p).to_owned()).collect();
    let (r, refused) = Redactor::new(&extra).unwrap();
    assert!(refused.is_empty());

    r
}

#[test]
fn extra_pattern_names_the_principals_nth_pattern() {
    assert_eq!(extra_pattern(1), "extra_pattern_1");
}

#[test]
fn redact_text_replaces_each_secret_with_its_rules_marker() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let out = r.redact_text(&format!("a {AWS} b ACME-12345678 c"));
    assert_eq!(
        out,
        Redacted {
            text: "a [REDACTED:aws_access_key] b [REDACTED:extra_pattern_1] c".to_owned(),
            rules: vec!["aws_access_key".to_owned(), "extra_pattern_1".to_owned()],
            limited: false,
        }
    );
    let clean = r.redact_text("nothing here");
    assert_eq!(clean.text, "nothing here");
    assert!(clean.rules.is_empty());
}

#[test]
fn overlapping_matches_merge_into_the_first_rules_marker() {
    let r = redactor(&["EXAMPLE tail"]);
    let out = r.redact_text(&format!("{AWS} tail!"));
    assert_eq!(out.text, "[REDACTED:aws_access_key]!");
    assert_eq!(out.rules, ["aws_access_key"]);
}

/// The match of the rule `rule` from `start` to `end`.
fn at(start: u64, end: u64, rule: usize) -> Match {
    Match { start, rule, end }
}

#[test]
fn matches_are_sorted_by_where_they_start_and_then_by_rule() {
    let mut matches = [at(2, 3, 1), at(0, 9, 4), at(2, 8, 0), at(2, 9, 0)];

    matches.sort_unstable();

    assert_eq!(
        matches,
        [at(0, 9, 4), at(2, 8, 0), at(2, 9, 0), at(2, 3, 1)]
    );
}

#[test]
fn a_match_takes_in_one_that_overlaps_it_but_no_neighbour() {
    let mut first = at(0, 4, 1);

    assert!(first.merges(at(2, 6, 0)) && first == at(0, 6, 1));
    assert!(first.merges(at(3, 5, 0)) && first == at(0, 6, 1));
    assert!(!first.merges(at(6, 8, 0)) && first == at(0, 6, 1));
}

#[test]
fn merged_joins_overlaps_but_not_neighbours() {
    assert_eq!(
        merged(vec![at(0, 4, 1), at(2, 6, 0), at(6, 8, 2), at(7, 7, 3)]),
        [at(0, 6, 1), at(6, 8, 2)]
    );
    assert!(merged(Vec::new()).is_empty());
}

#[test]
fn an_offset_is_an_index() {
    assert_eq!(index(7), 7);
}

#[test]
fn a_refused_pattern_is_named_and_the_rest_still_apply() {
    let extra = vec!["(".to_owned(), "ACME".to_owned()];
    let (r, refused) = Redactor::new(&extra).unwrap();
    assert_eq!(refused.len(), 1);
    let PatternRefused { rule, .. } = &refused[0];
    assert_eq!(rule, "extra_pattern_1");
    assert_eq!(
        refused[0].to_string(),
        "redaction pattern extra_pattern_1 refused"
    );
    assert!(std::error::Error::source(&refused[0]).is_some());
    assert_eq!(r.redact_text("ACME").text, "[REDACTED:extra_pattern_2]");
}

#[test]
fn with_identifiers_redacts_the_harness_account_ahead_of_extra_patterns() {
    let mut ids = HarnessAccountIdentifiers::default();
    ids.learn(r#"{"attachment":{"type":"session_context","context":{"userEmail":"is user@example.com."}}}"#);
    let r = redactor(&["user@example"]).with_identifiers(&ids).unwrap();
    let out = r.redact_text("from user@example.com");
    assert_eq!(out.text, "from [REDACTED:account_email]");
    let none = redactor(&[])
        .with_identifiers(&HarnessAccountIdentifiers::default())
        .unwrap();
    assert_eq!(
        none.redact_text("user@example.com").text,
        "user@example.com"
    );
}

#[test]
fn redact_line_keeps_a_clean_line_byte_for_byte() {
    let r = redactor(&[]);
    let line = r#"{"b": 1,  "a": "x"}"#;
    assert_eq!(r.redact_line(line).text, line);
}

#[test]
fn redact_line_rewrites_a_json_line_with_an_escaped_secret() {
    let r = redactor(&[]);
    let line = r#"{"t":"AKIAIOSFODNN7EXAMPLE"}"#;
    let out = r.redact_line(line);
    assert_eq!(out.text, r#"{"t":"[REDACTED:aws_access_key]"}"#);
    assert_eq!(out.rules, ["aws_access_key"]);
}

#[test]
fn redact_line_redacts_raw_text_that_is_no_json() {
    let r = redactor(&[]);
    let out = r.redact_line(&format!("{{broken {AWS}"));
    assert_eq!(out.text, "{broken [REDACTED:aws_access_key]");
}

#[test]
fn a_marker_carries_nothing_of_the_secret() {
    let r = redactor(&[]);
    let out = r.redact_text(AWS);
    assert!(!out.text.contains("AKIA"));
    assert!(!out.text.contains("EXAMPLE"));
}

#[test]
fn redact_line_finds_a_secret_a_duplicate_key_hides_from_the_parser() {
    let r = redactor(&[]);
    let line = r#"{"a":"AKIAIOSFODNN7EXAMPLE","a":"x"}"#;
    let out = r.redact_line(line);
    assert_eq!(out.text, r#"{"a":"[REDACTED:aws_access_key]","a":"x"}"#);
    let escaped = r#"{"a":"AKIAIOSFODNN7EXAMPLE","a":"x"}"#;
    assert_eq!(r.redact_line(escaped).text, out.text);
}

#[test]
fn redact_line_decodes_each_string_of_a_line_that_is_no_json() {
    let r = redactor(&[]);
    let truncated = r#"{"a":"AKIAIOSFODNN7EXAMPLE","b":"cut"#;
    let out = r.redact_line(truncated);
    assert_eq!(out.text, r#"{"a":"[REDACTED:aws_access_key]","b":"cut"#);
    let bare = "plain AKIAIOSFODNN7EXAMPLE \"quoted\\\"AKIAIOSFODNN7EXAMPLE\"";
    let out = r.redact_line(bare);
    assert_eq!(out.rules.len(), 2);
    assert!(!out.text.contains("AKIA"), "{}", out.text);
    let lone = r#"{"a":"\ud800 AKIAIOSFODNN7EXAMPLE"}"#;
    assert!(!r.redact_line(lone).text.contains("AKIA"));
}

#[test]
fn redact_line_keeps_everything_but_the_redacted_strings_byte_for_byte() {
    let r = redactor(&[]);
    let line = r#"{"b": 1,  "a": "k AKIAIOSFODNN7EXAMPLE", "n": 2.50}"#;
    assert_eq!(
        r.redact_line(line).text,
        r#"{"b": 1,  "a": "k [REDACTED:aws_access_key]", "n": 2.50}"#
    );
}

#[test]
fn pieces_cut_a_line_at_its_string_literals() {
    assert_eq!(
        pieces(r#"{"a": "b\"c", x"open"#),
        [
            Piece::Between("{"),
            Piece::String(r#""a""#),
            Piece::Between(": "),
            Piece::String(r#""b\"c""#),
            Piece::Between(", x"),
            Piece::String(r#""open"#),
        ]
    );
    assert!(pieces("").is_empty());
    // An escape at the very end runs past it, and the literal ends there.
    assert_eq!(literal_end(b"ab\\", 0), 3);
}

#[test]
fn redact_text_redacts_a_secret_a_later_replacement_uncovers() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let out = r.redact_text(&format!("{AWS}ACME-12345678"));
    assert_eq!(
        out.text,
        "[REDACTED:aws_access_key][REDACTED:extra_pattern_1]"
    );
    assert_eq!(out.rules, ["aws_access_key", "extra_pattern_1"]);
    assert_eq!(r.redact_text(&out.text).text, out.text);
}

#[test]
fn redact_text_lists_rules_in_marker_order_across_uncovered_secrets() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let out = r.redact_text(&format!(
        "ACME-11111111 {AWS}ACME-22222222 {AWS}ACME-33333333"
    ));
    assert_eq!(
        out.rules,
        [
            "extra_pattern_1",
            "aws_access_key",
            "extra_pattern_1",
            "aws_access_key",
            "extra_pattern_1"
        ]
    );
}

#[test]
fn redact_text_never_matches_inside_a_marker() {
    let r = redactor(&["ACME-[0-9]{8}", "REDACTED", "[a-z_]{4,}"]);
    let out = r.redact_text(&format!("{AWS}ACME-12345678"));
    assert_eq!(
        out.text,
        "[REDACTED:aws_access_key][REDACTED:extra_pattern_1]"
    );
    assert_eq!(out.rules, ["aws_access_key", "extra_pattern_1"]);
    let single = r.redact_text(AWS);
    assert_eq!(single.text, "[REDACTED:aws_access_key]");
    assert_eq!(single.rules, ["aws_access_key"]);
}

#[test]
fn redact_text_settles_many_secrets_each_hidden_by_a_pattern() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let out = r.redact_text(&format!("{AWS}ACME-12345678").repeat(500));
    assert_eq!(out.rules.len(), 1000);
    assert!(!out.text.contains("AKIA"));
}

#[test]
fn redact_text_writes_nothing_of_a_chain_that_reaches_the_scan_limit() {
    let r = redactor(&[]);
    let key = format!("AIza{}", "a".repeat(35));
    let out = r.redact_text(&key.repeat(20_000));
    assert!(out.limited);
    assert_eq!(out.text, SCAN_LIMIT_MARKER);
    assert!(out.rules.is_empty());
}

#[test]
fn redact_text_settles_a_short_chain_within_the_budget() {
    let r = redactor(&[]);
    let key = format!("AIza{}", "a".repeat(35));
    let out = r.redact_text(&key.repeat(4));
    assert_eq!(out.rules, ["google_api_key"; 4]);
    assert_eq!(out.text, "[REDACTED:google_api_key]".repeat(4));
    assert!(!out.limited);
}

#[test]
fn redact_line_replaces_only_the_string_that_reached_the_scan_limit() {
    let r = redactor(&[]);
    let key = format!("AIza{}", "a".repeat(35));
    let line = format!(
        "{{\"a\":\"{}\",\"b\":\"x\",\"c\":\"{AWS}\"}}",
        key.repeat(20_000)
    );
    let out = r.redact_line(&line);
    assert!(out.limited);
    assert_eq!(
        out.text,
        "{\"a\":\"[REDACTED:redaction_scan_limit]\",\"b\":\"x\",\"c\":\"[REDACTED:aws_access_key]\"}"
    );
    assert_eq!(out.rules, ["aws_access_key"]);
    serde_json::from_str::<serde_json::Value>(&out.text).unwrap();
    let raw = r.redact_line(&format!("{{broken {}", key.repeat(20_000)));
    assert_eq!(raw.text, SCAN_LIMIT_MARKER);
    let undecodable = r.redact_line(&format!("\"{}", key.repeat(20_000)));
    assert_eq!(undecodable.text, format!("\"{SCAN_LIMIT_MARKER}\""));
    assert!(!r.redact_line(r#"{"a":"x"}"#).limited);
}

/// Every match in `text`, at the offset 100, with `allowance` bytes to
/// read, in order, and what is left of those.
fn found(r: &Redactor, text: &str, mut allowance: u64) -> Option<(Vec<Match>, u64)> {
    let mut found = Vec::new();
    r.find(text, 100, &mut allowance, (usize::MAX, &mut found))?;
    found.sort_unstable();

    Some((found, allowance))
}

/// SEC-05 bounds the matches held of a string longer than 6 MiB, whose
/// search gives `find` the most: those past it are never added.
#[test]
fn find_adds_no_more_matches_than_may_be_held() {
    let r = redactor(&["ACME"]);
    let of = |most| {
        let mut found = vec![];
        let done = r.find("ACME ACME", 0, &mut 100, (most, &mut found));
        (done.is_some(), found.len())
    };

    assert_eq!(of(2), (true, 2));
    assert_eq!(of(1), (false, 0));
}

#[test]
fn find_scans_each_stretch_between_two_matches_on_its_own() {
    let r = redactor(&["ACME", r"\Ax", r"y\z"]);

    // The scans read all 9 bytes, the 2 and the 1 between two matches, and
    // the 1 a match in the first of those leaves.
    assert_eq!(
        found(&r, "xayACMExy", 100),
        Some((
            vec![
                at(100, 101, 10),
                at(102, 103, 11),
                at(103, 107, 9),
                at(107, 108, 10),
                at(108, 109, 11)
            ],
            100 - 9 - 2 - 1 - 1
        ))
    );
    assert_eq!(found(&r, "", 0), Some((Vec::new(), 0)));
}

#[test]
fn find_ends_when_its_scans_ask_for_more_than_they_may_read() {
    let r = redactor(&["ACME"]);

    assert_eq!(found(&r, "a ACME b", 12), Some((vec![at(102, 106, 9)], 0)));
    assert_eq!(found(&r, "a ACME b", 11), None);
}

#[test]
fn matches_lists_the_merged_spans_of_every_rule_in_order() {
    let r = redactor(&["ACME-[0-9]{8}", "1 AKIA"]);
    let piece = format!("x ACME-11111111 {AWS} y");
    let matches = r.matches(&piece, 40);
    assert_eq!(matches, [at(42, 76, 9)]);
    let matches = r.matches(&piece[..15], 0);
    assert_eq!(matches, [at(2, 15, 9)]);
    assert!(r.matches("nothing", 0).is_empty());
}

#[test]
fn a_text_whose_scans_pass_the_scan_limit_is_its_marker() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let key = format!("AIza{}", "a".repeat(35));
    for text in [
        key.repeat(20_000),
        format!("{AWS}ACME-12345678").repeat(500),
        format!("{} tail", key.repeat(9)),
        "nothing here".to_owned(),
    ] {
        let out = r.redact_text(&text);
        assert_eq!(out.limited, text.starts_with("AIza") && text.len() > 400);
        assert_eq!(out.text == SCAN_LIMIT_MARKER, out.limited);
    }
}

/// What the tests draw at random, the same from the same seed.
pub(crate) struct Draw(u64);

impl Draw {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// A number below `n`.
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;

        usize::try_from(self.0 % n as u64).unwrap()
    }

    /// One of `of`.
    pub(crate) fn of<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}
