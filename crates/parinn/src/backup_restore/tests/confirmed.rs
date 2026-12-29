//! The tests of a confirmed backup restore: what it reinstates and records,
//! and what it leaves as it was when it cannot.

use audit::entry::PRINCIPAL_ACT;
use record::event::EventKind;

use super::*;
use crate::tests::{owner_only_dirs, recorded};

/// The addresses of the next `n` events of `p`'s device seat.
fn next(p: &Process, n: u64) -> Vec<String> {
    let (store, node) = opened(p);
    let writer = node.device_writer();
    let held = store.log(writer).unwrap().len() as u64;

    (1..=n).map(|i| format!("{writer}:{}", held + i)).collect()
}

/// ADM-06, PRV-13: every event stands here as the copy holds it.
#[test]
fn a_confirmed_backup_restore_reinstates_every_event_and_says_what_it_recorded() {
    let (other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let (before, log) = (events(&p.parinn_home()), audited(&p).len());
    let recorded_at = next(&p, 3);

    let (code, out, err) = from(&p, &copy, &["--yes"]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let lines: Vec<&str> = out.lines().collect();
    assert!(
        lines[0].starts_with(&format!(
            "a backup restore from {} reinstates {} events of 2 writers, ",
            copy.display(),
            events(&copy).len()
        )),
        "{out}"
    );
    let room = opened(&other).1.personal_room();
    assert_eq!(
        lines[lines.len() - 2..],
        [
            format!(
                "made the backup restore, principal act {}, arrival events {}, {}",
                recorded_at[0], recorded_at[1], recorded_at[2]
            ),
            format!(
                "to recall what it reinstated, name the room it lies in, as in parinn event search WORDS \
                 --room ID: {room}"
            ),
        ]
    );
    assert!(!out.contains("pass --yes"), "{out}");
    let held = events(&p.parinn_home());
    assert_eq!(held.len(), before.len() + events(&copy).len() + 3);
    for event in before.iter().chain(&events(&copy)) {
        assert!(held.contains(event), "{event:?}");
    }
    let act = recorded(&p).pop().unwrap();
    assert_eq!(act["act"], "backup_restore");
    assert_eq!(act["ranges"].as_array().unwrap().len(), 2);
    let noted: Vec<_> = audited(&p)[log..]
        .iter()
        .map(|e| (e.kind.clone(), e.operation.clone(), e.detail.clone()))
        .collect();
    let copied = format!("backup restore started from {}", copy.display());
    let entry = |kind: &str, detail: &str| (kind.to_owned(), OP.to_owned(), detail.to_owned());
    assert_eq!(
        noted,
        [
            entry(BACKUP, &copied),
            entry(PRINCIPAL_ACT, "backup restore made")
        ]
    );
    let named = audited(&p).pop().unwrap().act.map(|act| act.to_string());
    assert_eq!(named.as_deref(), Some(recorded_at[0].as_str()));
    assert_eq!(opened(&p).0.owed().unwrap(), []);
    assert_eq!(started(&p), [copy.to_str().unwrap()]);
    verifies(&p);
}

/// ADM-06: the pins that will not restore are named before the act, in
/// JSON as in text.
#[test]
fn a_made_one_as_json_says_its_plan_and_then_its_act_and_a_second_brings_nothing() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let recorded_at = next(&p, 3);
    let (_, preview, _) = from(&p, &copy, &["--json"]);

    let (code, out, err) = from(&p, &copy, &["--json", "--yes"]);
    ran(&p, &["risk-acceptance", "record"]);
    let log = audited(&p);
    let (again, second, _) = from(&p, &copy, &["--json", "--yes"]);

    assert_eq!((code, again, err.as_str()), (EXIT_OK, EXIT_OK, ""));
    let (plan, outcome) = out.split_once('\n').unwrap();
    assert_eq!(format!("{plan}\n"), preview);
    assert_eq!(
        object(outcome),
        json!({"backup": copy.to_str().unwrap(), "made": true, "act": recorded_at[0],
               "arrival_events": recorded_at[1..]})
    );
    let second = object(&second);
    assert_eq!(second["reinstates"]["events"], 0);
    assert_eq!(second["already_held"], events(&copy).len());
    assert_eq!(audited(&p), log);
}

/// OWN-22: each run held here leaves every residual risk open, so a node
/// with no run of its own waits for a risk acceptance once the copy
/// brought one.
#[test]
fn a_run_it_reinstates_leaves_the_residual_risks_open_here() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "No run is held here."]);

    assert_eq!(from(&p, &copy, &["--yes"]).0, EXIT_OK);

    let (code, _, err) = p.invoke(&["pin", "add", "Another node's run is."], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("residual risks are open"), "{err}");
    ran(&p, &["risk-acceptance", "record"]);
    ran(&p, &["pin", "add", "And its risks are accepted."]);
}

/// ADM-06: a backup event the copy holds comes in as any event does.
#[test]
fn a_backup_event_of_the_copy_is_reinstated_as_a_received_event() {
    let (other, _) = other();
    let copy = backed_up(&other, "second");
    let p = Process::new();

    let (code, _, err) = from(&p, &copy, &["--yes"]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let theirs = opened(&other).1.device_writer();
    let log = opened(&p).0.log(theirs).unwrap();
    assert_eq!(log.last().unwrap().link.header.kind, EventKind::Backup);
    verifies(&p);
}

/// REC-09: what a payload is follows this node's settings.
#[test]
fn a_reinstated_event_goes_where_the_payload_threshold_here_says() {
    let from_home = Process::new();
    ran(&from_home, &["pin", "add", &"long ".repeat(100)]);
    let copy = backed_up(&from_home, "copy");
    let p = Process::new();
    p.configure("payload.threshold_bytes = 300\n");

    let (code, _, err) = from(&p, &copy, &["--yes"]);

    assert_eq!(code, EXIT_OK, "{err}");
    let payloads = |dir: &Path| fs::read_dir(dir.join("payloads")).map_or(0, Iterator::count);
    assert_eq!(payloads(&copy), 0);
    assert!(payloads(&p.parinn_home()) > 0);
    verifies(&p);
}

/// Has `p`'s audit log take no entry: a directory stands where it writes
/// next.
fn block_audit(p: &Process) {
    let blocked = p.parinn_home().join("audit/audit-000001.jsonl");
    let _ = fs::remove_dir_all(p.parinn_home().join("audit"));
    owner_only_dirs(&blocked);
}

/// SEC-31: a purge would not list the copy, so nothing of it comes in.
#[test]
fn nothing_is_reinstated_when_the_audit_log_takes_no_entry_for_the_copy() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let before = events(&p.parinn_home());
    block_audit(&p);

    let (code, _, err) = from(&p, &copy, &["--yes"]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("took no entry for the backup restore, so nothing is reinstated"),
        "{err}"
    );
    assert!(err.contains("audit the failure: "), "{err}");
    assert_eq!(events(&p.parinn_home()), before);
}

/// The audit log takes no entry of a time past the integers its encoding
/// takes, so a clock that passes them between the two entries has it take
/// the first and not the second. The next command that writes what acts
/// owe writes the second, once (OPS-07).
#[test]
fn a_made_one_the_audit_log_took_no_note_of_is_said_to_be_made() {
    let (_other, copy) = other();
    let ticking = |now: u64| {
        let mut p = Process::new();
        (p.now, p.clock_step) = (now, 1);
        let ran = from(&p, &copy, &["--yes"]);
        (p, ran)
    };
    let (timed, _) = ticking(0);
    let first = audited(&timed)[0].time;
    let last = record::canonical::MAX_SAFE;

    let (mut p, (code, out, err)) = ticking(last - first);

    assert_eq!(code, EXIT_FAILURE, "{out}");
    let (store, node) = opened(&p);
    let mut log = store.log(node.device_writer()).unwrap();
    log.retain(|e| e.link.header.kind == EventKind::PrincipalAct);
    let act = log[0].link.header.address;
    let said = format!(
        "parinn backup restore: the act is recorded at {act}, but the audit log took no note of \
         it: "
    );
    assert!(err.starts_with(&said), "{err}");
    let made = format!("\nmade the backup restore, principal act {act}");
    assert!(out.contains(&made), "{out}");
    assert_eq!(recorded(&p).pop().unwrap()["act"], "backup_restore");
    assert_eq!(audited(&p).len(), 1);
    let held = events(&p.parinn_home());
    assert!(events(&copy).iter().all(|event| held.contains(event)));

    let (code, _, err) = p.invoke(&["doctor"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(&act.to_string()), "{err}");
    (p.now, p.clock_step) = (crate::tests::NOW, 0);
    ran(&p, &["rebuild"]);
    ran(&p, &["rebuild"]);
    let log = audited(&p);
    let acts: Vec<_> = log.iter().filter(|e| e.kind == PRINCIPAL_ACT).collect();
    assert_eq!(acts.len(), 1);
    assert_eq!(
        (acts[0].act, acts[0].detail.as_str()),
        (Some(act), "backup restore made")
    );
}

/// The copy is not blamed for what is wrong with the home.
#[test]
fn a_home_that_does_not_pass_verify_as_it_is_is_left_as_it_was() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let changed = "UPDATE events SET content = '{}' WHERE content LIKE '%Kept here.%'";
    alter(&p.parinn_home(), changed);
    let before = events(&p.parinn_home());

    let (code, _, err) = from(&p, &copy, &["--yes"]);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    let said = "parinn backup restore: this home does not pass verify as it is, so nothing is \
                reinstated in it: ";
    assert!(err.starts_with(said), "{err}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the home does not pass verify as it is"]
    );
    assert_eq!(events(&p.parinn_home()), before);
}

/// A stdout that has another process of the home do `meanwhile` once the
/// first text was flushed through it.
struct Meanwhile<F: FnOnce()> {
    meanwhile: Option<F>,
}

impl<F: FnOnce()> Write for Meanwhile<F> {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(meanwhile) = self.meanwhile.take() {
            meanwhile();
        }

        Ok(())
    }
}

/// OWN-22: a run may leave a risk open, and a person may withdraw the risk
/// acceptance, while the copy is checked.
#[test]
fn a_risk_that_opens_while_the_copy_is_checked_refuses_it() {
    let (_other, copy) = other();
    let withdraws: fn(&Process) = |p| {
        ran(p, &["risk-acceptance", "withdraw"]);
    };
    let ingests: fn(&Process) = |p| {
        ran(p, &["ingest", "--path", &p.transcript("mine\n")]);
    };
    for (p, meanwhile) in [(node(), withdraws), (Process::new(), ingests)] {
        let args = ["backup", "restore", copy.to_str().unwrap(), "--yes"];
        let args = args.into_iter().map(str::to_owned);
        let (mut before, mut err) = (Vec::new(), Vec::new());
        let mut out = Meanwhile {
            meanwhile: Some(|| {
                meanwhile(&p);
                before = events(&p.parinn_home());
            }),
        };

        let code = p.with_context(&DEV, |ctx| crate::run(args, ctx, &mut out, &mut err));

        let err = String::from_utf8(err).unwrap();
        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(err.contains("residual risks are open"), "{err}");
        assert_eq!(counted(&p, "principal_act_refused").len(), 1);
        assert_eq!(events(&p.parinn_home()), before);
        assert!(started(&p).is_empty());
    }
}

/// The principal has to be able to read what a backup restore does before
/// any of it is done.
#[test]
fn a_confirmed_one_whose_plan_cannot_be_written_records_nothing() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let before = events(&p.parinn_home());
    let confirmed: [&[&str]; 2] = [&["--yes"], &["--yes", "--json"]];

    for more in confirmed {
        let (code, err) = unwritten(&p, &copy, 0, more);

        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains("so nothing is reinstated"), "{err}");
        assert_eq!(events(&p.parinn_home()), before);
        assert!(started(&p).is_empty());
    }
}

#[test]
fn a_made_one_whose_outcome_cannot_be_written_stays_made_and_fails() {
    let (_other, copy) = other();
    let confirmed: [&[&str]; 2] = [&["--yes"], &["--yes", "--json"]];

    for more in confirmed {
        let p = Process::new();
        let (code, err) = unwritten(&p, &copy, 1, more);

        assert_eq!(code, EXIT_FAILURE);
        assert_eq!(err, "parinn: write the output: closed\n");
        assert_eq!(recorded(&p).pop().unwrap()["act"], "backup_restore");
    }
}
