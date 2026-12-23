//! What `Recorded` reads after a node identity change (REC-24, REC-29).

use super::*;

#[test]
fn a_replaced_key_s_device_seat_is_read_after_a_node_identity_change() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    hold(&p, "t", "/w/app", &both());
    let lines: String = testkit::transcript::pair(1, "ok")
        .unwrap()
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = p.transcript(&lines);
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let run = store.ingested_runs().unwrap()[0].writer;
    drop(store);
    std::fs::write(&id, "second").unwrap();
    let (code, _, err) = p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let calls = BTreeMap::from([(run, vec![call("c", 1, Some(2))])]);

    let got = Recorded::read(&store, &key, calls, Lines::default()).unwrap();

    assert_eq!(
        got.matches,
        BTreeMap::from([((run, "c".to_owned()), both())])
    );
}
