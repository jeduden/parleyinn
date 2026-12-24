use testkit::TempDir;

use super::*;

fn plan(root: &Path, since: Option<&str>) -> (u8, String, String) {
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let code = run_plan(root, since, &mut out, &mut log);
    let text = |b| String::from_utf8(b).unwrap();
    (code, text(out), text(log))
}

#[test]
fn a_full_run_takes_every_shard_and_says_so() {
    let (code, out, log) = plan(&testkit::repo_root(), None);
    let total = crate::cases().len();

    assert_eq!(code, 0);
    assert_eq!(
        out,
        "shards=[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23]\nfull=true\n"
    );
    assert_eq!(
        log,
        format!("drift: {total} of {total} cases selected, 24 shards\n")
    );
}

#[test]
fn a_change_that_affects_no_case_still_takes_one_shard_and_is_no_full_run() {
    let total = crate::cases().len();

    let (code, out, log) = plan(&testkit::repo_root(), Some("HEAD"));

    assert_eq!(code, 0);
    assert_eq!(out, "shards=[0]\nfull=false\n");
    assert_eq!(
        log,
        format!("drift: 0 of {total} cases selected, 1 shards\n")
    );
}

#[test]
fn a_selection_that_fails_exits_1_and_prints_no_shards() {
    let tmp = TempDir::new().unwrap();

    let (code, out, log) = plan(tmp.path(), Some("no-such-revision"));

    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(
        log.starts_with("drift: git diff no-such-revision HEAD"),
        "{log}"
    );
}

#[test]
fn an_output_that_cannot_be_written_exits_1() {
    let mut log = Vec::new();
    let mut full: &mut [u8] = &mut [];

    let code = run_plan(&testkit::repo_root(), None, &mut full, &mut log);

    assert_eq!(code, 1);
    assert!(String::from_utf8(log).unwrap().contains("cannot write"));
}
