//! The tests of the segments a backup restore refuses of a copy (REC-21):
//! those of a home that was set back to an earlier state since.

use key::signing::SeatKey;
use record::event::EventKind;
use record::id::WriterId;

use super::*;
use crate::tests::{owner_only_dirs, recorded};

/// Copies the directory `from` to `to`, readable by its owner alone.
fn copied(from: &Path, to: &Path) {
    owner_only_dirs(to);
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_dir() {
            copied(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

/// Backs up `p`'s home once `later` ran in it, and sets the home and its
/// transcript back to what they were before.
fn set_back(p: &Process, later: impl FnOnce(&Process)) -> PathBuf {
    let (home, earlier) = (p.parinn_home(), p.dir.path().join("earlier"));
    copied(&home, &earlier);
    later(p);
    let copy = backed_up(p, "later");
    fs::remove_dir_all(&home).unwrap();
    fs::rename(&earlier, &home).unwrap();
    p.transcript(LINES);

    copy
}

/// Ingests `text`, which goes on from what [`node`] ingested.
fn goes_on(p: &Process, text: &str) {
    let path = p.transcript(&format!("{LINES}{text}\n"));
    ran(p, &["ingest", "--path", &path]);
}

/// The content of each segment refusal event of `p`'s device seat.
fn refusals(p: &Process) -> Vec<Value> {
    let (store, node) = opened(p);
    let log = store.log(node.device_writer()).unwrap().into_iter();

    log.filter(|e| e.link.header.kind == EventKind::SegmentRefusal)
        .filter_map(|e| e.content)
        .collect()
}

/// The range of the newest segment, of `writer` or of the run's when none
/// is named, that the store in `dir` holds.
fn newest(dir: &Path, writer: Option<WriterId>) -> String {
    let store = Store::open_read_only(&dir.join("store.db")).unwrap();
    let writer = writer.unwrap_or_else(|| store.ingested_runs().unwrap()[0].writer);
    let segment = store.segments(writer).unwrap().pop().unwrap();

    format!("{writer}:{}-{}", segment.first, segment.last)
}

/// Why a segment of one of this node's own writers is refused.
const CLAIMED: &str =
    "claims a writer of this node; this parinn cannot reinstate this node's own writers yet";

/// Why a segment with another event at a seq held here is refused, and
/// what recording that brings.
const SECOND_EVENT: &str = "second event at one seq; once it is refused, every later parinn verify \
                            reports the integrity status refused and exits 3";

/// The lines that name the segment at `range`, which a preview `would
/// refuse` and a confirmed backup restore `refuses`, for `why`, and say
/// where what it holds can be recalled.
fn lines(does: &str, range: &str, why: &str) -> String {
    format!(
        "\n{does} segment {range} and every later one of that writer: {why}\nto recall what a \
         refused segment holds, make this backup restore in a new home: PARINN_HOME names its \
         directory\n"
    )
}

/// PRV-09, REC-21: this node's own later events are not taken back yet.
#[test]
fn a_segment_that_claims_a_writer_of_this_node_is_recorded_once_and_counted_each_time() {
    let p = node();
    let copy = set_back(&p, |p| goes_on(p, "four"));
    let before = events(&p.parinn_home());
    let claimed = newest(&copy, None);

    let (previewed, preview, _) = from(&p, &copy, &[]);
    assert!(refusals(&p).is_empty());
    let first = from(&p, &copy, &["--yes"]);
    let second = from(&p, &copy, &["--yes"]);

    assert_eq!(previewed, EXIT_OK);
    let would = lines("would refuse", &claimed, CLAIMED);
    assert!(preview.contains(&would), "{preview}");
    assert!(
        preview.contains("\nif this home was set back "),
        "{preview}"
    );
    assert!(
        preview
            .ends_with("\nthere is nothing to reinstate: --yes would only record the refusals\n"),
        "{preview}"
    );
    assert_eq!((first.0, first.2.as_str()), (EXIT_INTEGRITY, ""));
    let does = lines("refuses", &claimed, CLAIMED);
    assert!(first.1.contains(&does), "{}", first.1);
    assert!(
        first.1.ends_with(
            "\nrecorded the refusals; there is nothing to reinstate, so no principal act is \
             taken\n"
        ),
        "{}",
        first.1
    );
    assert_eq!(second, first);
    let recorded = refusals(&p);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0]["reason"], "claims a writer of this node");
    let detail = format!(
        "refused a segment that claims a writer of this node, and every later one of that \
         writer {claimed}"
    );
    assert_eq!(counted(&p, "segment_refused"), [detail.clone(), detail]);
    assert_eq!(started(&p).len(), 2);
    let held = events(&p.parinn_home());
    assert_eq!(held.len(), before.len() + 1);
    verifies(&p);
}

/// PEER-10: the first head this node saw stays, and verify reports the
/// second.
#[test]
fn a_second_event_at_one_seq_is_refused_and_verify_reports_it() {
    let p = node();
    let copy = set_back(&p, |p| goes_on(p, "four"));
    goes_on(&p, "another");
    let before = events(&p.parinn_home());
    let refused = newest(&copy, None);

    let (code, out, err) = from(&p, &copy, &["--yes"]);
    let (_, as_json, _) = from(&p, &copy, &["--yes", "--json"]);

    assert_eq!((code, err.as_str()), (EXIT_INTEGRITY, ""));
    let refuses = lines("refuses", &refused, SECOND_EVENT);
    assert!(out.contains(&refuses), "{out}");
    let (plan, outcome) = as_json.split_once('\n').unwrap();
    let segment = &object(plan)["first_refused_segments"][0];
    assert_eq!(segment["reason"], "second event at one seq");
    assert_eq!(
        object(outcome),
        json!({"backup": copy.to_str().unwrap(), "made": false, "act": null,
               "arrival_events": []})
    );
    assert_eq!(refusals(&p).len(), 1);
    assert_eq!(counted(&p, "fork_conflict").len(), 2);
    assert!(counted(&p, "segment_refused").is_empty());
    let held = events(&p.parinn_home());
    assert!(before.iter().all(|event| held.contains(event)));
    assert_eq!(held.len(), before.len() + 1);
    let (code, out, _) = p.invoke(&["verify", "--json"], &DEV);
    assert_eq!(code, EXIT_INTEGRITY);
    assert_eq!(object(&out)["integrity"], "refused");
}

/// REC-21, PEER-10: the refusal is recorded in this node's device seat, at
/// a seq where the copy holds a later event of that seat. A preview warns
/// before the second backup restore records that two events stand there.
#[test]
fn a_recorded_refusal_makes_the_later_events_of_the_device_seat_second_events() {
    let p = node();
    let copy = set_back(&p, |p| {
        ran(p, &["pin", "add", "Pinned later."]);
    });
    let refused = newest(&copy, Some(opened(&p).1.device_writer()));

    let (code, out, _) = from(&p, &copy, &["--yes"]);
    let (previewed, preview, err) = from(&p, &copy, &[]);

    assert_eq!(code, EXIT_INTEGRITY);
    let first = lines("refuses", &refused, CLAIMED);
    assert!(out.contains(&first), "{out}");
    assert_eq!((previewed, err.as_str()), (EXIT_OK, ""));
    let second = lines("would refuse", &refused, SECOND_EVENT);
    assert!(preview.contains(&second), "{preview}");
    verifies(&p);
}

/// The copy of a node that made a backup restore holds another node's
/// events, which come in though its own are refused.
#[test]
fn what_is_not_refused_is_reinstated_beside_a_refused_segment() {
    let (_other, theirs) = other();
    let p = node();
    let copy = set_back(&p, |p| {
        assert_eq!(from(p, &theirs, &["--yes"]).0, EXIT_OK);
    });

    let (code, out, err) = from(&p, &copy, &["--yes"]);

    assert_eq!((code, err.as_str()), (EXIT_INTEGRITY, ""));
    assert!(out.contains("\nrefuses segment "), "{out}");
    assert!(
        out.contains("\nmade the backup restore, principal act "),
        "{out}"
    );
    let held = events(&p.parinn_home());
    assert!(events(&theirs).iter().all(|event| held.contains(event)));
    assert_eq!(refusals(&p).len(), 1);
    assert_eq!(recorded(&p).pop().unwrap()["act"], "backup_restore");
    verifies(&p);
}

/// A node set back to before it reinstated another node's copy, on a
/// clock that starts at `now` and moves on at each read, and its copy.
fn both(now: u64) -> (Process, PathBuf) {
    let (_other, theirs) = other();
    let mut p = node();
    let copy = set_back(&p, |p| {
        assert_eq!(from(p, &theirs, &["--yes"]).0, EXIT_OK);
    });
    (p.now, p.clock_step) = (now, 1);

    (p, copy)
}

/// REC-21, I6: what else fails is said, and hides no refusal from the exit
/// code: neither the outcome, nor the note of the act, nor the start.
#[test]
fn a_refused_segment_keeps_its_exit_code_whatever_cannot_be_written() {
    let (p, copy) = both(crate::tests::NOW);
    let (code, err) = unwritten(&p, &copy, 1, &["--yes"]);
    assert_eq!(code, EXIT_INTEGRITY);
    assert_eq!(err, "parinn: write the output: closed\n");

    let (timed, copy) = both(0);
    let held = audited(&timed).len();
    from(&timed, &copy, &["--yes"]);
    let taken = audited(&timed)[held..].to_vec();
    assert_eq!(taken.len(), 3, "the start, the refusal and the act");
    for (entries, said) in [
        (2, "the audit log took no note of it: "),
        (0, "the audit log took no entry for the backup restore"),
    ] {
        let (p, copy) = both(record::canonical::MAX_SAFE + 1 - taken[entries].time);
        let held = audited(&p).len();

        let (code, _, err) = from(&p, &copy, &["--yes"]);

        assert!(err.contains(said), "{err}");
        assert_eq!((code, audited(&p).len()), (EXIT_INTEGRITY, held + entries));
    }
}

/// PRV-16: the certificate record of a seat of the copy stands in the
/// refused segment of its node's device seat, and the seat counts only with
/// it. The seat holds no event, which would cite one of that segment.
#[test]
fn a_home_that_would_not_pass_verify_with_the_copy_in_it_keeps_only_the_refusal() {
    let theirs = node();
    let later = set_back(&theirs, |p| {
        ran(p, &["pin", "add", "Pinned later."]);
    });
    let (mut store, their_node) = opened(&theirs);
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    their_node
        .certify_run_seat(&mut store, &seat, &mut OsEntropy)
        .unwrap();
    drop(store);
    let copy = backed_up(&theirs, "copy");
    let p = Process::new();
    assert_eq!(from(&p, &later, &["--yes"]).0, EXIT_OK);
    ran(&p, &["risk-acceptance", "record"]);
    let before = events(&p.parinn_home());

    let (code, _, err) = from(&p, &copy, &["--yes"]);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    let said = "parinn backup restore: this home would not pass verify with the events of the \
                copy in it, so nothing is reinstated: ";
    assert!(err.starts_with(said), "{err}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the home would not pass verify with the events of the copy in it"]
    );
    let held = events(&p.parinn_home());
    assert!(before.iter().all(|event| held.contains(event)));
    assert_eq!((held.len(), refusals(&p).len()), (before.len() + 1, 1));
}

/// REC-21, I6: a backup restore refused whole counts what it refuses of
/// single segments too and records none of it, so verify still passes.
#[test]
fn a_whole_refusal_names_and_counts_each_refused_segment_and_records_none() {
    let quarantined: fn(&Process) = |p| {
        goes_on(p, "four");
        ran(p, &["quarantine", "add", "--run", "r-1"]);
    };
    let p = node();
    let copy = set_back(&p, quarantined);
    goes_on(&p, "another");
    let device = newest(&copy, Some(opened(&p).1.device_writer()));
    let run = newest(&copy, None);
    let before = events(&p.parinn_home());

    let (code, out, err) = from(&p, &copy, &["--yes"]);

    assert_eq!((code, out.as_str()), (EXIT_INTEGRITY, ""), "{err}");
    let said = |range: &str, why: &str| {
        format!("\n  segment {range} and every later one of that writer: {why}\n")
    };
    assert!(
        err.contains("\n  the copy holds a quarantine in force"),
        "{err}"
    );
    let claimed = "claims a writer of this node";
    assert!(err.contains(&said(&device, claimed)), "{err}");
    let second = "second event at one seq";
    assert!(err.contains(&said(&run, second)), "{err}");
    assert_eq!(counted(&p, "backup_restore_failed").len(), 1);
    assert_eq!(
        counted(&p, "segment_refused"),
        [format!(
            "refused a segment that claims a writer of this node, and every later one of that \
             writer {device}"
        )]
    );
    let writer = run.split(':').next().unwrap();
    assert_eq!(
        counted(&p, "fork_conflict"),
        [format!(
            "refused a second event at one seq of writer {writer}:4-4"
        )]
    );
    assert_eq!(events(&p.parinn_home()), before);
    assert!(opened(&p).0.refused_forks().unwrap().is_empty());
    assert!(started(&p).is_empty());
    verifies(&p);
}

/// Restores a later copy of a node to its home, which `since` changed
/// after it was set back, on a clock that starts at `now` and moves on at
/// each read; how many entries the audit log held before.
fn ticking(now: u64, since: fn(&Process)) -> (Process, usize, (u8, String, String)) {
    let mut p = node();
    let copy = set_back(&p, |p| goes_on(p, "four"));
    since(&p);
    (p.now, p.clock_step) = (now, 1);
    let held = audited(&p).len();
    let ran = from(&p, &copy, &["--yes"]);

    (p, held, ran)
}

/// I6: the refusal stands, and its missing entry is said. The audit log
/// takes no entry of a time past the integers its encoding takes, so the
/// clock lets it take the start of the backup restore and nothing more.
#[test]
fn a_refusal_the_audit_log_does_not_take_is_said() {
    let claimed: fn(&Process) = |_| ();
    let second_event: fn(&Process) = |p| goes_on(p, "another");
    let no_entry = "audit the refusal: the audit log took no entry for 1 of the second events";
    for (since, said) in [(claimed, "audit the refusal: "), (second_event, no_entry)] {
        let (timed, held, _) = ticking(0, since);
        let first = audited(&timed)[held].time;

        let (p, held, (code, _, err)) = ticking(record::canonical::MAX_SAFE - first, since);

        assert_eq!(code, EXIT_INTEGRITY, "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
        let line = format!("parinn backup restore: {said}");
        assert!(err.starts_with(&line), "{err}");
        assert_eq!((audited(&p).len(), refusals(&p).len()), (held + 1, 1));
    }
}
