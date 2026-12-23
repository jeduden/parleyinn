use super::*;
use crate::testing::{FakeFinder, fact, list};

#[test]
fn an_input_list_is_a_set_of_facts_in_sorted_order() {
    let one = list(&[(Kind::Name, "b", "1"), (Kind::File, "a", "1")]);
    let two = list(&[
        (Kind::File, "a", "1"),
        (Kind::Name, "b", "1"),
        (Kind::Name, "b", "1"),
    ]);
    assert_eq!(one, two);
    assert_eq!(one.digest(), two.digest());
    assert_eq!(one.facts().next(), Some(&fact(Kind::File, "a", "1")));
}

#[test]
fn the_digest_is_over_a_length_prefixed_encoding() {
    let digests = [
        list(&[]),
        list(&[(Kind::File, "ab", "c")]),
        list(&[(Kind::File, "a", "bc")]),
        list(&[(Kind::Program, "ab", "c")]),
        list(&[(Kind::File, "ab", "c"), (Kind::File, "d", "")]),
    ]
    .map(|l| l.digest());
    for (at, digest) in digests.iter().enumerate() {
        assert!(!digests[at + 1..].contains(digest), "{at}");
    }
    let mut bytes = 1_u64.to_be_bytes().to_vec();
    bytes.push(0);
    for part in ["a", "v"] {
        bytes.extend(1_u64.to_be_bytes());
        bytes.extend(part.as_bytes());
    }
    assert_eq!(list(&[(Kind::File, "a", "v")]).digest(), Digest::of(&bytes));
}

#[test]
fn what_a_list_names_leaves_the_values_out() {
    let one = list(&[(Kind::File, "a", "1")]);
    let two = list(&[(Kind::File, "a", "2")]);
    let other = list(&[(Kind::Name, "a", "1")]);
    assert_eq!(one.names(), two.names());
    assert_eq!(one.names().digest(), two.names().digest());
    assert_ne!(one.names().digest(), other.names().digest());
}

#[test]
fn a_tree_gives_the_value_of_each_name_now() {
    let finder = FakeFinder::new(&[(Kind::File, "a", "2")]);
    let found = InputList::found(&list(&[(Kind::File, "a", "1")]).names(), &finder).unwrap();
    assert_eq!(found, list(&[(Kind::File, "a", "2")]));
}

#[test]
fn a_tree_that_cannot_be_read_is_an_error() {
    let finder = FakeFinder::broken();
    let kept = list(&[(Kind::File, "a", "1")]);
    assert!(InputList::found(&kept.names(), &finder).is_err());
    assert!(kept.holds(&finder).is_err());
}

#[test]
fn a_list_holds_only_when_every_fact_does() {
    let kept = list(&[(Kind::File, "a", "1"), (Kind::Name, "n", ABSENT)]);
    let finder = FakeFinder::new(&[(Kind::File, "a", "1")]);
    assert!(kept.holds(&finder).unwrap());
    assert!(!kept.holds(&FakeFinder::new(&[])).unwrap());
}

#[test]
fn only_changed_contents_of_files_differ_in_contents_alone() {
    let kept = list(&[(Kind::File, "a", "1"), (Kind::Name, "n", "dir")]);
    let changed = list(&[(Kind::File, "a", "2"), (Kind::Name, "n", "dir")]);
    assert!(kept.differs_in_contents_only(&changed));
    assert!(!kept.differs_in_contents_only(&kept));
}

#[test]
fn a_file_gone_or_appeared_is_more_than_contents() {
    let here = list(&[(Kind::File, "a", "1")]);
    let gone = list(&[(Kind::File, "a", ABSENT)]);
    assert!(!here.differs_in_contents_only(&gone));
    assert!(!gone.differs_in_contents_only(&here));
}

#[test]
fn any_other_kind_or_name_that_differs_is_more_than_contents() {
    for kind in [
        Kind::Program,
        Kind::Name,
        Kind::Folder,
        Kind::Environment,
        Kind::Command,
    ] {
        let kept = list(&[(kind, "x", "1"), (Kind::File, "a", "1")]);
        let now = list(&[(kind, "x", "2"), (Kind::File, "a", "2")]);
        assert!(!kept.differs_in_contents_only(&now), "{kind:?}");
    }
    let one = list(&[(Kind::File, "a", "1")]);
    let other = list(&[(Kind::File, "b", "2")]);
    assert!(!one.differs_in_contents_only(&other));
}
