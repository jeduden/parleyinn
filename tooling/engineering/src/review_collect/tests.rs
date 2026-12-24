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

#[test]
fn a_collect_script_that_keeps_another_comment_is_named() {
    let root = testkit::repo_root();
    let copy = testkit::TempDir::new().unwrap();
    fs::create_dir_all(copy.path().join("scripts")).unwrap();
    for script in [POST, COLLECT] {
        let text = fs::read_to_string(root.join(script)).unwrap();
        let drifted = text.replace("| select(.app | not)", "");
        fs::write(copy.path().join(script), drifted).unwrap();
    }
    let work = testkit::TempDir::new().unwrap();

    let got = collect_problems(&Checkout::new(copy.path()), work.path()).unwrap();

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with(COLLECT), "{got:?}");
    let work = testkit::TempDir::new().unwrap();
    let got = ruling_comment_problems(&Checkout::new(copy.path()), work.path()).unwrap();
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("keeps the rulings"), "{got:?}");
}

#[test]
fn a_script_that_is_not_there_fails_the_check() {
    let empty = testkit::TempDir::new().unwrap();
    let work = testkit::TempDir::new().unwrap();

    let got = collect_problems(&Checkout::new(empty.path()), work.path());

    assert!(got.unwrap_err().contains("failed"));
}
