use std::error::Error as _;

use super::*;

#[test]
fn an_error_names_the_path_and_keeps_its_cause() {
    let error = Error::at(Path::new("/s"))(io::Error::other("full"));
    assert_eq!(error.to_string(), "cannot use /s: full");
    assert_eq!(error.source().unwrap().to_string(), "full");
}

#[test]
fn a_tree_error_keeps_its_cause() {
    let error = Error::Find(io::Error::other("gone"));
    assert_eq!(error.to_string(), "cannot read what a fact names: gone");
    assert_eq!(error.source().unwrap().to_string(), "gone");
}
