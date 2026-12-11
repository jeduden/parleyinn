use super::*;

const DIFF: &str = "\
diff --git a/features/record.feature b/features/record.feature
--- a/features/record.feature
+++ b/features/record.feature
@@ -1,3 +1,3 @@
-  @REC-01 @P0 @pending
+  @REC-01 @P0
   Scenario: REC-02 stays as it is
diff --git a/docs/old.md b/docs/new.md
similarity index 90%
rename from docs/old.md
rename to docs/new.md
";

#[test]
fn changed_paths_reads_both_sides_of_every_header() {
    let got = changed_paths(DIFF);

    assert_eq!(
        got.paths,
        ["docs/new.md", "docs/old.md", "features/record.feature"]
    );
    assert!(got.unparsed.is_empty());
    assert_eq!(changed_paths("not a diff"), Paths::default());
}

#[test]
fn mentioned_ids_reads_an_id_that_starts_a_removed_line() {
    assert_eq!(
        mentioned_ids("-REC-03 gone\n+PIN-04 new\n"),
        ["PIN-04", "REC-03"]
    );
}

#[test]
fn mentioned_ids_reads_only_changed_lines() {
    assert_eq!(mentioned_ids(DIFF), ["REC-01"]);
    assert_eq!(
        mentioned_ids("+++ b/ENG-21\n--- a/ENG-22\n+ see ENG-28, and NOT-01 or ENG-2\n"),
        ["ENG-28"]
    );
}

#[test]
fn changed_paths_unquotes_a_header_git_quoted() {
    let diff = "diff --git \"a/x\\303\\251.yml\" \"b/x\\303\\251.yml\"\n\
                diff --git \"a/q\\\"\\\\\\t\\n\\r.md\" b/plain.md\n\
                diff --git a/plain2.md \"b/t\\ty.md\"\n";

    let got = changed_paths(diff);

    assert_eq!(
        got.paths,
        [
            "plain.md",
            "plain2.md",
            "q\"\\\t\n\r.md",
            "t\ty.md",
            "xé.yml"
        ]
    );
    assert!(got.unparsed.is_empty(), "{:?}", got.unparsed);
}

#[test]
fn changed_paths_reads_invalid_utf_8_lossily() {
    let got = changed_paths("diff --git \"a/\\377\" \"b/\\377\"\n");

    assert_eq!(got.paths, ["\u{fffd}"]);
}

#[test]
fn changed_paths_lists_every_header_it_cannot_read() {
    let bad = [
        "diff --git a/only-one-side",
        "diff --git \"a/unterminated b/x",
        "diff --git \"a/x\" \"b/y",
        "diff --git \"a/x\"\"b/y\"",
        "diff --git \"a/\\q\" \"b/x\"",
        "diff --git \"a/\\12\" \"b/x\"",
        "diff --git \"a/\\9zz\" \"b/x\"",
        "diff --git \"a/x\\",
        "diff --git \"x\" \"b/x\"",
        "diff --git a/x \"y\"",
        "diff --git \"a/x\" y",
    ];
    let diff: String = bad.iter().map(|l| format!("{l}\n")).collect();

    let got = changed_paths(&diff);

    assert!(got.paths.is_empty(), "{:?}", got.paths);
    assert_eq!(got.unparsed, bad);
}

#[test]
fn unquote_reads_the_c_escapes_git_writes() {
    assert_eq!(
        unquote("a\\\\b\\\"c\\td\\ne\\rf\\101"),
        Some(b"a\\b\"c\td\ne\rfA".to_vec())
    );
    assert_eq!(unquote("\\400"), None);
    assert_eq!(unquote("\\"), None);
}

#[test]
fn added_lines_names_each_added_line_with_its_file() {
    let diff = "\
diff --git a/x.rs b/y.rs
--- a/x.rs
+++ b/y.rs
+one
-gone
 same
diff --git \"a/\\303\\251\" \"b/\\303\\251\"
+two
diff --git broken
+three
";

    assert_eq!(
        added_lines(diff),
        [
            ("y.rs".to_owned(), "one"),
            ("é".to_owned(), "two"),
            ("diff --git broken".to_owned(), "three"),
        ]
    );
    assert!(added_lines("+orphan\n").is_empty());
}

#[test]
fn removed_lines_names_each_removed_line_with_its_file() {
    let diff = "\
diff --git a/x.rs b/y.rs
--- a/x.rs
+++ b/y.rs
+one
-gone
 same
";

    assert_eq!(removed_lines(diff), [("y.rs".to_owned(), "gone")]);
    assert!(removed_lines("-orphan\n").is_empty());
}

#[test]
fn changed_paths_reads_a_path_holding_b_slash_only_when_unambiguous() {
    let same = "diff --git a/crates/x b/clippy.toml b/crates/x b/clippy.toml\n";
    let renamed = "diff --git a/x b/y.md b/docs/srs/invariants.md\n";

    assert_eq!(changed_paths(same).paths, ["crates/x b/clippy.toml"]);
    let got = changed_paths(renamed);
    assert!(got.paths.is_empty(), "{got:?}");
    assert_eq!(got.unparsed, [renamed.trim_end()]);
}

#[test]
fn ids_in_code_leave_out_what_markdown_quotes() {
    let diff = "\
+REC-09 before any header
diff --git a/.claude/agents/a.md b/.claude/agents/a.md
+ restore blocks (INJ-01, INJ-02)
diff --git a/crates/pin/src/lib.rs b/crates/pin/src/lib.rs
+++ b/crates/pin/src/lib.rs
+// PIN-03 holds
-// PIN-04 held
diff --git a/crates/pin/src/lib/tests.rs b/crates/pin/src/lib/tests.rs
+ fixture(\"PIN-05\")
diff --git a/crates/pin/tests/e2e.rs b/crates/pin/tests/e2e.rs
+ fixture(\"PIN-06\")
";

    assert_eq!(ids_in_code(diff), ["PIN-03", "PIN-04"]);
}

#[test]
fn only_keeps_the_files_named_and_every_header_that_does_not_read() {
    let diff = "\
lead-in before any header
diff --git a/a.rs b/a.rs
+one
diff --git a/old.md b/new.md
rename from old.md
diff --git nonsense
+?
diff --git a/c.toml b/c.toml
+three
";
    let keep = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();

    assert_eq!(
        only(diff, &keep(&["a.rs", "new.md"])),
        "diff --git a/a.rs b/a.rs\n+one\n\
         diff --git a/old.md b/new.md\nrename from old.md\n\
         diff --git nonsense\n+?\n"
    );
    assert_eq!(
        only(diff, &keep(&["old.md"])),
        "diff --git a/old.md b/new.md\nrename from old.md\ndiff --git nonsense\n+?\n"
    );
    assert_eq!(only(diff, &keep(&[])), "diff --git nonsense\n+?\n");
    assert_eq!(only("", &keep(&["a.rs"])), "");
}

#[test]
fn ids_by_file_names_each_file_s_changed_ids() {
    let diff = "\
+REC-09 before any header
diff --git a/features/x.feature b/features/x.feature
+++ b/features/x.feature
+  @REC-01 @P0
   @REC-02 unchanged
diff --git a/docs/a.md b/docs/a.md
-REC-03 and PIN-04
diff --git a/b.rs b/b.rs
 nothing changed
";

    assert_eq!(
        ids_by_file(diff),
        BTreeMap::from([
            (
                "docs/a.md".to_owned(),
                ["PIN-04", "REC-03"].map(str::to_owned).into()
            ),
            (
                "features/x.feature".to_owned(),
                ["REC-01".to_owned()].into()
            ),
        ])
    );
}

/// A file's section of a diff, `size` bytes long, for `path`.
fn section(path: &str, size: usize) -> String {
    let head = format!("diff --git a/{path} b/{path}\n");
    let body = "+".repeat(size - head.len() - 1);
    format!("{head}{body}\n")
}

fn files(parts: &[Part]) -> Vec<Vec<&str>> {
    parts
        .iter()
        .map(|p| p.files.iter().map(String::as_str).collect())
        .collect()
}

#[test]
fn split_packs_whole_files_in_path_order_up_to_the_limit() {
    let diff = [
        section("src/c.rs", 40),
        section("src/a.rs", 40),
        section("src/b.rs", 40),
        section("src/d.rs", 40),
    ]
    .concat();

    let parts = split(&diff, 100);

    assert_eq!(
        files(&parts),
        [vec!["src/a.rs", "src/b.rs"], vec!["src/c.rs", "src/d.rs"]]
    );
    assert_eq!(
        parts[0].text,
        [section("src/a.rs", 40), section("src/b.rs", 40)].concat()
    );
    assert_eq!(
        parts.iter().map(|p| p.text.len()).sum::<usize>(),
        diff.len()
    );
}

#[test]
fn split_never_splits_a_file_and_a_file_past_the_limit_goes_alone() {
    let diff = [
        section("a.rs", 30),
        section("b.rs", 250),
        section("c.rs", 30),
    ]
    .concat();

    let parts = split(&diff, 100);

    assert_eq!(files(&parts), [vec!["a.rs"], vec!["b.rs"], vec!["c.rs"]]);
    assert_eq!(parts[1].text, section("b.rs", 250));
}

#[test]
fn split_fills_a_part_to_exactly_the_limit() {
    let diff = [
        section("a.rs", 50),
        section("b.rs", 50),
        section("c.rs", 30),
    ]
    .concat();

    assert_eq!(
        files(&split(&diff, 100)),
        [vec!["a.rs", "b.rs"], vec!["c.rs"]]
    );
    assert_eq!(
        files(&split(&diff, 99)),
        [vec!["a.rs"], vec!["b.rs", "c.rs"]]
    );
}

#[test]
fn split_of_an_empty_diff_has_no_part_and_a_preamble_leads_the_first() {
    assert!(split("", 100).is_empty());

    let diff = format!("preamble\n{}", section("a.rs", 40));
    let parts = split(&diff, 100);

    assert_eq!(files(&parts), [vec!["a.rs"]]);
    assert_eq!(parts[0].text, diff);
    // A diff of no file at all is one part naming none, so nothing of
    // it is lost.
    assert_eq!(
        split("+x\n", 100),
        [Part {
            files: Vec::new(),
            text: "+x\n".to_owned()
        }]
    );
}

#[test]
fn split_names_a_header_that_does_not_read_as_itself() {
    let diff = format!("diff --git nonsense\n+x\n{}", section("a.rs", 40));

    let parts = split(&diff, 30);

    assert_eq!(files(&parts), [vec!["a.rs"], vec!["diff --git nonsense"]]);
}

#[test]
fn split_is_deterministic_whatever_order_the_diff_lists_its_files_in() {
    let one = [
        section("b.rs", 60),
        section("a.rs", 60),
        section("c.rs", 30),
    ]
    .concat();
    let other = [
        section("c.rs", 30),
        section("a.rs", 60),
        section("b.rs", 60),
    ]
    .concat();

    assert_eq!(split(&one, 100), split(&other, 100));
    assert_eq!(
        files(&split(&one, 100)),
        [vec!["a.rs"], vec!["b.rs", "c.rs"]]
    );
}

#[test]
fn numbered_writes_each_line_s_number_in_the_pull_request_s_file() {
    let diff = concat!(
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n",
        "@@ -7,3 +7,4 @@ fn x() {\n one\n-two\n+2\n+3\n four\n",
        "@@ -20 +21 @@\n-old\n+new\n\\ No newline at end of file\n",
        "diff --git a/b.rs b/b.rs\nnew file mode 100644\n--- /dev/null\n+++ b/b.rs\n",
        "@@ -0,0 +1,2 @@\n+--- x\n+y\n",
    );

    // A removed line has no number; a header is left as it is, and a
    // line of a hunk that reads like one, `+--- x`, is still its line.
    let want = concat!(
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n",
        "@@ -7,3 +7,4 @@ fn x() {\n    7  one\n      -two\n    8 +2\n    9 +3\n   10  four\n",
        "@@ -20 +21 @@\n      -old\n   21 +new\n\\ No newline at end of file\n",
        "diff --git a/b.rs b/b.rs\nnew file mode 100644\n--- /dev/null\n+++ b/b.rs\n",
        "@@ -0,0 +1,2 @@\n    1 +--- x\n    2 +y\n",
    );
    assert_eq!(numbered(diff), want);
}

#[test]
fn numbered_leaves_the_note_on_a_missing_newline_inside_a_hunk_as_it_is() {
    // The note follows main's last line, before the pull request's.
    let diff = "@@ -3 +3 @@\n-old\n\\ No newline at end of file\n+new\n";

    assert_eq!(
        numbered(diff),
        "@@ -3 +3 @@\n      -old\n\\ No newline at end of file\n    3 +new\n"
    );
}

#[test]
fn numbered_leaves_what_is_no_hunk_as_it_is() {
    // A header that does not read opens no hunk, and a hunk cut short
    // ends at the next file's header.
    let odd = "diff --git a/a b/a\n@@ broken @@\n+x\n";
    assert_eq!(numbered(odd), odd);
    let cut = "@@ -1,2 +1,2 @@\n a\ndiff --git a/b b/b\n+++ b/b\n";
    assert_eq!(
        numbered(cut),
        "@@ -1,2 +1,2 @@\n    1  a\ndiff --git a/b b/b\n+++ b/b\n"
    );
    assert_eq!(numbered(""), "");
}

#[test]
fn hunk_reads_the_lines_a_header_counts() {
    assert_eq!(hunk("@@ -7,3 +9,4 @@ fn x() {\n"), Some((3, 9, 4)));
    assert_eq!(hunk("@@ -20 +21 @@\n"), Some((1, 21, 1)));
    assert_eq!(hunk("@@ -0,0 +1,2 @@\n"), Some((0, 1, 2)));
    for odd in [
        "@@ broken @@",
        "@@ -a,1 +1,1 @@",
        "@@ -1,1 +1,b @@",
        "@@ -x +1 @@",
        "@@ -1 +x @@",
        "+@@ -1 +1 @@",
        "@@ -1 +1",
    ] {
        assert_eq!(hunk(odd), None, "{odd}");
    }
}

const TWO_HUNKS: &str = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,2 +1,3 @@
 one
+two
 three
@@ -10,2 +11,2 @@
-ten
+eleven
 twelve
diff --git a/b.rs b/b.rs
--- a/b.rs
+++ b/b.rs
@@ -1 +1 @@
-x
+y
";

#[test]
fn sections_lists_each_file_with_its_text_and_leaves_the_preamble_out() {
    let got = sections(&format!("preamble\n{TWO_HUNKS}"));

    let paths: Vec<&str> = got.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["a.rs", "b.rs"]);
    assert!(got[0].1.starts_with("diff --git a/a.rs"), "{got:?}");
    assert!(got[1].1.ends_with("+y\n"), "{got:?}");
}

#[test]
fn hunk_at_returns_the_hunk_that_holds_the_line() {
    let numbered = numbered(TWO_HUNKS);

    let first = hunk_at(&numbered, "a.rs", 2).unwrap();
    let second = hunk_at(&numbered, "a.rs", 11).unwrap();

    assert!(first.starts_with("@@ -1,2 +1,3 @@\n"), "{first}");
    assert!(first.contains("    2 +two\n"), "{first}");
    assert!(!first.contains("eleven"), "{first}");
    assert!(second.starts_with("@@ -10,2 +11,2 @@\n"), "{second}");
    assert!(second.contains("   11 +eleven\n"), "{second}");
}

#[test]
fn hunk_at_is_none_off_every_hunk_and_for_an_unknown_file() {
    let numbered = numbered(TWO_HUNKS);

    assert_eq!(hunk_at(&numbered, "a.rs", 6), None);
    assert_eq!(hunk_at(&numbered, "a.rs", 0), None);
    assert_eq!(hunk_at(&numbered, "c.rs", 1), None);
}

#[test]
fn hunk_at_holds_the_place_of_a_hunk_that_only_removes() {
    let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -4,2 +3,0 @@\n-a\n-b\n";

    assert!(hunk_at(&numbered(diff), "a.rs", 3).is_some());
}

const MOVED: &str = "\
diff --git a/a.rs b/a.rs
index 111..222 100644
--- a/a.rs
+++ b/a.rs
@@ -10,3 +10,3 @@ fn one() {
 keep
-old
+new
 keep
diff --git a/img.png b/img.png
index 333..444 100644
Binary files a/img.png and b/img.png differ
diff --git a/old.md b/new.md
similarity index 90%
rename from old.md
rename to new.md
";

#[test]
fn file_changes_hold_the_changed_lines_and_not_places_context_or_hashes() {
    let moved = MOVED
        .replace("index 111..222", "index 999..222")
        .replace(
            "@@ -10,3 +10,3 @@ fn one() {",
            "@@ -40,3 +44,3 @@ fn two() {",
        )
        .replace(" keep\n-old", " other\n-old")
        .replace("similarity index 90%", "similarity index 95%");
    let (a, b) = (file_changes(MOVED), file_changes(&moved));

    assert_eq!(a["a.rs"], "-old\n+new\n");
    assert_eq!(a["a.rs"], b["a.rs"]);
    assert_eq!(a["new.md"], b["new.md"]);
    assert_eq!(a["new.md"], "rename from old.md\nrename to new.md\n");
}

#[test]
fn file_changes_of_a_binary_file_hold_its_index_line() {
    let a = file_changes(MOVED);
    let b = file_changes(&MOVED.replace("333..444", "333..555"));

    assert_eq!(
        a["img.png"],
        "index 333..444 100644\nBinary files a/img.png and b/img.png differ\n"
    );
    assert_ne!(a["img.png"], b["img.png"]);
}

#[test]
fn file_changes_key_a_header_that_does_not_read_by_its_own_line() {
    let got = file_changes("diff --git x y\n+x\n");

    assert_eq!(got["diff --git x y"], "+x\n");
}

#[test]
fn file_changes_of_no_diff_are_none() {
    assert!(file_changes("").is_empty());
}

#[test]
fn file_changes_keep_an_added_or_removed_line_that_reads_as_a_file_header() {
    let head = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n";
    let plain = file_changes(&format!("{head}-a\n+b\n"));
    let added = file_changes(&format!("{head}-a\n+++ b\n"));
    let removed = file_changes(&format!("{head}--- a\n+b\n"));

    assert_eq!(plain["f"], "-a\n+b\n");
    assert_eq!(added["f"], "-a\n+++ b\n");
    assert_eq!(removed["f"], "--- a\n+b\n");
    let only = file_changes(&format!("{head} k\n+++ x\n"));
    assert_eq!(only["f"], "+++ x\n");
    assert_ne!(only["f"], file_changes(head)["f"]);
}

#[test]
fn file_changes_skip_the_file_headers_only_before_the_first_hunk_of_each_file() {
    let got = file_changes(
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n+++ x\n\
         diff --git a/g b/g\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n-y\n",
    );

    assert_eq!(got["f"], "+++ x\n");
    assert_eq!(got["g"], "-y\n");
}

#[test]
fn file_changes_ignore_lines_before_the_first_file_header() {
    let lone = "+stray\ndiff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-x\n+y\n";

    let got = file_changes(lone);

    assert_eq!(got.keys().collect::<Vec<_>>(), ["a.rs"]);
    assert!(!got["a.rs"].contains("stray"));
}

#[test]
fn file_changes_of_a_git_binary_patch_hold_its_index_and_marker_lines() {
    let patch =
        "diff --git a/b.bin b/b.bin\nindex 1..2 100644\nGIT binary patch\nliteral 3\nKcmZQz\n\n";

    let got = file_changes(patch);

    assert_eq!(got["b.bin"], "index 1..2 100644\nGIT binary patch\n");
}

#[test]
fn file_changes_of_a_mode_change_hold_its_mode_lines() {
    let mode =
        |new: &str| format!("diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode {new}\n");

    let (a, b) = (file_changes(&mode("100755")), file_changes(&mode("100644")));

    assert_eq!(a["run.sh"], "old mode 100644\nnew mode 100755\n");
    assert_ne!(a["run.sh"], b["run.sh"]);
}
