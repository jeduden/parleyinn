use super::*;

#[test]
fn the_checkout_s_scripts_keep_only_a_real_consent() {
    let checkout = Checkout::new(&testkit::repo_root());
    let work = testkit::TempDir::new().unwrap();

    assert_eq!(
        collect_problems(&checkout, work.path()),
        Ok(Vec::<String>::new())
    );
}

#[test]
fn the_checkout_s_script_keeps_only_the_stakeholder_s_rulings() {
    let checkout = Checkout::new(&testkit::repo_root());
    let work = testkit::TempDir::new().unwrap();

    assert_eq!(
        ruling_comment_problems(&checkout, work.path()),
        Ok(Vec::<String>::new())
    );
}

/// The checkout's two scripts, the collecting one with `to` in place of
/// `from`, in a checkout of their own.
fn drifted(from: &str, to: &str) -> (testkit::TempDir, Checkout) {
    let root = testkit::repo_root();
    let copy = testkit::TempDir::new().unwrap();
    fs::create_dir_all(copy.path().join("scripts")).unwrap();
    fs::copy(root.join(POST), copy.path().join(POST)).unwrap();
    let text = fs::read_to_string(root.join(COLLECT)).unwrap();
    assert!(text.contains(from), "{from}");
    fs::write(copy.path().join(COLLECT), text.replace(from, to)).unwrap();
    let checkout = Checkout::new(copy.path());

    (copy, checkout)
}

/// What the check of the rulings says of the script drifted so.
fn rulings_with(from: &str, to: &str) -> Vec<String> {
    let (_copy, checkout) = drifted(from, to);
    let work = testkit::TempDir::new().unwrap();

    ruling_comment_problems(&checkout, work.path()).unwrap()
}

#[test]
fn a_collect_script_that_keeps_another_comment_is_named() {
    let (_copy, checkout) = drifted("| select(.app | not)", "");
    let work = testkit::TempDir::new().unwrap();

    let got = collect_problems(&checkout, work.path()).unwrap();

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with(COLLECT), "{got:?}");
}

#[test]
fn a_collect_script_that_keeps_another_comment_as_a_ruling_is_named() {
    let got = rulings_with("| select(.app | not)", "");

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("keeps the rulings"), "{got:?}");
}

#[test]
fn a_collect_script_that_keeps_the_rulings_where_an_agent_may_read_them_is_named() {
    let kept = "> \"$RUNNER_TEMP/rulings.json\"";
    let both = format!("| tee rulings.json {kept}");
    for to in ["> rulings.json", &both, "> /dev/null"] {
        let got = rulings_with(kept, to);

        assert_eq!(got.len(), 1, "{to}: {got:?}");
        assert!(got[0].starts_with(COLLECT), "{to}: {got:?}");
        assert!(
            got[0].contains("alone, outside the trees the agents read"),
            "{to}: {got:?}"
        );
    }
}

#[test]
fn a_collect_script_whose_rulings_the_review_does_not_read_or_apply_is_named() {
    for (from, to, why) in [
        (
            "{ at, body }",
            "{ when: .at, body }",
            "unknown field `when`",
        ),
        ("{ comments: $kept,", "{ comments: [],", "Ok([None, None])"),
    ] {
        let got = rulings_with(from, to);

        assert_eq!(got.len(), 2, "{to}: {got:?}");
        assert!(got[0].contains("keeps the rulings"), "{to}: {got:?}");
        assert!(got[1].starts_with("review-run reads "), "{to}: {got:?}");
        assert!(got[1].contains(why), "{to}: {got:?}");
    }
}

#[test]
fn a_script_that_is_not_there_fails_the_check() {
    let empty = testkit::TempDir::new().unwrap();
    let work = testkit::TempDir::new().unwrap();

    let got = collect_problems(&Checkout::new(empty.path()), work.path());

    assert!(got.unwrap_err().contains("failed"));
}
