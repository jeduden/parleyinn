//! The principal's search and expand of a room this node holds and no
//! run of it has a seat in (VIEW-09), such as the one a backup restore
//! of another node's copy brings (ADM-06): served at a terminal, and
//! nowhere an agent calls (OQ-45).

use super::*;
use crate::tests::audited;
use key::certificate::{SeatCertificate, SeatKind};
use key::random::OsEntropy;
use key::signing::{DeviceKey, SeatKey};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::RoomId;
use store::{NewEvent, Store, StoredSeat};

/// Another node's room as `p`'s home holds it, and the writer of a run
/// seat in it.
struct Held {
    room: String,
    run: String,
}

/// A process whose own run says `own needle`, and whose home holds
/// another node's room, a run there saying `lines`.
fn holding(lines: &[String]) -> (Process, Held) {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("own needle\n")], &DEV);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let key = DeviceKey::mint(&mut OsEntropy).unwrap();
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let room = RoomId::derive(&[2; 32], &[2; 16]);
    let cert = SeatCertificate::issue(&key, &seat, room, SeatKind::Run, false).unwrap();
    let record = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    };
    let events: Vec<NewEvent> = lines
        .iter()
        .map(|text| NewEvent {
            kind: EventKind::UnparsedLine,
            provenance: Provenance::Unparsed,
            content: json!({"line": 1, "text": text}),
            commitment_key: CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        })
        .collect();
    let mut store = Store::open(&home.store()).unwrap();
    store
        .add_seat_and_append(&record, record.writer, &events)
        .unwrap();
    let held = Held {
        room: room.to_string(),
        run: record.writer.to_string(),
    };

    (p, held)
}

fn two_lines() -> [String; 2] {
    ["other quiet", "other needle"].map(str::to_owned)
}

#[test]
fn at_a_terminal_the_principal_reads_a_room_this_node_holds_by_its_name_or_an_address() {
    let (p, held) = holding(&two_lines());
    let range = format!("{}:1-2", held.run);
    let address = format!("parinn:room/{}/w/{}/1-2", held.room, held.run);

    let found = p.invoke(&["event", "search", "needle", "--room", &held.room], &DEV);
    let named = p.invoke(&["event", "expand", &range, "--room", &held.room], &DEV);
    let full = p.invoke(&["event", "expand", &address], &DEV);
    let short = p.invoke(&["event", "expand", &range], &DEV);
    let own = p.invoke(&["event", "search", "needle"], &DEV);

    assert_eq!((found.0, found.2.as_str()), (crate::EXIT_OK, ""));
    assert!(found.1.contains("    other needle\n"), "{}", found.1);
    assert!(!found.1.contains("own needle"), "{}", found.1);
    assert_eq!((named.0, named.2.as_str()), (crate::EXIT_OK, ""));
    assert!(named.1.contains("    other quiet\n") && named.1.contains("    other needle\n"));
    assert_eq!((&full, &short), (&named, &named));
    for out in [&found.1, &named.1] {
        assert!(out.contains(" trust=untrusted origin=peer run=other"));
        assert!(!out.contains("trust=trusted"), "{out}");
    }
    assert!(own.1.contains("own needle") && !own.1.contains("other needle"));
}

/// What a server that serves only the personal room says of another.
const PERSONAL_ONLY: &str =
    "this server serves no run yet, so scope \"room\" serves only the personal room";

#[test]
fn off_a_terminal_only_the_personal_room_is_served_and_the_refusal_is_counted() {
    let (mut p, held) = holding(&two_lines());
    p.terminal = false;
    let range = format!("{}:1-2", held.run);
    let address = format!("parinn:room/{}/w/{}/1-2", held.room, held.run);
    let calls: [(&[&str], &str); 4] = [
        (
            &["event", "search", "needle", "--room", &held.room],
            PERSONAL_ONLY,
        ),
        (
            &["event", "expand", &range, "--room", &held.room],
            PERSONAL_ONLY,
        ),
        (&["event", "expand", &address], PERSONAL_ONLY),
        (
            &["event", "expand", &range],
            "the event lies in another room",
        ),
    ];

    for (args, said) in calls {
        let (code, out, err) = p.invoke(args, &DEV);

        assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""), "{args:?}");
        assert_eq!(err, format!("parinn event: {said}\n"), "{args:?}");
    }
    let refused = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("recall_refused"))
        .count();
    assert_eq!(refused, calls.len());
    assert_eq!(recalls(&p), Vec::<Value>::new());
}

#[test]
fn an_mcp_server_serves_no_room_but_the_personal_one_even_at_a_terminal() {
    let (mut p, held) = holding(&two_lines());
    assert!(p.terminal);
    p.lines = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "event_expand",
            "arguments": {"range": format!("{}:1-2", held.run), "scope": "room", "room": held.room},
        }})
        .to_string(),
    ];

    let (code, out, _) = p.invoke(&["mcp"], &DEV);

    assert_eq!(code, crate::EXIT_OK);
    let reply: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(reply["result"]["isError"], true, "{out}");
    assert_eq!(reply["result"]["content"][0]["text"], PERSONAL_ONLY);
}

#[test]
fn a_room_this_node_does_not_hold_is_refused_in_fixed_text() {
    let (p, _) = holding(&two_lines());
    let unheld = RoomId::derive(&[9; 32], &[9; 16]).to_string();

    let (code, out, err) = p.invoke(&["event", "search", "needle", "--room", &unheld], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""));
    assert_eq!(err, "parinn event: this node holds no such room\n");
}

#[test]
fn every_address_a_terminal_shows_of_a_held_room_reads_the_same_event_alone() {
    let lines = ["purged", "suspect", "other needle"].map(str::to_owned);
    let (p, held) = holding(&lines);
    let at = |seq: u8| format!("{}:{seq}", held.run);
    let ran = |args: &[&str]| {
        let (code, out, err) = p.invoke(args, &DEV);
        assert_eq!(code, crate::EXIT_OK, "{args:?}: {err}");
        out
    };
    ran(&["risk-acceptance", "record"]);
    ran(&["purge", "--range", &at(1)]);
    ran(&["quarantine", "add", "--range", &at(2)]);
    // The first label a command line names gives every writer one.
    ran(&["event", "expand", "A1:1"]);

    let hits = ran(&["event", "search", "needle", "--room", &held.room]);
    let read = ran(&["event", "expand", &format!("{}:1-2", held.run)]);

    let hit = hits.lines().find(|line| line.contains(" trust=")).unwrap();
    let hit = hit.split(' ').next().unwrap();
    assert!(ran(&["event", "expand", hit]).contains("\n    other needle\n"));
    for (mark, label, after) in [
        ("tombstone", "A2·1", " purged"),
        ("quarantine marker", "A2·2", ""),
    ] {
        let shown = format!("\n{mark} {label}{after}\n");
        assert!(read.contains(&shown), "{read}");
        assert!(ran(&["event", "expand", label]).ends_with(&shown));
    }
}

/// The content lines `event expand` shows for `range`, going on by the
/// flags each output says to go on with, and how many calls that took.
fn read_through(p: &Process, range: &[&str]) -> (usize, Vec<String>) {
    let mut rest: Vec<String> = range.iter().map(|word| (*word).to_owned()).collect();
    let (mut calls, mut shown) = (0, Vec::new());
    loop {
        let mut args = vec!["event", "expand"];
        args.extend(rest.iter().map(String::as_str));
        let (code, out, err) = p.invoke(&args, &DEV);
        assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""), "{args:?}");
        calls += 1;
        let lines = out.lines().filter_map(|line| line.strip_prefix(MARGIN));
        shown.extend(lines.map(str::to_owned));
        let on = "cut at the cap: continue with ";
        let Some(flags) = out.lines().find_map(|line| line.strip_prefix(on)) else {
            return (calls, shown);
        };
        rest = flags.split(' ').map(str::to_owned).collect();
    }
}

#[test]
fn a_read_cut_at_the_cap_goes_on_by_the_flags_it_shows_in_whichever_room_it_reads() {
    let said: Vec<String> = (1..=60)
        .map(|n| format!("line {n} {}", "w".repeat(600)))
        .collect();
    let (p, held) = holding(&said);
    let range = format!("{}:1-60", held.run);
    let address = format!("parinn:room/{}/w/{}/1-60", held.room, held.run);
    let own = Process::new();
    let transcript = own.transcript(&format!("{}\n", said.join("\n")));
    own.invoke(&["ingest", "--path", &transcript], &DEV);

    let by_flag = read_through(&p, &[&range, "--room", &held.room]);
    let by_address = read_through(&p, &[&address]);
    let personal = read_through(&own, &[&format!("{}:1-60", first_writer(&own))]);

    for (calls, shown) in [by_flag, by_address, personal] {
        assert!(calls > 1, "the read is cut");
        assert_eq!(shown, said);
    }
}
