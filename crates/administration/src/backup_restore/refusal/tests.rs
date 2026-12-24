use record::id::RoomId;

use super::*;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn act() -> Address {
    Address::new(writer(1), Seq::new(4).unwrap())
}

/// The tombstone's cause over events 2 to 5 of the first writer.
fn purged(author: Option<SeatId>) -> Refusal {
    Refusal::PurgedInTheCopy {
        writer: writer(1),
        first: Seq::new(2).unwrap(),
        last: Seq::new(5).unwrap(),
        author,
    }
}

/// Checks what `refusal` gives an audit entry and tells the principal,
/// and that the entry shows its key as it is.
fn says(refusal: &Refusal, detail: &str, key: &str, text: &str) {
    assert_eq!(refusal.detail(), detail);
    assert_eq!(refusal.key().as_deref(), Some(key));
    assert_eq!(refusal.to_string(), text);
    let plain = |c: char| c.is_ascii_alphanumeric() || "_.:*-".contains(c);
    assert!(key.len() <= 160 && key.chars().all(plain), "{key}");
}

#[test]
fn a_quarantine_in_force_is_named_by_its_act_and_no_release_is_advised() {
    says(
        &Refusal::QuarantineInForce { act: act() },
        "refused: a quarantine in force in the copy is not held here",
        &act().to_string(),
        &format!(
            "the copy holds a quarantine in force, added at {}, that this node does not hold: it \
             has to stay in force, and this parinn cannot carry it over yet",
            act()
        ),
    );
}

#[test]
fn a_tombstone_is_the_copys_claim_and_names_the_range_to_purge_here_first() {
    let range = format!("{}:2-5", writer(1));

    says(
        &purged(None),
        "refused: a tombstone of the copy names content this node still holds",
        &range,
        &format!(
            "a tombstone of the copy claims a purge of {range}, whose content this node still \
             holds: that is the copy's word and no proof that you took that purge, so only if \
             you did, run parinn purge --range {range} first, which cannot be undone"
        ),
    );
}

#[test]
fn a_tombstone_over_a_principal_act_names_the_author_to_purge() {
    let range = format!("{}:2-5", writer(1));
    let author = SeatId::derive(&RoomId::derive(&[1; 32], &[3; 16]), &[1; 32]);

    says(
        &purged(Some(author)),
        "refused: a tombstone of the copy names content this node still holds",
        &range,
        &format!(
            "a tombstone of the copy claims a purge of {range}, whose content this node still \
             holds: that is the copy's word and no proof that you took that purge, so only if \
             you did, run parinn purge --author {author} first, as a principal act is in it, \
             which cannot be undone and erases everything that seat wrote here, pin texts \
             included, not {range} alone"
        ),
    );
}

#[test]
fn a_writer_that_cannot_be_reinstated_is_named() {
    let named = writer(1).to_string();

    says(
        &Refusal::OtherSeat { writer: writer(1) },
        "refused: the copy holds another seat certificate for a writer held here",
        &named,
        &format!("the copy holds another seat certificate for writer {named} than this node"),
    );
    says(
        &Refusal::PersonalRoom { writer: writer(1) },
        "refused: the copy holds more of this node's personal room than this node",
        &named,
        &format!(
            "the copy holds more of writer {named} than this node, in this node's personal room: \
             this parinn cannot reinstate it yet"
        ),
    );
    says(
        &Refusal::SharedIndexSlot {
            writer: writer(1),
            with: writer(2),
        },
        "refused: the search index holds the events of only one of two writers",
        &named,
        &format!(
            "the search index can hold the events of only one of writer {named} of the copy and \
             writer {}: this parinn cannot reinstate writer {named}",
            writer(2)
        ),
    );
}

#[test]
fn an_event_that_cites_one_not_held_names_both_and_advises_a_new_home() {
    let cited = Address::new(writer(2), Seq::new(7).unwrap());

    says(
        &Refusal::CitesLackingEvent {
            citing: act(),
            cited,
        },
        "refused: an event of the copy cites one this node would not hold",
        &cited.to_string(),
        &format!(
            "event {} of the copy cites event {cited}, which this node neither holds nor would \
             reinstate, so its record would not pass verify: to recall what the copy holds, make \
             this backup restore in a new home: PARINN_HOME names its directory",
            act()
        ),
    );
}

#[test]
fn a_purge_of_this_node_names_the_purge_to_take_where_the_copy_was_taken() {
    let room = RoomId::derive(&[1; 32], &[3; 16]);

    says(
        &Refusal::PurgedHere {
            act: act(),
            scope: Some(Scope::Room(room)),
        },
        "refused: a purge act of this node covers events of the copy",
        &act().to_string(),
        &format!(
            "the purge act at {} of this node, of scope room {room}, covers events this backup \
             restore would reinstate: run parinn purge --room {room} where the copy was taken, \
             then take a new backup there",
            act()
        ),
    );
    says(
        &Refusal::PurgedHere {
            act: act(),
            scope: None,
        },
        "refused: a purge act of this node has a scope that does not read",
        &act().to_string(),
        &format!(
            "the purge act at {} of this node has a scope this parinn does not read, so it \
             cannot tell whether it covers events of the copy",
            act()
        ),
    );
}

#[test]
fn a_run_quarantined_by_name_names_the_writer_to_quarantine_first() {
    let named = writer(1).to_string();

    says(
        &Refusal::QuarantinedRun {
            run: "session-9/agent-1".to_owned(),
            writer: writer(1),
        },
        "refused: a run of the copy is quarantined here by its name alone",
        &named,
        &format!(
            "run session-9/agent-1 is quarantined here by its name, which its writer {named} \
             does not keep once reinstated: run parinn quarantine add --writer {named} --reason \
             TEXT first"
        ),
    );
}
