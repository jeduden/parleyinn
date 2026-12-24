//! The command given the stakeholder's rulings (ENG-37): a ruling settles
//! its finding, which is never stalled and no longer withholds approval,
//! the review keeps its review outcome as raised, and no ruling reaches
//! what the review says of itself.

use super::*;
use crate::rulings::RAISED;

const LINE: &str = "src/a.rs:3 — blocking — a long line hides a bug — lang-rust\nnot sound.";

/// A generalist that keeps one blocking finding on `src/a.rs`.
fn blocking(c: &review_eval::host::Command) -> Result<review_eval::host::Output, String> {
    if fake::prompt_of(c).contains("a specialist") {
        return fake::specialist(c);
    }
    fake::answer(c, &[LINE], LINE)
}

/// [`blocking`], the generalist keeping that finding at a second line too.
fn twice(c: &review_eval::host::Command) -> Result<review_eval::host::Output, String> {
    if fake::prompt_of(c).contains("a specialist") {
        return fake::specialist(c);
    }
    let both = format!("{}\n{LINE}", LINE.lines().next().unwrap()).replacen(":3", ":9", 1);
    fake::answer(c, &[&both], &both)
}

/// [`blocking`], with one specialist that never starts.
fn one_silent(c: &review_eval::host::Command) -> Result<review_eval::host::Output, String> {
    if fake::agent_of(c) == "test-engineer-unit" {
        return Err("no such file".to_owned());
    }
    blocking(c)
}

/// The handle of the finding [`blocking`] keeps.
fn handle() -> String {
    crate::findings::identity::of_finding(&review_gate::Finding {
        path: "src/a.rs".to_owned(),
        body: "a long line hides a bug — lang-rust".to_owned(),
        ..review_gate::Finding::default()
    })
    .handle()
}

/// Writes a ruling on `handle` under `dir`, and its flag.
pub(super) fn ruled(dir: &Path, handle: &str) -> String {
    let file = dir.join("rulings.json");
    let body = format!("ruling: {handle} rejected — the line is short");
    let text = serde_json::json!({
        "comments": [{"at": "2026-01-01T00:00:00Z", "body": body}], "refused": 1});
    fs::write(&file, text.to_string()).unwrap();
    format!("--rulings={}", file.display())
}

fn reviewed(
    dir: &Path,
    script: fn(&review_eval::host::Command) -> Result<review_eval::host::Output, String>,
    extra: &[&str],
) -> String {
    let host = FakeHost::new(script);
    let mut line = vec!["--breaker-fraction=1"];
    line.extend(extra);
    let (code, out, err) = run_with(&host, dir, &line);
    assert_eq!(code, EXIT_OK, "{err}");
    out
}

#[test]
fn a_ruled_finding_is_settled_and_the_review_approves_and_keeps_it_as_raised() {
    let dir = workdir();
    let hold = TempDir::new().unwrap();
    let flag = ruled(hold.path(), &handle());

    let without = reviewed(dir.path(), blocking, &[]);
    assert!(
        without.starts_with("verdict=request_changes\n"),
        "{without}"
    );
    let raised = read(dir.path(), RAISED);
    let out = reviewed(dir.path(), blocking, &[&flag]);

    assert!(out.starts_with("verdict=approve\n"), "{out}");
    assert!(
        out.ends_with(
            "settled=1\nrulings_ignored=1 (1 from no code owner, posted through an app or \
             edited)\n"
        ),
        "{out}"
    );
    let outcome = read(dir.path(), OUTCOME);
    let found = &outcome["findings"][0];
    assert_eq!(found["severity"], "nit");
    let body = found["body"].as_str().unwrap();
    assert!(
        body.starts_with(&format!("[{}] settled, rejected", handle())),
        "{body}"
    );
    assert_eq!(
        read(dir.path(), RAISED),
        raised,
        "a ruling changes nothing kept"
    );
    let kept = read(dir.path(), crate::findings::FINDINGS);
    assert_eq!(kept[0]["severity"], "blocking");
    for rel in [OUTCOME, RAISED, crate::findings::FINDINGS_NOTES] {
        let text = fs::read_to_string(dir.path().join(rel)).unwrap();
        assert!(!text.contains("the line is short"), "{rel}: {text}");
    }
    let notes = fs::read_to_string(dir.path().join(crate::findings::FINDINGS_NOTES)).unwrap();
    assert!(
        notes.contains(&format!("## Settled\n\n- [{}]", handle())),
        "{notes}"
    );
}

#[test]
fn one_ruling_is_meant_to_settle_and_count_each_finding_of_the_identity_its_handle_names() {
    let dir = workdir();
    let hold = TempDir::new().unwrap();
    let flag = ruled(hold.path(), &handle());

    let out = reviewed(dir.path(), twice, &[&flag]);

    assert!(out.starts_with("verdict=approve\n"), "{out}");
    assert!(out.contains("\nsettled=2\n"), "{out}");
    let raised = read(dir.path(), RAISED);
    let both: Vec<_> = raised["rulable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["handle"].as_str().unwrap(), &r["finding"]["line"]))
        .collect();
    assert_eq!(
        both,
        [(handle().as_str(), &9.into()), (&handle(), &3.into())]
    );
    let outcome = read(dir.path(), OUTCOME);
    let listed = outcome["findings"].as_array().unwrap();
    assert!(
        listed.iter().all(|f| f["severity"] == "nit") && listed.len() == 2,
        "{listed:?}"
    );
}

#[test]
fn a_settled_finding_is_never_stalled() {
    let dir = workdir();
    fs::create_dir_all(dir.path().join("pr-head/src")).unwrap();
    fs::write(dir.path().join("pr-head/src/a.rs"), "fn a() {}\n").unwrap();
    let hold = TempDir::new().unwrap();
    let file = hold.path().join("findings.json");
    let previous = format!("--previous={}", file.display());
    let flag = ruled(hold.path(), &handle());
    for at in 0..3 {
        let extra: &[&str] = if at > 0 { &[&previous] } else { &[] };
        reviewed(dir.path(), blocking, extra);
        fs::copy(dir.path().join(crate::findings::FINDINGS), &file).unwrap();
    }

    let open = reviewed(dir.path(), blocking, &[&previous]);
    let settled = reviewed(dir.path(), blocking, &[&previous, &flag]);

    assert!(open.contains("\nstalled=1\n"), "{open}");
    assert!(settled.contains("\nstalled=0\n"), "{settled}");
    assert!(settled.starts_with("verdict=approve\n"), "{settled}");
}

#[test]
fn an_agent_that_did_not_run_is_settled_by_no_ruling() {
    let dir = workdir();
    let hold = TempDir::new().unwrap();
    reviewed(dir.path(), one_silent, &[]);
    let kept: Vec<crate::findings::Tracked> =
        serde_json::from_value(read(dir.path(), crate::findings::FINDINGS)).unwrap();
    let own = kept
        .iter()
        .find(|t| t.agent == crate::findings::REVIEW_RUN)
        .unwrap();
    let flag = ruled(hold.path(), &own.fid.handle());

    let out = reviewed(dir.path(), one_silent, &[&flag]);

    assert!(out.starts_with("verdict=request_changes\n"), "{out}");
    assert!(out.contains("\nsettled=0\n"), "{out}");
    assert!(out.contains("1 naming no finding of this review"), "{out}");
}

#[test]
fn a_rulings_file_that_does_not_read_fails_before_any_run() {
    let dir = workdir();
    let host = FakeHost::new(fake::either);
    let bad = dir.path().join("bad.json");
    fs::write(&bad, "{").unwrap();

    for path in [bad.clone(), dir.path().join("missing.json")] {
        let at = format!("--rulings={}", path.display());
        let (code, _, err) = run_with(&host, dir.path(), &[at.as_str()]);
        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(err.contains(&path.display().to_string()), "{err}");
    }
    assert!(host.agents().is_empty());
}

#[test]
fn a_review_whose_outcome_as_raised_cannot_be_written_fails() {
    fails_writing(RAISED);
}
