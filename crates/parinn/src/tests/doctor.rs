//! `parinn doctor` on the counters (OPS-03) and on principal acts still
//! owed their audit entry (OPS-07).

use super::*;

#[test]
fn doctor_fails_while_a_counter_rose_since_the_last_acknowledgement() {
    let mut p = Process::new();
    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_OK,
            format!(
                "no home at {} yet: nothing to diagnose\n",
                p.parinn_home().display()
            ),
            String::new()
        )
    );
    p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_OK,
            "no counter rose since the counters were last acknowledged\n".into(),
            String::new()
        )
    );
    p.lines = vec!["not json".to_owned()];
    p.invoke(&["hook", "UserPromptSubmit"], &DEV);
    p.invoke(&["hook", "UserPromptSubmit"], &DEV);

    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_FAILURE,
            "counter hook_rejected rose by 2 since the counters were last acknowledged\n".into(),
            String::new()
        )
    );
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        "{\"acts_owed_audit_entry\":[],\"commands\":[],\"recovery_key\":\"kept\",\"risen\":{\"hook_rejected\":2}}\n"
    );

    p.invoke(&["counter", "ack"], &DEV);
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert_eq!(
        (code, out.as_str()),
        (
            EXIT_OK,
            "{\"acts_owed_audit_entry\":[],\"commands\":[],\"recovery_key\":\"kept\",\"risen\":{}}\n"
        )
    );
}

/// The address of the act each line of `err` says the audit log took no
/// note of.
pub(crate) fn named(err: &str) -> Vec<String> {
    err.lines()
        .filter_map(|line| {
            line.split_once("the act is recorded at ")?
                .1
                .split_once(',')
        })
        .map(|(address, _)| address.to_owned())
        .collect()
}

#[test]
fn doctor_names_each_act_owed_its_audit_entry_until_the_next_act_writes_it() {
    let p = Process::new();
    assert_eq!(p.invoke(&["pin", "add", "Run the tests"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK, "a noted act");
    break_the_audit_log(&p);
    let first = named(&p.invoke(&["pin", "add", "Ask first"], &DEV).2);
    let second = named(&p.invoke(&["pin", "add", "Never push"], &DEV).2);
    mend_the_audit_log(&p);
    let entries = audited(&p).len();

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        "no counter rose since the counters were last acknowledged\n"
    );
    assert_eq!(
        err,
        format!(
            "parinn doctor: 2 principal acts are still owed their audit entry, which the next \
             command that takes an act, `parinn ingest` or `parinn rebuild` writes: {}, {}\n",
            first[0], second[0]
        )
    );
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    let shown: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(shown["acts_owed_audit_entry"], json!([first[0], second[0]]));
    assert_eq!(audited(&p).len(), entries, "doctor writes nothing");

    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK);
    let acts: Vec<String> = audited(&p)
        .iter()
        .filter_map(|e| e.act.map(|act| act.to_string()))
        .collect();
    assert_eq!(acts.len(), 4, "one entry for each act: {acts:?}");
    assert_eq!(acts[1..3], [first[0].clone(), second[0].clone()]);
}

#[test]
fn doctor_fails_on_an_owed_entry_whose_act_it_cannot_read() {
    let p = Process::new();
    p.invoke(&["pin", "add", "Run the tests"], &DEV);
    break_the_audit_log(&p);
    p.invoke(&["pin", "add", "Ask first"], &DEV);
    mend_the_audit_log(&p);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute("UPDATE audit_outbox SET act = 'nowhere'", [])
        .unwrap();

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("act of an owed audit entry"), "{err}");
}
