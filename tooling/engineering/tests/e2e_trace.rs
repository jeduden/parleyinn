//! End to end: the built `trace` executable against the checkout.

use std::process::Command;

fn trace(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new(env!("CARGO_BIN_EXE_trace"))
        .args(args)
        .current_dir(testkit::repo_root())
        .output()
}

#[test]
fn prints_a_requirement_s_links() {
    let out = trace(&["REC-03"]).unwrap();

    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{text}");
    assert!(text.starts_with("REC-03\ndocs/srs/"), "{text}");
    assert!(text.contains("\nScenario ("), "{text}");
}

#[test]
fn refuses_an_unknown_id_and_a_missing_one() {
    let unknown = trace(&["REC-99"]).unwrap();
    let none = trace(&[]).unwrap();

    assert_eq!(unknown.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(unknown.stderr).unwrap(),
        "trace: no requirement has the id REC-99\n"
    );
    assert_eq!(none.status.code(), Some(2));
}
