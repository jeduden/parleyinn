use std::cell::Cell;

use super::{MAX_PATTERN, MAX_PATTERNS, PATTERNS_PER_POLL, Rules, glob, parse};
use crate::Error;

fn ignored(text: &str, rel: &str, is_dir: bool) -> bool {
    let mut rules = Rules::default();
    rules.push(b"", parse(text.as_bytes()).unwrap());
    rules.ignored(rel.as_bytes(), is_dir, &|| false).unwrap()
}

fn refused(text: &str) {
    let result = parse(text.as_bytes());
    assert!(matches!(result, Err(Error::Unsupported(_))), "{text}");
}

#[test]
fn a_star_matches_any_run_within_a_name() {
    assert!(glob(b"*.rs", b"lib.rs"));
    assert!(glob(b"*", b".env"));
    assert!(glob(b"a*b*c", b"axxbyyc"));
    assert!(glob(b"a*b", b"abab"));
    assert!(glob(b"target*", b"target"));
    assert!(glob(b"**", b""));
    assert!(!glob(b"*.rs", b"lib.rc"));
    assert!(!glob(b"a*b", b"ac"));
    assert!(!glob(b"abc", b"ab"));
    assert!(!glob(b"ab", b"abc"));
}

#[test]
fn a_name_matches_at_any_depth() {
    assert!(ignored("*.profraw\n", "a/b/x.profraw", false));
    assert!(ignored("__pycache__/\n", "a/__pycache__", true));
    assert!(ignored("target*/", "x/target-ra", true));
    assert!(!ignored("*.profraw\n", "a/b/x.rs", false));
}

#[test]
fn a_trailing_slash_matches_a_directory_only() {
    assert!(ignored("out/", "out", true));
    assert!(!ignored("out/", "out", false));
}

#[test]
fn a_slash_anchors_a_pattern_to_its_directory() {
    assert!(ignored("/target/", "target", true));
    assert!(!ignored("/target/", "a/target", true));
    assert!(ignored(".claude/worktrees/", ".claude/worktrees", true));
    assert!(!ignored(".claude/worktrees/", "x/.claude/worktrees", true));
    assert!(!ignored(".claude/worktrees/", ".claude", true));
    assert!(ignored("a/*/c", "a/b/c", false));
    assert!(!ignored("a/*/c", "a/b/b/c", false));
}

#[test]
fn an_anchored_pattern_matches_a_path_of_its_own_depth_only() {
    assert!(ignored("/target", "target", false));
    assert!(!ignored("/target", "target/x", false));
    assert!(!ignored("/target/", "target/x", true));
    assert!(!ignored("a/*", "a/b/c", false));
}

#[test]
fn blank_lines_comments_and_trailing_spaces_are_skipped() {
    let patterns = parse(b"\n# x\n  \nfoo  \n").unwrap();
    assert_eq!(patterns.len(), 1);
    assert!(ignored("foo  \n", "foo", false));
}

#[test]
fn what_the_subset_does_not_follow_is_refused() {
    for text in [
        "!keep", "a/**/b", "?", "[ab]", "\\#x", "x\r", "/", "//", "a//b",
    ] {
        refused(text);
    }
    refused(&"a".repeat(MAX_PATTERN + 1));
    assert_eq!(parse("a".repeat(MAX_PATTERN).as_bytes()).unwrap().len(), 1);
}

#[test]
fn a_file_past_the_pattern_bound_is_too_large() {
    let text = "x\n".repeat(MAX_PATTERNS + 1);
    assert!(matches!(parse(text.as_bytes()), Err(Error::TooLarge(_))));
    assert!(parse("x\n".repeat(MAX_PATTERNS).as_bytes()).is_ok());
}

#[test]
fn a_nested_file_s_patterns_hold_below_its_directory_only() {
    let mut rules = Rules::default();
    rules.push(b"", Vec::new());
    rules.push(b"fuzz", parse(b"/target/\n").unwrap());
    let never = || false;
    assert!(rules.ignored(b"fuzz/target", true, &never).unwrap());
    assert!(!rules.ignored(b"target", true, &never).unwrap());
    assert!(!rules.ignored(b"fuzzy/target", true, &never).unwrap());
    rules.pop();
    assert!(!rules.ignored(b"fuzz/target", true, &never).unwrap());
}

#[test]
fn the_deadline_stops_a_match() {
    let mut rules = Rules::default();
    rules.push(b"", parse(b"x\n").unwrap());
    let result = rules.ignored(b"y", false, &|| true);
    assert!(matches!(result, Err(Error::Deadline)));
}

/// The times the deadline is asked while `rel` is matched against
/// `count` patterns that do not match it, split across two files.
fn polls_for(count: usize) -> u32 {
    let mut rules = Rules::default();
    let first = count / 2;
    rules.push(b"", parse("x\n".repeat(first).as_bytes()).unwrap());
    rules.push(b"", parse("x\n".repeat(count - first).as_bytes()).unwrap());
    let asked = Cell::new(0_u32);
    let deadline = || {
        asked.set(asked.get() + 1);
        false
    };
    assert!(!rules.ignored(b"y", false, &deadline).unwrap());
    asked.get()
}

#[test]
fn the_deadline_is_asked_once_per_batch_of_patterns_not_per_pattern() {
    assert_eq!(polls_for(1), 1);
    assert_eq!(polls_for(PATTERNS_PER_POLL), 1);
    assert_eq!(polls_for(PATTERNS_PER_POLL + 1), 2);
    assert_eq!(polls_for(2 * PATTERNS_PER_POLL + 1), 3);
}

#[test]
fn the_deadline_stops_a_match_on_a_later_batch() {
    let mut rules = Rules::default();
    let text = "x\n".repeat(PATTERNS_PER_POLL + 1);
    rules.push(b"", parse(text.as_bytes()).unwrap());
    let asked = Cell::new(0_u32);
    let deadline = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let result = rules.ignored(b"y", false, &deadline);
    assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    assert_eq!(asked.get(), 2);
}
