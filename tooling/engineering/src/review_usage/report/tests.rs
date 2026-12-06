use super::*;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

fn mentions(problems: &[String], text: &str) -> bool {
    problems.iter().any(|p| p.contains(text))
}

#[test]
fn a_work_directory_that_cannot_hold_a_review_is_named() {
    let work = TempDir::new().unwrap();
    let file = work.path().join("file");
    std::fs::write(&file, "").unwrap();

    for got in [
        report_problems(&file),
        compare_problems(&file),
        fail_open_problems(&repo(), &file).unwrap(),
    ] {
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].starts_with("make "), "{got:?}");
    }
}

#[test]
fn a_write_that_fails_is_named() {
    let work = TempDir::new().unwrap();
    std::fs::create_dir_all(work.path().join("review/logs/lang-rust.jsonl")).unwrap();

    for got in [report_problems(work.path()), compare_problems(work.path())] {
        assert!(got[0].starts_with("write "), "{got:?}");
    }
}

#[test]
fn a_usage_command_that_cannot_write_is_a_failure_and_is_named() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();
    // An output path under a file cannot be made.
    let blocked = work.path().join("review/bundle.md/out");

    let (code, err) = run_usage(work.path(), &blocked, &[]);

    assert_ne!(code, 0, "{err}");
    let got = written(work.path(), &blocked, &[]).unwrap_err();
    assert!(got.starts_with("review-run usage exited "), "{got}");
}

#[test]
fn a_report_that_cannot_be_written_is_named() {
    let work = TempDir::new().unwrap();
    // An output directory that holds a directory by each file's name.
    for file in [usage_report::DATA, usage_report::PAGE] {
        std::fs::create_dir_all(work.path().join("usage").join(file)).unwrap();
    }

    let got = report_problems(work.path());

    assert!(mentions(&got, "exited"), "{got:?}");
}

#[test]
fn a_report_that_is_missing_or_wrong_is_named() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();
    let report = Report::default();

    let got = data_problems(&report);

    assert!(mentions(&got, "lang-rust"), "{got:?}");
    assert!(mentions(&got, "sums the runs"));
    assert!(mentions(&got, "by tier"));
    assert!(mentions(&got, "by class"));
    assert!(mentions(&got, "cost cap"));
    assert!(mentions(&got, "context files quote"));
    assert!(mentions(&got, "bundle's bytes"));
}

#[test]
fn a_run_with_the_wrong_tokens_is_named() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();
    let out = work.path().join("usage");
    assert_eq!(run_usage(work.path(), &out, &[]).0, 0);
    let text = std::fs::read_to_string(out.join(usage_report::DATA)).unwrap();
    let mut report: Report = serde_json::from_str(&text).unwrap();
    report.runs[0].models[0].input_tokens += 1;
    report.runs.iter_mut().for_each(|r| r.models.clear());

    let got = data_problems(&report);

    assert!(mentions(&got, "by class, not the result's"), "{got:?}");
}

#[test]
fn a_page_that_is_not_self_contained_or_is_bare_is_named() {
    let got = page_problems("<script src=\"https://x\"></script>");

    assert!(mentions(&got, "not self-contained"), "{got:?}");
    assert!(mentions(&got, "does not hold \"<svg\""), "{got:?}");
}

#[test]
fn the_checkout_s_report_compares_two_rounds_and_fails_open() {
    let work = TempDir::new().unwrap();

    assert_eq!(compare_problems(work.path()), Vec::<String>::new());
    assert_eq!(
        fail_open_problems(&repo(), work.path()).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn a_previous_report_that_does_not_read_is_a_note_and_no_failure() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();
    let out = work.path().join("usage");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(usage_report::DATA), "{").unwrap();

    let got = run_usage(
        work.path(),
        &out,
        &["--previous", "/nonexistent/usage.json"],
    );

    assert_eq!(got.0, 0, "{}", got.1);
    assert!(got.1.contains("no comparison"), "{}", got.1);
}

#[test]
fn the_outputs_of_a_command_that_wrote_none_or_bad_ones_are_named() {
    let dir = TempDir::new().unwrap();
    let err = outputs(dir.path()).unwrap_err();
    assert!(
        err.starts_with("review-run usage wrote no usage.json"),
        "{err}"
    );

    std::fs::write(dir.path().join(usage_report::DATA), "{").unwrap();
    let err = outputs(dir.path()).unwrap_err();
    assert!(err.starts_with("usage.json does not read"), "{err}");

    std::fs::write(dir.path().join(usage_report::DATA), "{}").unwrap();
    let err = outputs(dir.path()).unwrap_err();
    assert!(
        err.starts_with("review-run usage wrote no report.html"),
        "{err}"
    );

    std::fs::write(dir.path().join(usage_report::PAGE), "x").unwrap();
    assert_eq!(outputs(dir.path()).unwrap().1, "x");
}

#[test]
fn a_page_that_compares_no_rounds_is_named() {
    assert!(comparison_problems("<h2>Against the previous review</h2>").is_empty());
    assert!(mentions(
        &comparison_problems("<h2>Runs</h2>"),
        "compares no rounds"
    ));
}

#[test]
fn a_command_that_does_not_end_in_a_note_beside_both_files_is_named() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();

    let got = noted(work.path(), "nothing wrong", &[], "a note nobody wrote").unwrap();

    assert!(got.contains("not a note beside both files"), "{got}");
}

#[test]
fn a_report_that_can_be_written_where_none_should_be_is_named() {
    let work = TempDir::new().unwrap();
    write_review(work.path()).unwrap();

    let got = fails_to_write(work.path(), &work.path().join("out")).unwrap();

    assert!(got.contains("ended in 0"), "{got}");
}

#[test]
fn inputs_that_cannot_be_made_are_named() {
    let work = TempDir::new().unwrap();
    std::fs::create_dir_all(work.path().join("broken.json")).unwrap();
    let err = unreadable_inputs(work.path()).unwrap_err();
    assert!(err.starts_with("write "), "{err}");

    let work = TempDir::new().unwrap();
    std::fs::create_dir_all(work.path().join("review/logs")).unwrap();
    std::fs::write(work.path().join("review/logs/lang-bad.jsonl"), "").unwrap();
    let err = unreadable_inputs(work.path()).unwrap_err();
    assert!(err.starts_with("make "), "{err}");

    let got = fail_open_problems(&repo(), work.path()).unwrap();
    assert!(mentions(&got, "make "), "{got:?}");
}
