use super::*;

fn matches(source: &str, step: &str) -> bool {
    let patterns = patterns(source);
    assert_eq!(patterns.len(), 1, "{source}");
    patterns[0].matches(step)
}

#[test]
fn a_regex_definition_matches_its_literal_text_in_order() {
    let re = r##"#[then(
    regex = r#"^the file "([^"]+)" holds (\d+) lines? of \(text\)\.$"#
)]"##;

    assert!(matches(re, r#"the file "a.md" holds 3 lines of (text)."#));
    assert!(matches(re, r#"the file "a.md" holds 1 line of (text)."#));
    assert!(!matches(re, r#"the file "a.md" holds 1 line of (text)!"#));
    assert!(!matches(re, r#"a file "a.md" holds 1 line of (text)."#));
    assert!(!matches(re, r#"the file "a.md" holds 1 line of text."#));
}

#[test]
fn a_regex_without_anchors_matches_within_the_step() {
    let re = r##"#[when(regex = r"the (?:a|b) run[s]?.* ends")]"##;

    assert!(matches(re, "when the a runs and the b ends today"));
    assert!(!matches(re, "the end"));
}

#[test]
fn a_regex_with_a_top_level_alternative_matches_anything() {
    assert!(matches(r##"#[when(regex = r"^a|b$")]"##, "c"));
}

#[test]
fn a_literal_and_an_expression_definition_match_whole_steps() {
    let literal = "#[given(\"a \\\"quoted\\\" \\\n    thing\")]";
    let expr = "#[given(expr = \"{int} thing(s) left\")]";

    assert!(matches(literal, "a \"quoted\" thing"));
    assert!(!matches(literal, "a \"quoted\" thing more"));
    assert!(matches("#[given(\"one\\ntwo\")]", "one\ntwo"));
    assert!(matches(expr, "3 things left"));
    assert!(matches(expr, "1 thing left"));
    assert!(!matches(expr, "3 things gone"));
    assert!(matches("#[given(expr = \"a/b\")]", "b"));
}

#[test]
fn an_attribute_without_a_string_is_no_definition() {
    assert!(patterns("#[given(NAME)] #[then(regex = r#)] #[when(\"open").is_empty());
}

#[test]
fn a_tag_s_steps_hold_the_background_and_each_example() {
    let steps = scenario_steps(
        "Feature: f\n  Background:\n    Given ground\n\n  @A-1\n  Scenario Outline: o\n    \
         When <x> runs\n      \"\"\"\n      And not a step\n      \"\"\"\n\n    Examples:\n      \
         | x |\n      | one |\n      | two |\n\n  @B-1\n  Scenario: s\n    Then it ends\n      \
         | a table |\n    * done\n",
    );

    assert_eq!(steps["@A-1"], ["ground", "one runs", "two runs"]);
    assert_eq!(steps["@B-1"], ["ground", "it ends", "done"]);
}
