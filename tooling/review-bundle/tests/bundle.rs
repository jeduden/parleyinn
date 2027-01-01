//! The crate's public API on the repository's own records: main's tree
//! read twice, as an unchanged pull request would be.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::collections::BTreeSet;

use review_bundle::consent::Consent;
use review_bundle::{Class, Snapshot, analyse, diff, render};

fn tree() -> Snapshot {
    Snapshot::read(&testkit::repo_root()).unwrap()
}

/// The header a diff of the file at `path` starts with.
fn header(path: &str) -> String {
    format!("diff --git a/{path} b/{path}\n")
}

/// `base` as a pull request that edits the requirement `id` leaves it,
/// and that requirement's file.
fn with_requirement_edited(base: &Snapshot, id: &str) -> (Snapshot, String) {
    let mut head = base.clone();
    let edited = head.requirements.iter_mut().find(|r| r.id == id).unwrap();
    edited.text.push_str(" Edited.");
    let path = edited.path.display().to_string();

    (head, path)
}

/// The requirements that carry out I2 or that I4's boundaries rest on,
/// which ENG-29 must name: OWN-09, which lists I2's closed paths, and
/// every requirement its own text or I2's names; the default trust policy with
/// what it rests on and its limit (PRV-02, PRV-04, PRV-05, PRV-08, PRV-10),
/// which spell out I2's trusted sources; how untrusted content is marked
/// and names made safe (RCL-04, SEC-06, LMK-03, VIEW-15); how free a
/// delegate is (OWN-10); SEC-01, which I4's boundaries
/// rest on; and the requirements those defer to: who may build trusted
/// text (INJ-03), what a room may write to an agent (LANE-30), how a
/// principal's text reaches one (OWN-03) and the limits of B1 to B3
/// (SEC-19, SEC-26, SEC-28).
fn requirements_i2_and_i4_rest_on(tree: &Snapshot) -> BTreeSet<String> {
    let paths = tree
        .requirements
        .iter()
        .find(|r| r.id == "OWN-09")
        .ok_or("OWN-09 is missing")
        .unwrap();

    let (_, from_i2) = tree.invariants.split_once("\n## I2\n").unwrap();
    let (i2, _) = from_i2.split_once("\n## I3\n").unwrap();

    diff::ids_in(&paths.text)
        .chain(diff::ids_in(i2))
        .chain([
            "OWN-09", "PRV-02", "PRV-04", "PRV-05", "PRV-08", "PRV-10", "SEC-01", "INJ-03",
            "LANE-30", "OWN-03", "SEC-19", "SEC-26", "SEC-28", "LMK-03", "RCL-04", "SEC-06",
            "OWN-10", "VIEW-15",
        ])
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_repository_reads_and_compares_equal_to_itself() {
    let t = tree();

    let got = analyse(
        &t,
        &t,
        "diff --git a/docs/testing.md b/docs/testing.md\n",
        &Consent::default(),
    );

    assert_eq!(got.class, Class::Light);
    assert!(got.requirements.is_empty() && got.scenarios.is_empty());
    assert!(got.findings.is_empty(), "{:?}", got.findings);
}

#[test]
fn an_invariant_edit_without_its_record_is_a_blocking_finding() {
    let t = tree();

    let got = analyse(
        &t,
        &t,
        "diff --git a/docs/srs/invariants.md b/docs/srs/invariants.md\n",
        &Consent::default(),
    );

    assert_eq!(got.class, Class::Deep);
    // ENG-29's alone: the SRS has no code owner, so ENG-21 asks nothing.
    assert!(
        got.findings.iter().any(|f| f.body.contains("ENG-29")),
        "{:?}",
        got.findings
    );
    assert!(
        !got.findings.iter().any(|f| f.body.contains("(ENG-21)")),
        "{:?}",
        got.findings
    );

    let owned = analyse(
        &t,
        &t,
        "diff --git a/CLAUDE.md b/CLAUDE.md\n",
        &Consent::default(),
    );
    assert!(
        owned.findings.iter().any(|f| f.body.contains("(ENG-21)")),
        "{:?}",
        owned.findings
    );
}

#[test]
fn the_requirements_eng_29_marks_follow_its_text() {
    let base = tree();
    let (head, path) = with_requirement_edited(&base, "PRV-11");

    let got = analyse(&base, &head, &header(&path), &Consent::default());

    assert!(
        got.findings
            .iter()
            .any(|f| f.body.contains("touches PRV-11")),
        "{:?}",
        got.findings
    );
    let bundle = render::bundle(&got, &base, &head);
    assert!(
        bundle.contains(&format!("This pull request (`{path}:")),
        "{bundle}"
    );
}

/// ENG-29 also guards the requirements that spell out I2's closed
/// paths and I4's boundaries: a change to any of them is a finding until
/// its record and the stakeholder's comment are there. The paths are
/// read from OWN-09's own text, so a requirement OWN-09 comes to name
/// fails here until ENG-29 names it too.
#[test]
fn the_requirements_i2_and_i4_rest_on_are_guarded_by_eng_29() {
    let base = tree();
    let ids = requirements_i2_and_i4_rest_on(&base);
    assert!(
        [
            "INJ-01", "INJ-02", "INJ-04", "INJ-10", "OWN-04", "OWN-07", "OWN-08", "OWN-23",
            "OWN-24", "OWN-26", "OWN-29"
        ]
        .iter()
        .all(|id| ids.contains(*id)),
        "OWN-09 lists the closed paths: {ids:?}"
    );

    for id in &ids {
        let (head, path) = with_requirement_edited(&base, id);

        let got = analyse(&base, &head, &header(&path), &Consent::default());

        assert!(
            got.findings
                .iter()
                .any(|f| f.body.contains(&format!("touches {id} (ENG-29)"))),
            "{id}: ENG-29 must name it, since it carries out I2 or I4's boundaries rest \
             on it; an edit of it raised {:?}",
            got.findings
        );
    }
}
