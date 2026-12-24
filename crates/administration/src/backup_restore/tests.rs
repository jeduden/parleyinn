use std::fs;
use std::path::{Path, PathBuf};

use key::key_store::FileKeyStore;
use key::random::OsEntropy;
use key::signing::SeatKey;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::json;
use store::{NewEvent, Reinstate, StoreError, StoredSeat};
use testkit::TempDir;

use super::*;
use crate::act::{Act, event, record};
use crate::home::Home;
use crate::node_identity::IdentitySource;
use crate::purge::{self, Reason, Scope, Selected};

/// A node in a home of its own, with an ingest seat holding three lines.
pub(super) struct Fixture {
    dir: TempDir,
    home: Home,
    pub(super) store: Store,
    pub(super) node: Node,
    pub(super) ingest: StoredSeat,
}

/// A copy of a node's store, as `parinn backup create` writes it.
pub(super) struct Copy {
    _dir: TempDir,
    path: PathBuf,
    pub(super) store: Store,
}

/// The home in `dir`, on the machine `machine`.
fn home(dir: &TempDir, machine: &str) -> Home {
    let identity = dir.path().join("machine-id");
    fs::write(&identity, machine).unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![identity]));
    home.create().unwrap();
    home
}

/// The node that `home` and `store` start.
fn started(home: &Home, store: &mut Store) -> Node {
    let keys = FileKeyStore::new(home.keys());

    Node::open_in(home, &keys, store, &mut OsEntropy).unwrap()
}

/// A transcript line holding `text`, of web provenance.
fn line(text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": text}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: Some("2026-03-04T05:06:07Z".to_owned()),
    }
}

/// A node started in a home of its own on the machine `machine`.
pub(super) fn fixture(machine: &str) -> Fixture {
    let dir = TempDir::new().unwrap();
    let home = home(&dir, machine);
    let mut store = Store::open(&home.store()).unwrap();
    let node = started(&home, &mut store);
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let lines = [1, 2, 3].map(|n| line(&format!("{machine} line {n}")));
    store.append(ingest.writer, &lines).unwrap();

    Fixture {
        dir,
        home,
        store,
        node,
        ingest,
    }
}

impl Fixture {
    /// A copy of the store as it stands.
    pub(super) fn copy(&self) -> Copy {
        let dir = TempDir::new().unwrap();
        self.store
            .copy_to(dir.path(), || Ok::<_, StoreError>(()))
            .unwrap();
        let path = dir.path().join("store.db");

        Copy {
            store: Store::open_read_only(&path).unwrap(),
            path,
            _dir: dir,
        }
    }

    /// The node in a second home, its keys and store as they stand. On
    /// the machine it was on it is the same node, rolled back once the
    /// first goes on; on another it is a clone, which starts under new
    /// keys.
    pub(super) fn twin(&self, machine: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let home = home(&dir, machine);
        for key in fs::read_dir(self.home.keys()).unwrap() {
            let key = key.unwrap();
            fs::copy(key.path(), home.keys().join(key.file_name())).unwrap();
        }
        fs::copy(self.home.node_identity(), home.node_identity()).unwrap();
        self.store
            .copy_to(home.root(), || Ok::<_, StoreError>(()))
            .unwrap();
        let mut store = Store::open(&home.store()).unwrap();
        let node = started(&home, &mut store);

        Self {
            dir,
            home,
            store,
            node,
            ingest: self.ingest.clone(),
        }
    }

    /// Appends a line holding `text` to the ingest seat's log.
    pub(super) fn append(&mut self, text: &str) {
        self.write(self.ingest.writer, text);
    }

    /// Appends a line holding `text` to the log of `writer`.
    pub(super) fn write(&mut self, writer: WriterId, text: &str) {
        self.store.append(writer, &[line(text)]).unwrap();
    }

    /// Certifies a second ingest seat, which holds no event.
    pub(super) fn ingest_seat(&mut self) -> StoredSeat {
        self.node
            .certify_ingest_seat(&self.home, &mut self.store, &mut OsEntropy)
            .unwrap()
    }

    /// Certifies a run seat for the seat key whose seed is `seed`.
    pub(super) fn run_seat(&mut self, seed: u64) -> StoredSeat {
        let key = SeatKey::from_seed(&format!("ed25519:{seed:064x}")).unwrap();

        self.node
            .certify_run_seat(&mut self.store, &key, &mut OsEntropy)
            .unwrap()
    }

    /// Takes the principal act `act` here.
    pub(super) fn act(&mut self, act: &Act) -> Address {
        record(&mut self.store, &self.node, act, &mut OsEntropy).unwrap()
    }

    /// Purges what `scope` holds here, as `parinn purge` does; gives back
    /// the act's address.
    pub(super) fn purge(&mut self, scope: &Scope) -> Address {
        let Selected::Ready(selection) = purge::select(&self.store, scope).unwrap() else {
            panic!("nothing to purge");
        };

        self.purge_plans(&selection.plans, Some(scope.describe()))
    }

    /// Purges the events of `range` here, as `parinn purge --range` does.
    pub(super) fn purge_range(&mut self, range: Reinstate) -> Address {
        let Reinstate {
            writer,
            first,
            last,
        } = range;
        let planned = purge::plan(&self.store, writer, first, last, &Reason::Purged).unwrap();
        let purge::Planned::Ready(plan) = planned else {
            panic!("refused: {planned:?}");
        };

        self.purge_plans(&[*plan], None)
    }

    fn purge_plans(&mut self, plans: &[purge::Plan], scope: Option<String>) -> Address {
        let ranges = plans
            .iter()
            .map(|p| format!("{}:{}-{}", p.erase.writer, p.erase.first, p.erase.last))
            .collect();
        let act = Act::Purge {
            ranges,
            scope,
            reason: None,
        };
        let act = event(&act, &mut OsEntropy).unwrap();
        let done = purge::carry_out(
            &mut self.store,
            &self.node,
            plans,
            Some(act),
            &mut OsEntropy,
        );

        done.unwrap().act.unwrap()
    }

    /// Starts the node again on the machine `machine`: another than the
    /// one it was on changes its node identity.
    pub(super) fn moves_to(&mut self, machine: &str) {
        fs::write(self.dir.path().join("machine-id"), machine).unwrap();
        self.node = started(&self.home, &mut self.store);
    }

    /// What a backup restore of `copy` would do here.
    pub(super) fn plan(&self, copy: &Copy) -> Planned {
        plan(&self.store, &self.node, &copy.store).unwrap()
    }

    /// Reinstates what this node lacks of `copy`.
    pub(super) fn reinstate(&mut self, copy: &Copy) {
        let plan = ready(self.plan(copy));
        let device = self.node.device_writer();
        let fine = |_: &Store| Ok::<_, StoreError>(());
        self.store
            .reinstate(&copy.store, &plan.reinstated, device, &[], fine)
            .unwrap();
    }
}

impl Copy {
    /// The copy with `statement` run in it behind parinn's back.
    pub(super) fn changed(self, statement: &str) -> Self {
        sql(&self.path, statement);

        self
    }
}

/// Runs `statement` in the store at `path` behind parinn's back.
fn sql(path: &Path, statement: &str) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(statement).unwrap();
}

/// The events `first` to `last` of `writer`.
pub(super) fn range(writer: WriterId, first: u64, last: u64) -> Reinstate {
    Reinstate {
        writer,
        first: Seq::new(first).unwrap(),
        last: Seq::new(last).unwrap(),
    }
}

pub(super) fn ready(planned: Planned) -> Plan {
    match planned {
        Planned::Ready(plan) => *plan,
        Planned::Refused(why) => panic!("refused: {why:?}"),
    }
}

pub(super) fn refused(planned: Planned) -> Vec<Refusal> {
    match planned {
        Planned::Ready(plan) => panic!("ready: {plan:?}"),
        Planned::Refused(why) => why,
    }
}

#[test]
fn a_copy_checks_against_the_key_of_the_node_it_was_taken_of() {
    let b = fixture("b");

    let report = verify_copy(&b.copy().store).unwrap();

    assert_eq!((report.writers, report.events), (2, 7));
}

#[test]
fn a_broken_copy_is_refused_at_its_first_failure() {
    let b = fixture("b");
    let copy = b.copy().changed(&format!(
        "UPDATE events SET content = '{{\"text\":\"other\"}}' WHERE seq = 2 AND writer = '{}'",
        b.ingest.writer
    ));

    let e = verify_copy(&copy.store).unwrap_err();

    assert_eq!(e.class(), "content", "{e}");
}

#[test]
fn a_copy_with_a_schema_object_parinn_does_not_ship_is_refused_before_it_is_read() {
    let b = fixture("b");
    let copy = b.copy().changed(
        "CREATE TRIGGER planted AFTER INSERT ON seats BEGIN DELETE FROM events; END;
         UPDATE events SET content = '{}' WHERE seq = 2",
    );

    let e = verify_copy(&copy.store).unwrap_err();

    assert!(
        matches!(&e, VerifyError::Unshipped { objects } if objects == &["main.planted"]),
        "{e}"
    );
}

#[test]
fn a_copy_whose_device_seat_holds_no_inception_is_refused() {
    let dir = TempDir::new().unwrap();
    let empty = Store::open(&dir.path().join("store.db")).unwrap();

    let e = verify_copy(&empty).unwrap_err();

    assert!(matches!(e, VerifyError::Genesis(_)), "{e}");
    assert_eq!(
        e.to_string(),
        "no device seat of the copy holds the inception of the device key that certified it"
    );
}
