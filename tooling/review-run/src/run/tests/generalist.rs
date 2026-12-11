//! What a generalist's run is handed: no report of its own, its
//! specialists' report files, its weighing pack written before it
//! starts, and each place its specialists reported.

use super::*;

#[test]
fn a_generalist_s_run_writes_no_report() {
    let dir = workdir();
    let host = FakeHost::new(fake::either);

    review_with(&host, dir.path(), &plan(DISPATCH));

    let reports: Vec<String> = fs::read_dir(dir.path().join("review/reports"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        !reports.iter().any(|r| r.starts_with("review-")),
        "{reports:?}"
    );
    assert_eq!(reports.len(), 3);
}

#[test]
fn a_generalist_is_told_its_specialists_report_files_and_reads_only() {
    let dir = workdir();
    let host = FakeHost::new(fake::either);

    review_with(&host, dir.path(), &plan(DISPATCH));

    let calls = host.calls.lock().unwrap().clone();
    let code = calls.iter().find(|c| agent_of(c) == "review-code").unwrap();
    assert_eq!(arg_after(code, "--allowedTools"), TOOLS);
    assert_eq!(arg_after(code, "--max-turns"), "40");
    let prompt = prompt_of(code);
    assert!(
        prompt.contains(
            "reports, `review/reports/lang-rust.md`, `review/reports/test-engineer-unit.md`, whole"
        ),
        "{prompt}"
    );
    assert!(prompt.contains("The review class is standard"), "{prompt}");
    assert!(prompt.contains("the change touches 2 ids"), "{prompt}");
    assert!(prompt.contains("`review/packs/review-code.md`"), "{prompt}");
    assert!(!prompt.contains("review/bundle.md"), "{prompt}");
}

#[test]
fn a_generalist_s_pack_is_written_from_its_specialists_reports_before_it_starts() {
    let dir = workdir();
    let seen = std::sync::Arc::new(Mutex::new(String::new()));
    let at = std::sync::Arc::clone(&seen);
    let root = dir.path().to_path_buf();
    let host = FakeHost::new(move |c| {
        if agent_of(c) == "review-code" {
            let pack = fs::read_to_string(root.join("review/packs/review-code.md"));
            *at.lock().unwrap() = pack.unwrap_or_default();
        }
        fake::either(c)
    });

    review_with(&host, dir.path(), &plan(DISPATCH));

    let pack = seen.lock().unwrap().clone();
    assert!(pack.starts_with("# Weighing pack\n"), "{pack}");
    assert!(pack.contains("Class: **standard**"), "{pack}");
    assert!(
        pack.contains("### `lang-rust`, `review/reports/lang-rust.md`"),
        "{pack}"
    );
    assert!(pack.contains("src/a.rs:3"), "{pack}");
    assert!(!dir.path().join("review/packs/lang-rust.md").exists());
}

#[test]
fn a_generalist_whose_pack_cannot_be_written_does_not_run_and_says_why() {
    let dir = workdir();
    fs::create_dir_all(dir.path().join("review")).unwrap();
    fs::write(dir.path().join("review/packs"), "a file").unwrap();
    let host = FakeHost::new(fake::either);

    let runs = review_with(
        &host,
        dir.path(),
        &plan(r#"{"review-code": ["lang-rust"]}"#),
    );

    let code = runs.iter().find(|r| r.name == "review-code").unwrap();
    let why = code.failure.as_deref().unwrap();
    assert!(why.starts_with("its pack could not be written: "), "{why}");
    assert!(
        !host.agents().contains(&"review-code".to_owned()),
        "{:?}",
        host.agents()
    );
}

#[test]
fn a_generalist_is_told_each_place_its_specialists_reported() {
    let dir = workdir();
    let host = FakeHost::new(fake::either);

    review_with(&host, dir.path(), &plan(DISPATCH));

    let calls = host.calls.lock().unwrap().clone();
    let prompt = prompt_of(calls.iter().find(|c| agent_of(c) == "review-code").unwrap());
    assert!(
        prompt.contains("reported at these places: `src/a.rs:3`."),
        "{prompt}"
    );
    let specialist = prompt_of(calls.iter().find(|c| agent_of(c) == "lang-rust").unwrap());
    assert!(
        !specialist.contains("reported at these places"),
        "{specialist}"
    );
}
