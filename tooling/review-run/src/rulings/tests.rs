use review_gate::REVIEW_PATH;

use super::*;
use crate::findings::REVIEW_RUN;
use crate::findings::identity::Fid;

const A: &str = "0a1b2c3d4e5f";
const B: &str = "ffffffffffff";

fn finding(path: &str, severity: &str, body: &str) -> Finding {
    Finding {
        path: path.to_owned(),
        line: 3,
        severity: severity.to_owned(),
        body: body.to_owned(),
    }
}

fn rulable(handle: &str, severity: &str) -> Rulable {
    Rulable {
        handle: handle.to_owned(),
        finding: finding("a.rs", severity, "x — I2"),
        stalled: None,
    }
}

/// An outcome that requests changes on `rulable` and the review's own
/// findings `own`.
fn raised(rulable: Vec<Rulable>, own: Vec<Finding>) -> Raised {
    Raised {
        outcome: ReviewOutcome {
            verdict: REQUEST_CHANGES_VERDICT.to_owned(),
            summary: "s.".to_owned(),
            findings: own,
            ..ReviewOutcome::default()
        },
        rulable,
    }
}

/// The rulings the comments `bodies`, one after another, state.
fn rulings(bodies: &[&str]) -> Rulings {
    let comments: Vec<serde_json::Value> = bodies
        .iter()
        .enumerate()
        .map(|(n, body)| serde_json::json!({"at": format!("2026-01-01T00:00:{n:02}Z"), "body": body}))
        .collect();
    let text = serde_json::json!({"comments": comments, "refused": 0}).to_string();
    Rulings::parse(&text).unwrap()
}

#[test]
fn a_ruling_names_a_handle_a_kind_and_a_reason() {
    for (body, want) in [
        (format!("ruling: {A} accepted — fine"), Kind::Accepted),
        (
            format!(" Ruling: `{A}` rejected - wrong\r\n"),
            Kind::Rejected,
        ),
        (format!("ruling:[{A}] Accepted -- fine"), Kind::Accepted),
        (
            format!("ruling: {} rejected–no", A.to_uppercase()),
            Kind::Rejected,
        ),
    ] {
        assert_eq!(ruling(&body), Some((A.to_owned(), want)), "{body}");
    }
}

#[test]
fn a_line_in_no_form_of_a_ruling_is_none() {
    for body in [
        "ruling".to_owned(),
        "ruling:".to_owned(),
        format!("ruling: {A}"),
        format!("ruling: {A} accepted"),
        format!("ruling: {A} accepted —  "),
        format!("ruling: {A} accepted fine"),
        format!("ruling: {A} deferred — later"),
        format!("ruling: {A} not accepted — x"),
        "ruling: `` accepted — x".to_owned(),
        format!("a ruling: {A} accepted — x"),
    ] {
        assert_eq!(ruling(&body), None, "{body}");
    }
}

#[test]
fn each_line_of_a_comment_is_a_ruling_of_its_own() {
    let both = format!("ruling: {A} accepted — x\r\n\r\n   \n  Ruling: `{B}` rejected - y\n");

    let got = rulings(&[&both]);

    assert_eq!(got.on(Some(A)), Some(Kind::Accepted));
    assert_eq!(got.on(Some(B)), Some(Kind::Rejected));
    assert_eq!(got.malformed, 0, "an empty or blank line is none");
}

#[test]
fn a_line_that_is_no_ruling_is_counted_and_keeps_none_beside_it_from_counting() {
    let mixed = format!("ruling: {A} accepted — x\nrulling: {B} rejected — y\nand so on");

    let got = rulings(&[&mixed]);

    assert_eq!(got.on(Some(A)), Some(Kind::Accepted));
    assert_eq!(got.on(Some(B)), None);
    assert_eq!(got.malformed, 2);
}

#[test]
fn the_last_line_on_a_finding_in_one_comment_holds_and_a_later_comment_replaces_it() {
    let first = format!("ruling: {A} rejected — x\nruling: {A} accepted — y");
    let later = format!("ruling: {A} rejected — z");

    let one = rulings(&[&first]);
    let two = rulings(&[&first, &later]);

    assert_eq!(one.on(Some(A)), Some(Kind::Accepted));
    assert_eq!(one.idle(&BTreeSet::from([A])), (0, 1));
    assert_eq!(two.on(Some(A)), Some(Kind::Rejected));
    assert_eq!(two.idle(&BTreeSet::from([A])), (0, 2));
}

#[test]
fn the_last_ruling_on_a_finding_in_time_holds() {
    let text = format!(
        r#"{{"comments": [
            {{"at": "2026-01-01T00:00:09Z", "body": "ruling: {A} rejected — y"}},
            {{"at": "2026-01-01T00:00:01Z", "body": "ruling: {A} accepted — x"}},
            {{"at": "2026-01-01T00:00:02Z", "body": "ruling: please"}}], "refused": 2}}"#
    );

    let got = Rulings::parse(&text).unwrap();

    assert_eq!(got.on(Some(A)), Some(Kind::Rejected));
    assert_eq!((got.on(Some(B)), got.on(None)), (None, None));
    assert_eq!((got.malformed, got.refused), (1, 2));
}

#[test]
fn a_file_of_another_shape_is_refused() {
    let err = Rulings::parse("[]").unwrap_err();
    assert!(err.starts_with("malformed rulings: "), "{err}");
    let err = Raised::parse("{}").unwrap_err();
    assert!(
        err.starts_with("malformed review outcome as raised: "),
        "{err}"
    );
}

#[test]
fn a_file_of_rulings_that_does_not_read_is_named_with_why() {
    let dir = testkit::TempDir::new().unwrap();
    let path = dir.path().join("rulings.json");
    let at = path.display().to_string();

    assert_eq!(
        Rulings::read(&at),
        Err(format!("read {at}: No such file or directory (os error 2)"))
    );
    std::fs::write(&path, "{").unwrap();
    assert_eq!(
        Rulings::read(&at),
        Err(format!(
            "{at}: malformed rulings: EOF while parsing an object at line 1 column 1"
        ))
    );
    std::fs::write(&path, r#"{"comments":[],"refused":2}"#).unwrap();
    assert_eq!(Rulings::read(&at).unwrap().refused, 2);
}

#[test]
fn an_outcome_as_raised_reads_back() {
    let mut r = rulable(A, BLOCKING);
    r.stalled = Some(finding("a.rs", BLOCKING, "stalled: x"));
    let kept = raised(vec![r, rulable(B, NIT)], Vec::new());

    let text = serde_json::to_string(&kept).unwrap();

    assert_eq!(Raised::parse(&text).unwrap(), kept);
}

#[test]
fn an_outcome_as_raised_the_gate_would_refuse_is_refused_in_the_gate_s_words() {
    let mut kept = raised(vec![rulable(A, BLOCKING)], Vec::new());
    kept.outcome.verdict = "maybe".to_owned();
    let text = serde_json::to_string(&kept).unwrap();

    assert_eq!(
        Raised::parse(&text).unwrap_err(),
        "malformed review outcome as raised: review: malformed review outcome: verdict \
         \"maybe\" is neither approve nor request_changes"
    );
}

#[test]
fn an_outcome_no_ruling_names_shows_each_handle_and_how_to_rule() {
    let mut r = rulable(A, BLOCKING);
    r.stalled = Some(finding("a.rs", BLOCKING, "stalled: x"));

    let got = raised(vec![r], Vec::new()).settle(&Rulings::default());

    let bodies: Vec<&str> = got
        .outcome
        .findings
        .iter()
        .map(|f| f.body.as_str())
        .collect();
    assert_eq!(
        bodies,
        [format!("[{A}] x — I2"), format!("[{A}] stalled: x")]
    );
    assert_eq!(got.outcome.verdict, REQUEST_CHANGES_VERDICT);
    assert_eq!(
        got.outcome.summary,
        "s. To settle a finding, the stakeholder comments only \
         `ruling: <handle> accepted|rejected — <reason>`, one a line for several, the handle being the one in brackets: \
         accepted lets the finding stand, rejected says it is wrong."
    );
    assert_eq!((got.settled, got.stalled), (0, 1));
    assert_eq!(got.lines(), "settled=0\nrulings_ignored=0\n");
}

#[test]
fn a_handle_stands_first_before_a_text_that_is_empty_or_opens_with_a_bracket() {
    let accepted = rulings(&[&format!("ruling: {A} accepted — x")]);
    for text in ["", &format!("[{B}] x"), "[x](y) z"] {
        let mut r = rulable(A, BLOCKING);
        r.finding.body = text.to_owned();
        r.stalled = Some(finding("a.rs", BLOCKING, text));
        let kept = raised(vec![r], Vec::new());
        let bodies = |rulings: &Rulings| -> Vec<String> {
            let found = kept.settle(rulings).outcome.findings;
            found.into_iter().map(|f| f.body).collect()
        };

        let shown = format!("[{A}] {text}");
        assert_eq!(bodies(&Rulings::default()), [shown.clone(), shown]);
        assert_eq!(
            bodies(&accepted),
            [format!(
                "[{A}] settled, accepted by a stakeholder ruling: {text}"
            )]
        );
    }
}

#[test]
fn a_ruling_of_either_kind_settles_its_finding_and_its_stall_so_the_outcome_approves() {
    for kind in ["accepted", "rejected"] {
        let mut r = rulable(A, BLOCKING);
        r.stalled = Some(finding("a.rs", BLOCKING, "stalled: x"));
        let comment = format!("ruling: {A} {kind} — a reason of its own");

        let got = raised(vec![r, rulable(B, NIT)], Vec::new()).settle(&rulings(&[&comment]));

        assert_eq!(got.outcome.verdict, APPROVE_VERDICT);
        assert_eq!(got.outcome.findings.len(), 2);
        assert_eq!(got.outcome.findings[0].severity, NIT);
        assert_eq!(
            got.outcome.findings[0].body,
            format!("[{A}] settled, {kind} by a stakeholder ruling: x — I2")
        );
        assert_eq!(
            got.outcome.summary,
            "s. Settled by a stakeholder ruling: 1."
        );
        assert_eq!((got.settled, got.stalled), (1, 0));
        assert_eq!(got.lines(), "settled=1\nrulings_ignored=0\n");
    }
}

#[test]
fn a_blocking_finding_no_ruling_settled_still_requests_changes() {
    let comment = format!("ruling: {A} accepted — x");
    let own = finding(REVIEW_PATH, BLOCKING, "lang-rust did not run");

    for left in [
        raised(vec![rulable(A, BLOCKING), rulable(B, BLOCKING)], Vec::new()),
        raised(vec![rulable(A, BLOCKING)], vec![own]),
    ] {
        let got = left.settle(&rulings(&[&comment]));

        assert_eq!(got.outcome.verdict, REQUEST_CHANGES_VERDICT);
        assert_eq!((got.settled, open_blocking(&got.outcome)), (1, 1));
    }
}

#[test]
fn a_settled_nit_or_an_interdiff_round_turns_no_verdict() {
    let comment = format!("ruling: {A} accepted — x");
    let nit = raised(vec![rulable(A, NIT)], Vec::new());
    let mut round = raised(vec![rulable(A, BLOCKING)], Vec::new());
    round.outcome.interdiff = true;

    for r in [nit, round] {
        let got = r.settle(&rulings(&[&comment]));

        assert_eq!(got.outcome.verdict, REQUEST_CHANGES_VERDICT);
        assert_eq!((got.settled, open_blocking(&got.outcome)), (1, 0));
    }
}

#[test]
fn each_comment_that_settled_nothing_is_counted_with_why_and_none_of_its_text() {
    let on = |handle: &str, kind: &str| format!("ruling: {handle} {kind} — secret");
    let mut given = rulings(&[
        &on(A, "accepted"),
        &on(B, "accepted"),
        "ruling: secret",
        &on(A, "accepted"),
        &on(B, "rejected"),
        &on(A, "rejected"),
    ]);
    given.refused = 2;

    let got = raised(vec![rulable(A, BLOCKING)], Vec::new()).settle(&given);

    assert_eq!(
        got.lines(),
        "settled=1\nrulings_ignored=7 (2 from no code owner, posted through an app or edited; \
         1 not in the form of one; 2 naming no finding of this review; 2 replaced by a later \
         ruling on the same finding)\n"
    );
    assert_eq!(
        got.outcome.findings[0].body,
        format!("[{A}] settled, rejected by a stakeholder ruling: x — I2")
    );
    assert!(!format!("{:?}", got.outcome).contains("secret"));
}

#[test]
fn a_ruling_naming_no_finding_settles_nothing() {
    let got = raised(vec![rulable(A, BLOCKING)], Vec::new())
        .settle(&rulings(&[&format!("ruling: {B} accepted — x")]));

    assert_eq!(got.outcome.verdict, REQUEST_CHANGES_VERDICT);
    assert_eq!(
        got.lines(),
        "settled=0\nrulings_ignored=1 (1 naming no finding of this review)\n"
    );
}

#[test]
fn an_outcome_is_raised_with_what_a_ruling_can_settle_apart() {
    let (a, b) = (finding("a.rs", BLOCKING, "x"), finding("b.rs", NIT, "y"));
    let own = finding(REVIEW_PATH, BLOCKING, "lang-rust did not run");
    let late = finding(REVIEW_PATH, BLOCKING, "no handle was given for it");
    let outcome = ReviewOutcome {
        verdict: APPROVE_VERDICT.to_owned(),
        findings: vec![a.clone(), own.clone(), b.clone(), late.clone()],
        ..ReviewOutcome::default()
    };
    let (stall, other) = (
        finding("a.rs", BLOCKING, "stalled: a"),
        finding("c.rs", BLOCKING, "stalled: c"),
    );

    let got = Raised::of(
        outcome,
        vec![Some(A.to_owned()), None, Some(B.to_owned())],
        vec![(Some(A.to_owned()), stall.clone()), (None, other.clone())],
    );

    assert_eq!(got.outcome.findings, [own, late, other]);
    assert_eq!(got.outcome.verdict, REQUEST_CHANGES_VERDICT);
    let kept: Vec<_> = got
        .rulable
        .into_iter()
        .map(|r| (r.handle, r.finding, r.stalled))
        .collect();
    assert_eq!(
        kept,
        [(A.to_owned(), a, Some(stall)), (B.to_owned(), b, None),]
    );
}

/// A blocking finding on `path` a review kept, `agent`'s.
fn kept(agent: &str, path: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "x"),
        line: 3,
        severity: BLOCKING.to_owned(),
        agent: agent.to_owned(),
        body: "x".to_owned(),
        first_seen_run: "h".to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

#[test]
fn a_kept_finding_is_open_unless_a_ruling_that_can_settle_it_did() {
    let (a, b) = (kept("review-code", "a.rs"), kept("review-code", "b.rs"));
    let own = kept(REVIEW_RUN, REVIEW_PATH);
    let found = [a.clone(), b.clone(), own.clone()];
    let ruled = [&a, &own].map(|t| format!("ruling: {} rejected — wrong", t.fid.handle()));

    let open = rulings(&[&ruled[0], &ruled[1]]).open(&found);

    assert_eq!(open, [b, own]);
    assert_eq!(Rulings::default().open(&found), found);
}
