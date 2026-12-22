//! The id gate on the real repository.

/// Every requirement and ADR id the Markdown names resolves to a
/// definition, so a reader can always follow it. `plan/` and
/// `research/` are history and proposals, and are not read.
#[test]
fn every_id_named_in_markdown_resolves() {
    let problems = engineering::ids::unresolved(&testkit::repo_root()).unwrap();

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
