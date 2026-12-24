//! The executable given the stakeholder's rulings (ENG-37), in a file of
//! the shape `scripts/review-collect-comments.sh` keeps.

use super::*;

#[test]
fn a_ruling_in_the_file_settles_its_finding_and_the_gate_posts_it_as_settled() {
    let home = TempDir::new().unwrap();
    let dir = home.path().join("work");
    workdir(&dir);
    let first = review_run(home.path(), &dir, "", "", &["--head-sha", HEAD]);
    let stderr = String::from_utf8_lossy(&first.stderr);
    assert_eq!(first.status.code(), Some(0), "{stderr}");
    let kept = fs::read_to_string(dir.join(review_run::findings::FINDINGS)).unwrap();
    let found = review_run::findings::parse(&kept).unwrap();
    let handle = found[0].handle().unwrap();
    let rulings = home.path().join("rulings.json");
    let comments = [
        format!("ruling: {handle} accepted — it may stand"),
        "ruling: settle the rest".to_owned(),
    ]
    .map(|body| serde_json::json!({"at": "2026-01-01T00:00:00Z", "body": body}));
    let text = serde_json::json!({"comments": comments, "refused": 0}).to_string();
    fs::write(&rulings, text).unwrap();

    let args = ["--head-sha", HEAD, "--rulings", rulings.to_str().unwrap()];
    let out = review_run(home.path(), &dir, "", "", &args);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stdout.ends_with("\nsettled=1\nrulings_ignored=1 (1 not in the form of one)\n"),
        "{stdout}"
    );

    let (code, review, err) = gate(home.path(), &dir);

    assert_eq!(code, review_gate::cli::EXIT_OK, "{err}");
    let review: serde_json::Value = serde_json::from_str(&review).unwrap();
    let body = review["body"].as_str().unwrap();
    let listed = format!(
        "- nit `src/a.rs:3`: [{handle}] settled, accepted by a stakeholder ruling: \
         a long line — lang-rust"
    );
    assert!(body.lines().any(|line| line == listed), "{listed}\n{body}");
}
