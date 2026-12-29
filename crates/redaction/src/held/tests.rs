use super::*;
use crate::Redactor;

/// The rule set, whose rules come first, with `patterns` after its nine.
fn redactor(patterns: &[&str]) -> Redactor {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_owned()).collect();

    Redactor::new(&patterns).unwrap().0
}

fn at(start: u64, end: u64, rule: usize) -> Match {
    Match { start, rule, end }
}

/// Every match of `r` in `text`, at the offset 100, with `allowance` bytes
/// to read, and what is left of those; none at the scan limit.
fn found(r: &Redactor, text: &str, mut allowance: u64) -> Option<(Vec<Match>, u64)> {
    let found: Result<Vec<_>, _> = Matches::new(&r.rules, text, 100, &mut allowance).collect();

    Some((found.ok()?, allowance))
}

#[test]
fn matches_come_in_order_from_each_stretch_between_two_scanned_on_its_own() {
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
    assert_eq!(found(&r, "nothing", 7), Some((Vec::new(), 0)));
}

#[test]
fn matches_end_when_their_scans_ask_for_more_than_they_may_read() {
    let r = redactor(&["ACME"]);

    assert_eq!(found(&r, "a ACME b", 12), Some((vec![at(102, 106, 9)], 0)));
    assert_eq!(found(&r, "a ACME b", 11), None);
    let mut allowance = 0;
    let mut matches = Matches::new(&r.rules, "a ACME b", 0, &mut allowance);
    assert!(matches!(matches.next(), Some(Err(Halt::Limited))));
    assert!(matches.next().is_none());
}

#[test]
fn matches_that_overlap_are_one_of_the_first_but_neighbours_are_not() {
    let r = redactor(&["ACME-[0-9]{8}", "1 AKIA", "[0-9]z", "z{2}"]);

    let overlap = found(&r, "x ACME-11111111 AKIAIOSFODNN7EXAMPLE y", 1000).unwrap();
    assert_eq!(overlap.0, [at(102, 136, 9)]);
    let chain = found(&r, "ACME-111111119zzzz", 1000).unwrap();
    assert_eq!(
        chain.0,
        [at(100, 113, 9), at(113, 116, 11), at(116, 118, 12)]
    );
}

/// What is held at a time: of a scan, one match a rule, however many the
/// text holds.
#[test]
fn a_text_of_many_matches_leaves_few_to_give() {
    let r = redactor(&["a"]);
    let text = "a ".repeat(10_000);
    let mut allowance = 1 << 20;
    let mut matches = Matches::new(&r.rules, &text, 0, &mut allowance);

    let mut most = 0;
    let mut count = 0;
    while matches.next().is_some() {
        most = most.max(matches.left.len());
        count += 1;
    }

    assert_eq!(count, 10_000);
    assert!(most <= 2, "{most} left to give");
}
