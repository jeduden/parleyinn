use super::*;

#[test]
fn each_marker_s_rule_is_named_in_order_and_each_name_is_held_once() {
    let names = RuleNames::from_iter(["a", "b", "a", "a"]);

    assert!(names == ["a", "b", "a", "a"] && names != ["a", "b"]);
    assert_eq!((names.len(), names.is_empty()), (4, false));
    assert_eq!(names.names, ["a", "b"]);
    assert!(RuleNames::default().is_empty());
}

#[test]
fn the_names_of_more_markers_follow_the_first() {
    let mut first = RuleNames::from_iter(["a"]);

    first.append(RuleNames::from_iter(["b", "a"]));
    let mut none = RuleNames::default();
    none.append(first.clone());

    assert_eq!(none, first);
    assert_eq!(first, ["a", "b", "a"]);
    assert_eq!(first.names, ["a", "b"]);
}
