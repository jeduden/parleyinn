//! What a purge leaves of whether capture is on (ADM-02, ADM-07).

use store::StoreError;

use super::*;

/// A fixture whose room was purged after an act turned capture off.
fn purged_with_capture_off() -> Fixture {
    let mut f = fixture();
    take(&mut f, &Act::CaptureOff);
    let got = selected(&f, &Scope::Room(f.node.personal_room()));
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();
    f
}

/// Whether capture is on by the acts in `f`'s device seat.
fn capture_is_on(f: &Fixture) -> bool {
    crate::act::capture_is_on_in(&f.store, f.node.device_writer()).unwrap()
}

/// ADM-07: whether capture is on derives as before a purge, from what
/// the tombstone keeps of the act that turned it off (ADM-02).
#[test]
fn a_room_purge_leaves_capture_off() {
    assert!(!capture_is_on(&purged_with_capture_off()));
}

/// The act that turned capture off keeps its place in the log once purged,
/// so one after it turns capture on.
#[test]
fn capture_turns_on_again_after_a_room_purge_left_it_off() {
    let mut f = purged_with_capture_off();

    take(&mut f, &Act::CaptureOn);

    assert!(capture_is_on(&f));
}

/// I6: a tombstone may keep the act that turned capture off, so whether
/// capture is on does not read once the tombstone's content is lost from
/// the payload store (REC-09), rather than read as on.
#[test]
fn the_lost_content_of_a_tombstone_hides_whether_capture_is_on() {
    let mut f = fixture();
    take(&mut f, &Act::CaptureOff);
    let room = f.node.personal_room();
    for _ in 0..40 {
        take(&mut f, &pin_add(&room.to_string()));
    }
    let got = selected(&f, &Scope::Room(room));
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();
    assert!(!capture_is_on(&f));

    std::fs::remove_dir_all(f.dir.path().join(".parinn/payloads")).unwrap();

    let read = crate::act::capture_is_on_in(&f.store, f.node.device_writer());
    assert!(
        matches!(read, Err(AdminError::Store(StoreError::Payload { .. }))),
        "{read:?}"
    );
}
