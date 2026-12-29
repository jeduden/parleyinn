use super::*;
use crate::{Place, Position, Search, SeatId, StoredSeat};
use record::chain;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::RoomId;
use search::Request;
use serde_json::json;
use std::path::Path;
use testkit::TempDir;

const MARKER: &str = "zebrapurge7";

fn room() -> RoomId {
    RoomId::derive(&[1; 32], &[2; 16])
}

pub(super) fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

pub(super) fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

pub(super) fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn seated(store: &mut Store, n: u8) {
    store
        .add_seat(&StoredSeat {
            writer: writer(n),
            seat: SeatId::derive(&room(), &[n; 32]),
            room: room(),
            certificate: json!({}),
        })
        .unwrap();
}

/// A transcript line of `text`, keyed by `n`, stamped with a time.
pub(super) fn line(n: u64, text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"line": n, "text": text}),
        commitment_key: CommitmentKey::from_bytes([n as u8; 32]),
        transcript_timestamp: Some("2026-01-01T00:00:00Z".to_owned()),
    }
}

/// A tombstone-like event the caller records with the erasure.
pub(super) fn recorded(n: u64) -> NewEvent {
    NewEvent {
        kind: EventKind::Tombstone,
        provenance: Provenance::Structural,
        content: json!({"count": n}),
        commitment_key: CommitmentKey::from_bytes([200 + n as u8; 32]),
        transcript_timestamp: None,
    }
}

/// A store with writer 1 holding `lines`, and writer 2 the device seat.
pub(super) fn filled(dir: &TempDir, lines: &[&str]) -> Store {
    let mut store = open(dir);
    seated(&mut store, 1);
    seated(&mut store, 2);
    let events: Vec<NewEvent> = lines.iter().zip(1..).map(|(t, n)| line(n, t)).collect();
    store.append(writer(1), &events).unwrap();
    store
}

/// A store as `filled`, the device seat holding an event already.
fn device_filled(dir: &TempDir, lines: &[&str]) -> Store {
    let mut store = filled(dir, lines);
    store.append(writer(2), &[line(50, "device")]).unwrap();
    store
}

pub(super) fn range(first: u64, last: u64) -> Erase {
    Erase {
        writer: writer(1),
        first: seq(first),
        last: seq(last),
    }
}

fn find(store: &Store, text: &str) -> usize {
    let query = search::compile(&Request {
        text,
        ..Request::default()
    })
    .unwrap();
    let search = Search {
        query: &query,
        rooms: &[],
        writers: &[],
        provenance: &[],
        provenance_families: &[],
        since: None,
        until: None,
        k: 10,
        deadline: Duration::from_secs(2),
    };

    store.search(&search).unwrap().len()
}

use std::time::Duration;

#[test]
fn a_purge_erases_what_confirms_a_guess_and_keeps_the_chain() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", MARKER, "three"]);
    let before = store.log(writer(1)).unwrap();

    let purged = store
        .purge(writer(2), &[recorded(1)], &[range(2, 2)])
        .unwrap();

    let after = store.log(writer(1)).unwrap();
    assert_eq!(purged.events, 1);
    assert_eq!(purged.appended, [Address::new(writer(2), seq(1))]);
    assert!(purged.finished.vacuumed && !purged.finished.nothing);
    assert!(purged.finish_failure.is_none());
    assert_eq!(after[1].content, None);
    assert_eq!(after[1].commitment_key, None);
    assert_eq!(after[1].payload, None);
    assert_eq!(after[1].transcript_timestamp, None);
    assert_eq!(after[1].link, before[1].link, "the header and hash stay");
    assert_eq!(after[0], before[0]);
    assert_eq!(after[2], before[2]);
    let links: Vec<_> = after.iter().map(|s| s.link.clone()).collect();
    chain::check_writer(writer(1), &links).unwrap();
}

#[test]
fn what_a_purge_records_lands_in_the_device_seat_s_log() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", "two"]);

    store
        .purge(writer(2), &[recorded(1), recorded(2)], &[range(1, 2)])
        .unwrap();

    let log = store.log(writer(2)).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[1].content, Some(json!({"count": 2})));
    assert!(store.segments(writer(2)).unwrap().last().unwrap().closed);
}

#[test]
fn a_purge_that_cannot_record_erases_nothing() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", MARKER]);
    let mut bad = recorded(1);
    bad.content = json!({"x": 0.5});

    let err = store.purge(writer(2), &[bad], &[range(2, 2)]).unwrap_err();

    assert!(matches!(err, StoreError::Encoding(_)), "{err}");
    assert!(store.log(writer(1)).unwrap()[1].content.is_some());
    assert!(!store.purge_pending().unwrap());
}

#[test]
fn a_purged_event_is_no_search_hit_and_the_index_matches_a_rebuild() {
    let dir = TempDir::new().unwrap();
    let mut store = device_filled(&dir, &["one", MARKER, "three"]);
    assert_eq!(find(&store, MARKER), 1);

    let purged = store.purge(writer(2), &[], &[range(2, 2)]).unwrap();

    assert_eq!(purged.appended, []);
    assert_eq!(find(&store, MARKER), 0);
    assert_eq!(find(&store, "three"), 1);
    let kept = store.search_index_digest().unwrap();
    store.rebuild_search_index().unwrap();
    assert_eq!(store.search_index_digest().unwrap(), kept);
}

/// Every file under `dir`, with its bytes.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push((path.display().to_string(), std::fs::read(&path).unwrap()));
        }
    }

    out
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn nothing_of_a_purged_event_stays_in_any_file() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", MARKER]);
    let big = NewEvent {
        content: json!({"text": format!("{MARKER} {}", "lorem ".repeat(2000))}),
        ..line(3, MARKER)
    };
    store.append(writer(1), &[big]).unwrap();
    let key = CommitmentKey::from_bytes([3; 32]);
    let payload = store.log(writer(1)).unwrap()[2]
        .payload
        .clone()
        .unwrap()
        .name;
    assert!(dir.path().join("payloads").join(&payload).exists());
    assert!(
        files(dir.path())
            .iter()
            .any(|(_, b)| holds(b, MARKER.as_bytes()))
    );

    store
        .purge(writer(2), &[recorded(1)], &[range(2, 3)])
        .unwrap();

    assert!(!store.purge_pending().unwrap());
    for (path, bytes) in files(dir.path()) {
        assert!(
            !holds(&bytes, MARKER.as_bytes()),
            "{path} holds the content"
        );
        assert!(
            !holds(&bytes, key.to_hex().as_bytes()),
            "{path} holds the key"
        );
    }
    assert!(!dir.path().join("payloads").join(&payload).exists());
    assert!(store.log(writer(1)).unwrap()[0].content.is_some());
}

#[test]
fn the_prompt_commitment_a_purged_line_used_up_goes_with_it() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a prompt", "other"]);
    for id in ["p-1", "p-2"] {
        store
            .conn
            .execute(
                "INSERT INTO prompt_commitments VALUES ('s', ?1, ?2, 'c', 1)",
                params![id, "k".repeat(64)],
            )
            .unwrap();
    }
    let matched = |event: Address, id: &str| NewEvent {
        kind: EventKind::PromptMatch,
        provenance: Provenance::Structural,
        content: json!({"event": event.to_string(), "prompt_id": id, "result": "matched"}),
        commitment_key: CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    };
    store
        .append(
            writer(2),
            &[
                matched(Address::new(writer(1), seq(1)), "p-1"),
                matched(Address::new(writer(1), seq(2)), "p-2"),
                // A match naming no address, or one of another writer.
                matched(Address::new(writer(2), seq(1)), "p-2"),
            ],
        )
        .unwrap();
    store
        .append(
            writer(2),
            &[NewEvent {
                content: json!({"event": 7, "prompt_id": 7}),
                ..matched(Address::new(writer(2), seq(1)), "x")
            }],
        )
        .unwrap();

    store.purge(writer(2), &[], &[range(1, 1)]).unwrap();

    let kept: Vec<(String, String)> = store
        .conn
        .prepare("SELECT prompt_id, commitment_key FROM prompt_commitments ORDER BY prompt_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        kept,
        [
            ("p-1".to_owned(), String::new()),
            ("p-2".to_owned(), "k".repeat(64))
        ]
    );
}

/// A disk whose removals fail while `broken` holds.
struct Breaking(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Disk for Breaking {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        crate::OsDisk.write_synced(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        crate::OsDisk.rename(from, to)
    }
    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        crate::OsDisk.sync_dir(dir)
    }
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        crate::OsDisk.read(path)
    }
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        if self.0.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(std::io::Error::other("the disk is gone"));
        }
        crate::OsDisk.remove(path)
    }
}

use crate::Disk;

#[test]
fn a_purge_cut_short_is_finished_by_the_next_attempt() {
    use std::sync::atomic::Ordering;
    let dir = TempDir::new().unwrap();
    let broken = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut store = filled(&dir, &["one"]).with_disk(Box::new(Breaking(broken.clone())));
    let big = NewEvent {
        content: json!({"text": format!("{MARKER} {}", "lorem ".repeat(2000))}),
        ..line(2, MARKER)
    };
    store.append(writer(1), &[big]).unwrap();

    let cut = store
        .purge(writer(2), &[recorded(1)], &[range(2, 2)])
        .unwrap();

    let why = cut.finish_failure.unwrap();
    assert!(why.to_string().contains("the disk is gone"), "{why}");
    assert!(std::error::Error::source(&why).is_some(), "with its cause");
    assert_eq!(cut.finished, Finished::default());
    assert_eq!(cut.events, 1);
    assert_eq!(
        store.log(writer(1)).unwrap()[1].content,
        None,
        "the erasure stands"
    );
    assert!(store.purge_pending().unwrap());
    let recorded = store.log(writer(2)).unwrap();
    assert_eq!(recorded.len(), 1, "and so does its record");
    assert_eq!(cut.appended, [Address::new(writer(2), seq(1))]);
    drop(store);
    broken.store(false, Ordering::SeqCst);
    let mut store = open(&dir).with_disk(Box::new(Breaking(broken)));

    let done = store.finish_purge().unwrap();

    assert_eq!(
        (done.payloads, done.vacuumed, done.nothing),
        (1, true, false)
    );
    assert!(!store.purge_pending().unwrap());
    for (path, bytes) in files(dir.path()) {
        assert!(!holds(&bytes, MARKER.as_bytes()), "{path}");
    }
    assert!(store.finish_purge().unwrap().nothing);
}

#[test]
fn the_ranges_a_purge_left_unfinished_are_named_until_it_finishes() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", "two", "three"]);
    assert_eq!(
        store.unfinished_purges().unwrap(),
        Vec::<String>::new(),
        "no journal yet"
    );
    store
        .purge(writer(2), &[recorded(1)], &[range(2, 3)])
        .unwrap();
    assert_eq!(store.unfinished_purges().unwrap(), Vec::<String>::new());
    store
        .conn
        .execute_batch(&format!(
            "INSERT INTO purge_journal (kind, target) VALUES ('index', '{0}:3-3'), \
             ('index', '{0}:2-2'), ('vacuum', '')",
            writer(1)
        ))
        .unwrap();

    assert_eq!(
        store.unfinished_purges().unwrap(),
        [format!("{}:2-2", writer(1)), format!("{}:3-3", writer(1))]
    );
    store.finish_purge().unwrap();
    assert_eq!(store.unfinished_purges().unwrap(), Vec::<String>::new());
}

#[test]
fn the_payloads_a_purge_left_are_named_until_it_removes_them() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    assert_eq!(pending_payloads(&store.conn).unwrap(), Vec::<String>::new());
    store.conn.execute_batch(SCHEMA).unwrap();
    let left = "0a".repeat(32);
    journal(&store.conn, PAYLOAD, &left).unwrap();
    journal(&store.conn, INDEX, "a range is no payload").unwrap();

    assert_eq!(pending_payloads(&store.conn).unwrap(), [left]);
    store.finish_purge().unwrap();
    assert_eq!(pending_payloads(&store.conn).unwrap(), Vec::<String>::new());
}

#[test]
fn a_store_that_never_purged_has_nothing_to_finish() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);

    assert!(!store.purge_pending().unwrap());
    assert_eq!(
        store.finish_purge().unwrap(),
        Finished {
            nothing: true,
            ..Finished::default()
        }
    );
}

#[test]
fn a_log_another_connection_holds_open_leaves_the_vacuum_for_later() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", MARKER]);
    store.conn.busy_timeout(Duration::ZERO).unwrap();
    let reader = Store::open_read_only(&dir.path().join("store.db")).unwrap();
    reader.conn.execute_batch("BEGIN").unwrap();
    reader
        .conn
        .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
        .unwrap();
    store
        .append(writer(1), &[line(3, "after the reader began")])
        .unwrap();

    store.purge(writer(2), &[], &[range(2, 2)]).unwrap();

    assert!(store.purge_pending().unwrap());
    let again = store.finish_purge().unwrap();
    assert!(!again.nothing && !again.vacuumed, "the vacuum is left");
    reader.conn.execute_batch("COMMIT").unwrap();
    let done = store.finish_purge().unwrap();
    assert!(done.vacuumed);
    assert!(!store.purge_pending().unwrap());
}

#[test]
fn a_journalled_range_that_does_not_parse_is_dropped() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    store.conn.execute_batch(SCHEMA).unwrap();
    journal(&store.conn, INDEX, "not a range").unwrap();

    let done = store.finish_purge().unwrap();

    assert_eq!(done.postings, 0);
    assert!(!store.purge_pending().unwrap());
}

#[test]
fn a_range_in_a_store_without_an_index_has_no_postings() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", "two"]);
    std::fs::remove_file(dir.path().join("search_index")).ok();
    store.conn.execute_batch("DETACH DATABASE idx").unwrap();

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert!(!store.purge_pending().unwrap());
}

#[test]
fn a_writer_that_does_not_hold_its_slot_has_no_postings_to_remove() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    let stranger = WriterId::derive(&[9; 32]);

    let removed = search_index::remove(&store.conn, stranger, seq(1), seq(5)).unwrap();

    assert_eq!(removed, 0);
    store
        .purge(
            writer(2),
            &[],
            &[Erase {
                writer: stranger,
                ..range(1, 5)
            }],
        )
        .unwrap();
}

#[test]
fn an_address_names_an_event_of_its_range_alone() {
    let r = range(2, 4);
    let a = |w: u8, n: u64| json!(Address::new(writer(w), seq(n)).to_string());

    assert!(names(&a(1, 2), &r) && names(&a(1, 4), &r));
    assert!(!names(&a(1, 1), &r) && !names(&a(1, 5), &r));
    assert!(!names(&a(2, 3), &r));
    for bad in [
        json!(7),
        json!("no colon"),
        json!("x:y"),
        json!(format!("{}:0", writer(1))),
    ] {
        assert!(!names(&bad, &r), "{bad}");
    }
}

#[test]
fn a_journalled_range_is_read_back() {
    let target = format!("{}:2-9", writer(1));

    assert_eq!(parse_range(&target), Some((writer(1), seq(2), seq(9))));
    for bad in [
        "",
        "x",
        &format!("{}:2", writer(1)),
        &format!("{}:a-b", writer(1)),
        "w:2-9",
    ] {
        assert_eq!(parse_range(bad), None, "{bad}");
    }
}

#[test]
fn a_prompt_match_of_a_purged_event_without_a_prompt_id_forgets_nothing() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a prompt"]);
    let named = Address::new(writer(1), seq(1)).to_string();
    let no_id = NewEvent {
        kind: EventKind::PromptMatch,
        provenance: Provenance::Structural,
        content: json!({"event": named, "prompt_id": 7}),
        commitment_key: CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    };
    store.append(writer(2), &[no_id]).unwrap();

    let purged = store.purge(writer(2), &[], &[range(1, 1)]).unwrap();

    assert_eq!(purged.events, 1);
}

/// A tool call's hook observation of harness session `session`, held
/// with its worktree match on `side`.
fn tool_call(session: &str, side: crate::Side) -> crate::Observation {
    crate::Observation {
        hook: "PreToolUse".to_owned(),
        harness_session: session.to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: None,
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: 1,
        hook_order: None,
        worktree_digest: None,
        worktree_match: Some(crate::WorktreeMatch {
            tool_use_id: "toolu_1".to_owned(),
            side,
            commit_id: Some("c".repeat(40)),
            tree_id: Some("e".repeat(40)),
            state: crate::WorktreeMatchState::Matches,
            agent_id: None,
        }),
    }
}

/// The hook observation event ingest records for `observation` in
/// writer 1's log.
fn observed(observation: &crate::Observation, n: u8) -> NewEvent {
    let mut content = json!({
        "hook": observation.hook,
        "harness_session": observation.harness_session,
        "run": writer(1).to_string(),
    });
    if let Some(m) = observation.worktree_match.as_ref() {
        content["tool_use_id"] = json!(m.tool_use_id);
        content["side"] = json!(m.side.as_str());
        content["commit_id"] = json!(m.commit_id);
        content["tree_id"] = json!(m.tree_id);
        content["state"] = json!(m.state.as_str());
    }
    NewEvent {
        kind: EventKind::HookObservation,
        provenance: Provenance::Structural,
        content,
        commitment_key: CommitmentKey::from_bytes([100 + n; 32]),
        transcript_timestamp: None,
    }
}

/// The worktree matches the store keeps: each one's harness session,
/// side and commit.
fn matches_kept(store: &Store) -> Vec<(String, String, Option<String>)> {
    store
        .hook_observations()
        .unwrap()
        .into_iter()
        .filter_map(|h| {
            let m = h.observation.worktree_match?;
            Some((
                h.observation.harness_session,
                m.side.as_str().to_owned(),
                m.commit_id,
            ))
        })
        .collect()
}

#[test]
fn the_worktree_match_of_a_purged_tool_call_goes_with_it() {
    use crate::Side::{After, Before};
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let calls = [
        tool_call("s", Before),
        tool_call("s", After),
        tool_call("t", Before),
    ];
    for (n, call) in (2..).zip(&calls) {
        let id = store.hold_observation(call, None).unwrap().0;
        store
            .append_observed(writer(1), &[(observed(call, n), id)])
            .unwrap();
    }
    // A hook observation event with no tool call's fields, beside them.
    store
        .append(
            writer(1),
            &[NewEvent {
                content: json!({"hook": "SessionStart", "harness_session": "s"}),
                ..observed(&calls[0], 9)
            }],
        )
        .unwrap();

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    let commit = Some("c".repeat(40));
    assert_eq!(
        matches_kept(&store),
        [
            ("s".to_owned(), "after".to_owned(), commit.clone()),
            ("t".to_owned(), "before".to_owned(), commit)
        ],
        "the purged call's alone; its other side and another session's stay"
    );
    store.purge(writer(2), &[], &[range(3, 5)]).unwrap();
    assert_eq!(matches_kept(&store), []);
}

#[test]
fn the_agent_id_of_a_purged_subagents_worktree_match_goes_with_it() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let mut calls = [
        tool_call("s", crate::Side::Before),
        tool_call("s", crate::Side::After),
    ];
    for call in &mut calls {
        if let Some(m) = call.worktree_match.as_mut() {
            m.agent_id = Some("a1".to_owned());
        }
    }
    for (n, call) in (2..).zip(&calls) {
        let id = store.hold_observation(call, None).unwrap().0;
        store
            .append_observed(writer(1), &[(observed(call, n), id)])
            .unwrap();
    }
    let agent_ids = |store: &Store| -> Vec<String> {
        store
            .conn
            .prepare("SELECT agent_id FROM hook_observation_fields ORDER BY observation")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(agent_ids(&store), ["a1", "a1"]);

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(agent_ids(&store), ["a1"], "the purged call's alone");
}

#[test]
fn a_repeated_tool_call_outside_the_purged_range_keeps_its_worktree_match() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    // The same harness session, tool_use_id and side twice, as a hook
    // firing twice or a forged hook input would hold them.
    let call = tool_call("s", crate::Side::Before);
    for n in [2, 3] {
        let id = store.hold_observation(&call, None).unwrap().0;
        store
            .append_observed(writer(1), &[(observed(&call, n), id)])
            .unwrap();
    }

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(
        matches_kept(&store),
        [("s".to_owned(), "before".to_owned(), Some("c".repeat(40)))],
        "only the purged observation's match goes"
    );
}

#[test]
fn a_purge_in_a_store_that_never_held_a_worktree_match_erases_as_before() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let call = observed(&tool_call("s", crate::Side::Before), 2);
    store.append(writer(1), &[call]).unwrap();

    let purged = store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(purged.events, 2);
}

#[test]
fn a_damaged_hook_observation_event_s_worktree_match_goes_by_its_address() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let call = tool_call("s", crate::Side::Before);
    let id = store.hold_observation(&call, None).unwrap().0;
    store
        .append_observed(writer(1), &[(observed(&call, 2), id)])
        .unwrap();
    store
        .conn
        .execute("UPDATE events SET content = 'not json' WHERE seq = 2", [])
        .unwrap();

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(matches_kept(&store), []);
    let addresses: i64 = store
        .conn
        .query_row("SELECT count(*) FROM worktree_match_addresses", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(addresses, 0, "the purged event's address goes too");
}

#[test]
fn a_purged_start_or_end_observation_forgets_its_worktree_digest_and_hook_order() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let observation = |hook: &str, digest: Option<&str>| crate::Observation {
        hook: hook.to_owned(),
        worktree_match: None,
        worktree_digest: digest.map(|d| crate::WorktreeDigest {
            digest: d.to_owned(),
            key: "k".to_owned(),
        }),
        ..tool_call("s", crate::Side::Before)
    };
    let held = [
        observation("SessionStart", Some("d")),
        observation("SessionEnd", None),
        observation("SessionStart", Some("e")),
    ];
    for (n, o) in (2..).zip(&held) {
        let id = store.hold_observation(o, None).unwrap().0;
        store
            .append_observed(writer(1), &[(observed(o, n), id)])
            .unwrap();
    }
    let kept = |store: &Store| -> Vec<(Option<i64>, Option<String>)> {
        store
            .conn
            .prepare(
                "SELECT hook_order, worktree_digest FROM hook_observation_fields
                 ORDER BY observation",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        kept(&store),
        [
            (Some(1), Some("d".to_owned())),
            (Some(2), None),
            (Some(3), Some("e".to_owned()))
        ]
    );

    store.purge(writer(2), &[], &[range(1, 3)]).unwrap();

    assert_eq!(
        kept(&store),
        [(Some(3), Some("e".to_owned()))],
        "the purged start and end observations' alone"
    );
}

#[test]
fn a_purge_of_a_store_holding_no_fields_table_forgets_its_matches() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let call = tool_call("s", crate::Side::Before);
    let id = store.hold_observation(&call, None).unwrap().0;
    store
        .append_observed(writer(1), &[(observed(&call, 2), id)])
        .unwrap();
    store
        .conn
        .execute_batch("DROP TABLE hook_observation_fields")
        .unwrap();

    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(matches_kept(&store), []);
}

#[test]
fn a_hook_order_a_purge_erased_is_never_reused() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a line"]);
    let call = tool_call("s", crate::Side::Before);
    let id = store.hold_observation(&call, None).unwrap().0;
    store
        .append_observed(writer(1), &[(observed(&call, 2), id)])
        .unwrap();
    store.purge(writer(2), &[], &[range(1, 2)]).unwrap();
    assert_eq!(matches_kept(&store), []);

    store
        .hold_observation(&tool_call("s", crate::Side::After), None)
        .unwrap();

    let held = store.hook_observations().unwrap().pop().unwrap();
    assert_eq!(held.observation.hook_order, Some(2));
}

/// SEC-31: an ingest that planned its lines before a purge would record
/// a copy of what the purge erased, so its append is refused whole.
#[test]
fn a_store_that_refuses_after_a_purge_records_no_line_planned_before_one() {
    let dir = TempDir::new().unwrap();
    let mut other = filled(&dir, &["erased", "kept"]);
    let ingest = || {
        let store = Store::open(&dir.path().join("store.db")).unwrap();
        store.refusing_after_a_purge().unwrap()
    };
    let mut early = ingest();
    let source = early.start_generation("/t/a.jsonl", "/t").unwrap();
    let place = |n: u64| Place {
        line: n,
        offset: (n - 1) * 10,
        length: 10,
        uuid: None,
    };
    let to = |n: u64| Position {
        offset: n * 10,
        prefix: record::digest::Digest::of(&[&n.to_be_bytes()]),
        lines: n,
        seen: n * 10,
    };
    let append = |store: &mut Store, n: u64| {
        let (events, places) = ([line(n, "a copy")], [place(n)]);
        store.append_lines_refusing(
            writer(3),
            &events,
            &places,
            &[true],
            source.id,
            &to(n),
            crate::Along::default(),
        )
    };
    append(&mut early, 1).unwrap();
    other.purge(writer(2), &[], &[range(1, 1)]).unwrap();

    let refused = append(&mut early, 2).unwrap_err();
    let unmoved = [
        early.advance_refusing(source.id, &to(2), &[place(2)]),
        early.advance(source.id, &to(2)),
        early
            .start_generation_at("/t/a.jsonl", "/t", to(2))
            .map(drop),
    ];

    assert!(matches!(refused, StoreError::Overtaken), "{refused}");
    for unmoved in unmoved {
        assert!(matches!(unmoved, Err(StoreError::Overtaken)), "{unmoved:?}");
    }
    assert_eq!(early.log(writer(3)).unwrap().len(), 1);
    let now = early.source("/t/a.jsonl").unwrap().unwrap();
    assert_eq!(now.position, to(1));
    append(&mut ingest(), 2).unwrap();
}

#[test]
fn a_store_counts_its_purges_and_refuses_a_count_it_cannot_read() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["a", "b"]);
    assert_eq!(purges(&store.conn).unwrap(), 0);
    store.purge(writer(2), &[], &[range(1, 1)]).unwrap();
    store.purge(writer(2), &[], &[range(2, 2)]).unwrap();
    assert_eq!(purges(&store.conn).unwrap(), 2);
    store
        .conn
        .execute("UPDATE meta SET value = 'x' WHERE key = 'purges'", [])
        .unwrap();

    let refused = store.refusing_after_a_purge().unwrap_err();

    assert!(
        matches!(&refused, StoreError::Corrupt { what, .. } if what.contains("count of purges")),
        "{refused}"
    );
    assert!(!refused.moved());
    assert!(StoreError::Overtaken.moved());
    assert!(StoreError::PositionMoved { source: 1 }.moved());
}
