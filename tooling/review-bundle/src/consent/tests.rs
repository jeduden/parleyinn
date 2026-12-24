use super::*;

fn file(path: &str, hunk: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex 111..222 100644\n--- a/{path}\n+++ b/{path}\n{hunk}"
    )
}

fn digest_of(diff: &str) -> String {
    digests(diff)
        .remove("x.sh")
        .expect("the diff has a digest for x.sh")
}

#[test]
fn a_digest_is_32_hex_digits() {
    let digest = digest_of(&file("x.sh", "@@ -1 +1 @@\n-a\n+b\n"));

    assert_eq!(digest.len(), 32, "{digest}");
    assert!(digest.chars().all(|c| c.is_ascii_hexdigit()), "{digest}");
}

#[test]
fn a_merge_of_main_that_moves_a_hunk_keeps_the_digest() {
    let was = file("x.sh", "@@ -1,2 +1,2 @@ fn a\n c\n-a\n+b\n");
    let is = file("x.sh", "@@ -9,2 +9,2 @@ fn z\n c\n-a\n+b\n").replace("111..222", "333..444");

    assert_eq!(digest_of(&was), digest_of(&is));
}

#[test]
fn an_edit_or_a_line_moved_elsewhere_changes_the_digest() {
    let was = digest_of(&file("x.sh", "@@ -1 +1,2 @@\n one\n+b\n"));

    assert_ne!(was, digest_of(&file("x.sh", "@@ -1 +1,2 @@\n one\n+c\n")));
    assert_ne!(was, digest_of(&file("x.sh", "@@ -1 +1,2 @@\n two\n+b\n")));
}

#[test]
fn a_rename_is_known_by_both_names_and_a_binary_file_by_its_blobs() {
    let renamed = "diff --git a/old b/new\nrename from old\nrename to new\n";
    let both = digests(renamed);
    assert_eq!(both.get("old"), both.get("new"));
    assert!(both.contains_key("old"));

    let binary = |blobs: &str| {
        format!("diff --git a/x.sh b/x.sh\nindex {blobs}\nBinary files a/x.sh and b/x.sh differ\n")
    };
    assert_ne!(digest_of(&binary("1..2")), digest_of(&binary("1..3")));
}

#[test]
fn a_consent_covers_only_the_diff_it_names() {
    let diff = file("x.sh", "@@ -1 +1 @@\n-a\n+b\n");
    let now = digests(&diff);
    let consent = Consent::to(&diff);

    assert!(consent.covers("x.sh", &now));
    assert!(!consent.covers("y.sh", &now));
    assert!(!Consent::default().covers("x.sh", &now));
    let edited = digests(&file("x.sh", "@@ -1 +1 @@\n-a\n+c\n"));
    assert!(!consent.covers("x.sh", &edited));
}

#[test]
fn comments_read_as_the_digests_they_consent_to() {
    let json = r#"[{"author":"o","at":"t","files":{"a":"1"}},
                   {"author":"o","at":"u","files":{"a":"2","b":"3"}}]"#;
    let consent = read(json).unwrap();

    let now = BTreeMap::from([("a".to_owned(), "1".to_owned())]);
    assert!(consent.covers("a", &now));
    assert_eq!(read("[]"), Ok(Consent::default()));
    for bad in [
        "{}",
        "[{}]",
        r#"[{"author":"o","at":"t"}]"#,
        r#"[{"author":"o","at":"t","files":{"a":1}}]"#,
        r#"[{"author":"o","files":{}}]"#,
        "not json",
    ] {
        assert!(read(bad).is_err(), "{bad}");
    }
}
