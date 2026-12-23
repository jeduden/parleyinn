use std::io::Cursor;

use super::*;
use crate::rule::tests::unwalkable;

fn rules(patterns: &[&str]) -> Vec<RedactionRule> {
    let rules = patterns.iter().map(|p| RedactionRule::new("rule", p));

    rules.collect::<Result<_, _>>().unwrap()
}

/// `patterns` walked over all of `text`, and over the parts `doubts`
/// name, with an overlap of 8 bytes; hands `check` what was found and
/// whether the doubts hid any of it.
fn found(patterns: &[&str], text: &str, doubts: &[Doubt], check: impl FnOnce(&Far<'_>, bool)) {
    let rules = rules(patterns);
    let mut source = Cursor::new(text.as_bytes().to_vec());
    let mut windows = Windows::new(&mut source, false, 0, 40);
    let mut far = Far::new(&rules, 8).unwrap();
    far.find(&mut windows).unwrap();
    let hid = far.settle(&mut windows, doubts.to_vec()).unwrap();
    // Settled once, a doubt hides nothing more.
    assert!(!far.settle(&mut windows, doubts.to_vec()).unwrap());

    check(&far, hid);
}

/// A doubt of what any rule may match in the part `from` to `to`.
fn doubt(from: u64, to: u64) -> Doubt {
    Doubt {
        from,
        to,
        cuts: Vec::new(),
        rule: None,
        short: None,
    }
}

#[test]
fn a_match_longer_than_the_overlap_is_found_however_far_it_ends() {
    let text = format!("a BEGIN{}END BEGINEND b", "x ".repeat(100));

    found(&["BEGIN[^E]*END", "BEGIN"], &text, &[], |far, _| {
        assert!(far.program(0).is_some() && far.program(1).is_none());
        assert_eq!(far.next(0, 0), Some((2, 210)));
        assert_eq!(far.next(0, 3), None, "a match no longer is left out");
        assert_eq!(far.next(1, 0), None);
        assert!(far.knows(0, (2, 210)) && !far.knows(0, (2, 211)));
    });
}

#[test]
fn a_search_goes_back_to_where_the_match_before_ended() {
    // From each `q` the search reads to the end, and finds only the `q`.
    let text = format!("qq {}zz qqqqqqqqqq", "- ".repeat(60));

    found(&["q(?:[^!]*!)?", "zz q+"], &text, &[], |far, _| {
        assert_eq!(far.next(0, 0), None);
        assert_eq!(far.next(1, 0), Some((123, 136)));
    });
}

#[test]
fn a_doubt_finds_what_matches_only_in_its_part() {
    let text = format!("{}MARK rest", "k".repeat(60));

    found(&[r"k+\b"], &text, &[doubt(0, 60)], |far, hid| {
        assert!(hid);
        assert_eq!(
            (far.next(0, 0), far.next_inner(0, 0)),
            (None, Some((0, 60)))
        );
        assert!(far.knows(0, (0, 60)));
    });
}

#[test]
fn a_doubt_of_one_rule_asks_only_what_starts_its_part() {
    let text = format!("MARK{} rest", "k".repeat(60));
    let of = |from| Doubt {
        rule: Some(0),
        ..doubt(from, 68)
    };

    found(&[r"\bk+"], &text, &[of(4)], |far, _| {
        assert_eq!(far.next_inner(0, 0), Some((4, 64)));
    });
    found(&[r"\bk+"], &text, &[of(3)], |far, hid| {
        assert!(!hid && far.next_inner(0, 0).is_none());
    });
}

#[test]
fn a_doubt_asks_for_its_shorter_part_when_all_of_it_hides_nothing() {
    let text = format!("{}MARK rest", "k".repeat(60));
    let asked = Doubt {
        cuts: vec![62, 60],
        ..doubt(0, 64)
    };

    found(&["k{9,}$"], &text, &[asked], |far, _| {
        assert_eq!(far.next_inner(0, 0), Some((0, 60)));
    });
}

#[test]
fn a_short_match_is_kept_where_a_doubt_asks_for_it_and_its_part_ends() {
    let text = "kk kkMARK rest";
    let short = |short| Doubt {
        short,
        ..doubt(0, 5)
    };

    found(&[r"k{2}\b"], text, &[short(Some(5))], |far, _| {
        assert_eq!(far.next_inner(0, 0), Some((3, 5)));
    });
    found(
        &[r"k{2}\b"],
        text,
        &[short(None), short(Some(3))],
        |far, hid| {
            assert!(!hid && far.next_inner(0, 0).is_none());
        },
    );
}

#[test]
fn a_rule_that_cannot_be_walked_halts_at_the_scan_limit() {
    assert!(matches!(Far::new(&[unwalkable()], 8), Err(Halt::Limited)));
}

#[test]
fn readings_past_the_scan_limit_halt() {
    let rules = rules(&["k+"]);
    let text = "k ".repeat(100);
    let mut source = Cursor::new(text.into_bytes());
    let mut windows = Windows::new(&mut source, false, 0, 40);
    let mut far = Far::new(&rules, 8).unwrap();
    far.find(&mut windows).unwrap();

    for _ in 1..SCAN_LIMIT_FACTOR {
        far.takes_all().unwrap();
    }
    assert!(matches!(far.takes_all(), Err(Halt::Limited)));
}
