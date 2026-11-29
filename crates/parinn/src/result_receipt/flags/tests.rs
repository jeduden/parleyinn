use super::*;

fn parse(args: &[&str], allowed: &[&str], positional: usize) -> Result<Flags, String> {
    Flags::parse(args.iter().map(|a| (*a).to_owned()), allowed, positional)
}

fn usage(e: Failure) -> String {
    match e {
        Failure::Usage(m) => m,
        other => panic!("want usage, got {other:?}"),
    }
}

#[test]
fn flags_and_words_are_read_in_any_order() {
    let f = parse(
        &["r.json", "--tree", "t", "--commit", "c"],
        &["tree", "commit"],
        1,
    )
    .unwrap();

    assert_eq!(f.get("tree"), Some("t"));
    assert_eq!(f.get("none"), None);
    assert_eq!(f.required("commit").unwrap(), "c");
    assert_eq!(f.positional(0).unwrap(), "r.json");
}

#[test]
fn a_wrong_command_line_is_named() {
    for (args, want) in [
        (&["--nope", "x"][..], "unknown flag"),
        (&["--tree"][..], "wants a value"),
        (&["--tree", "a", "--tree", "b"][..], "given twice"),
        (&["word"][..], "want 0 argument(s), got 1"),
    ] {
        let e = parse(args, &["tree"], 0).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
}

#[test]
fn a_missing_flag_or_word_is_a_usage_failure() {
    let f = parse(&[], &["tree"], 0).unwrap();

    assert!(usage(f.required("tree").unwrap_err()).contains("--tree is required"));
    assert!(usage(f.positional(0).unwrap_err()).contains("receipt file"));
}

#[test]
fn an_object_id_is_lowercase_hex_of_a_git_length() {
    let sha1 = "a1".repeat(20);
    let sha256 = "0f".repeat(32);
    let f = parse(
        &[
            "--a",
            &sha1,
            "--b",
            &sha256,
            "--c",
            "abc",
            "--d",
            &"A1".repeat(20),
        ],
        &["a", "b", "c", "d"],
        0,
    )
    .unwrap();

    assert_eq!(f.object("a").unwrap(), sha1);
    assert_eq!(f.object("b").unwrap(), sha256);
    assert!(usage(f.object("c").unwrap_err()).contains("not a Git object id"));
    assert!(f.object("d").is_err());
    assert!(f.object("e").is_err());
}
