//! The parinn tests of the void create room acts `parinn verify` shows
//! (LANE-35).

#[test]
fn verify_shows_each_void_create_room_act_by_its_full_address() {
    let writer = record::id::WriterId::derive(&[1; 32]);
    let room = record::id::RoomId::derive(&[2; 32], &[3; 16]);
    let at = record::id::Address::new(writer, record::id::Seq::FIRST);
    let report = administration::verify::Report {
        writers: 1,
        events: 1,
        order: vec![at],
        rooms: std::collections::BTreeMap::from([(writer, room)]),
        seats: Vec::new(),
        open_segments: Vec::new(),
        void_create_room_acts: vec![at],
    };
    let checked = audit::log::Checked {
        files: 1,
        entries: 0,
    };
    let line = |as_json| {
        crate::verify_command::verified_line(
            as_json,
            &report,
            false,
            &checked,
            &crate::sources::Completeness::default(),
            crate::verify_command::Checks {
                shape: administration::verify::Shape::Checked,
                unfinished: &[],
            },
        )
    };

    let v: serde_json::Value = serde_json::from_str(&line(true)).unwrap();
    assert_eq!(
        v["void_create_room_acts"],
        serde_json::json!([at.full(&room)])
    );
    assert!(
        line(false).contains(&format!(
            "; void create room acts, each naming a room id its seat's first key does not derive: {}",
            at.full(&room)
        )),
        "{}",
        line(false)
    );
}
