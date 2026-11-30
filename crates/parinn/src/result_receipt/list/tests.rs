use super::*;

const LIST: &[u8] = b"# gates\n\nfmt|fast|cargo fmt\nlint | fast | cargo clippy\n   \n";

#[test]
fn each_check_line_is_a_check_bound_to_its_bytes() {
    let list = ListOfChecks::parse(LIST).unwrap();

    assert_eq!(list.digest, Digest::of(&[LIST]));
    let names: Vec<&str> = list.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["fmt", "lint"]);
    assert_eq!(
        list.checks[0].entry_digest,
        Digest::of(&[b"fmt|fast|cargo fmt"])
    );
    assert_eq!(
        list.checks[1].entry_digest,
        Digest::of(&[b"lint | fast | cargo clippy"])
    );
}

#[test]
fn a_changed_command_changes_its_entry_digest() {
    let a = ListOfChecks::parse(b"fmt|cargo fmt").unwrap();
    let b = ListOfChecks::parse(b"fmt|cargo fmt --check").unwrap();

    assert_ne!(a.checks[0].entry_digest, b.checks[0].entry_digest);
    assert_ne!(a.digest, b.digest);
}

#[test]
fn an_empty_list_has_no_checks() {
    assert!(ListOfChecks::parse(b"").unwrap().checks.is_empty());
}

#[test]
fn a_bad_list_is_refused_with_its_line() {
    assert_eq!(
        ListOfChecks::parse(b"a|x\n\xff|y\n"),
        Err(ListError::NotText { line: 2 })
    );
    assert_eq!(
        ListOfChecks::parse(b"a|x\n|y\n"),
        Err(ListError::BadName { line: 2 })
    );
    assert_eq!(
        ListOfChecks::parse(b"a b|x\n"),
        Err(ListError::BadName { line: 1 })
    );
    assert_eq!(
        ListOfChecks::parse(b"a|x\na|y\n"),
        Err(ListError::Duplicate { name: "a".into() })
    );
}

#[test]
fn each_error_has_its_message() {
    for (e, want) in [
        (ListError::NotText { line: 3 }, "line 3 is not text"),
        (ListError::BadName { line: 4 }, "line 4 has no usable"),
        (ListError::Duplicate { name: "a".into() }, "a twice"),
    ] {
        assert!(e.to_string().contains(want), "{e}");
    }
}
