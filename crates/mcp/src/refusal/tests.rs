use super::*;
use crate::Note;
use record::id::Seq;

/// Why a read failed, as no answer may repeat it.
const CAUSE: &str = "the payload of w:3: no such file";

#[test]
fn each_thing_that_cannot_be_read_has_a_fixed_text_of_its_own() {
    let act = Address::new(crate::tests::fixture().ingested.writer, Seq::FIRST);
    for (what, text) in [
        (
            Unread::SearchIndex,
            "the search index cannot be read: run parinn verify",
        ),
        (
            Unread::QuarantineSet,
            "the quarantine set cannot be read: run parinn verify",
        ),
        (
            Unread::Record,
            "the record cannot be read: run parinn verify",
        ),
        (
            Unread::RecordAtAddress,
            "the record cannot be read at this address: run parinn verify",
        ),
        (
            Unread::LandmarksInTime,
            "the landmarks were not read within their deadline: ask for scope \"run\", or search with event_search",
        ),
        (
            Unread::WideningQuarantine(act),
            &format!(
                "the selector of the widening quarantine at {act} cannot be read, so every recall is refused until this node's principal releases it at a terminal: parinn quarantine release --range {act}"
            ),
        ),
    ] {
        assert_eq!(what.refusal(), text);
    }
}

#[test]
fn a_failed_read_keeps_its_cause_and_a_refused_call_its_text() {
    let failed = unread(Unread::Record)(CAUSE);
    let refused = Refusal::from("the event lies in another room");

    assert_eq!(
        failed,
        Refusal::Unread {
            what: Unread::Record,
            cause: CAUSE.to_owned(),
        }
    );
    assert_eq!(failed.into_cause(), CAUSE);
    assert_eq!(refused.into_cause(), "the event lies in another room");
}

#[test]
fn answering_a_failed_read_notes_its_cause_which_the_answer_leaves_out() {
    let server = crate::tests::fixture().server();

    let said = server.answer("event_get", unread(Unread::QuarantineSet)(CAUSE));

    assert_eq!(said, Unread::QuarantineSet.refusal());
    assert_eq!(
        server.take_notes(),
        [Note::Unread {
            tool: "event_get",
            what: Unread::QuarantineSet,
            cause: CAUSE.to_owned(),
        }]
    );
}

#[test]
fn answering_a_refused_call_says_its_text_and_notes_nothing() {
    let server = crate::tests::fixture().server();

    let said = server.answer("event_get", "the event lies in another room".into());

    assert_eq!(said, "the event lies in another room");
    assert!(server.take_notes().is_empty());
}
