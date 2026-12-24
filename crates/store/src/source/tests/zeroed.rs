//! A purged line found after the hash began, where the hash has others
//! yet to reach (SEC-31).

use super::*;

#[test]
fn a_span_zeroed_among_those_still_ahead_is_taken_in_its_place() {
    let span = |offset| Span { offset, length: 1 };
    let given = [span(3), span(7)];
    let mut hash = Zeroed::new(&given);
    hash.update(b"ab");

    // Before the first still ahead, between the two and after the last.
    for offset in [2, 5, 8] {
        hash.zero(span(offset));
    }
    hash.update(b"cdefghij");

    assert_eq!(hash.digest(), Digest::of(&[b"ab\0\0e\0g\0\0j"]));
}
