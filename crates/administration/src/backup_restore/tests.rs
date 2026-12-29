use std::fs;
use std::path::{Path, PathBuf};

use key::key_store::FileKeyStore;
use key::random::OsEntropy;
use key::signing::SeatKey;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::json;
use store::{IngestedRun, NewEvent, Reinstate, StoreError, StoredSeat};
use testkit::TempDir;

use super::*;
use crate::act::{Act, Class, event, record, record_in};
use crate::home::Home;
use crate::join::{self, JoinedSeat};
use crate::node_identity::IdentitySource;
use crate::purge::{self, Reason, Scope, Selected};
use crate::quarantine::Selector;
use crate::refused_segment::SegmentRefusalReason;

/// Seeds of two seat keys whose writers share a search index slot, found
/// by trying seeds from 1 on.
pub(super) const ONE_SLOT: [u64; 2] = [188_811, 236_260];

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

    /// Says that the ingest seat's log is of the run `name`.
    pub(super) fn ingest_run(&mut self, name: &str) {
        self.record_run(&self.ingest.clone(), name);
    }

    /// Joins the run whose run seat is `run` to a room created here.
    pub(super) fn join_a_room(&mut self, run: &StoredSeat) -> JoinedSeat {
        let (home, node) = (&self.home, &self.node);
        let device = node
            .create_room(home, &mut self.store, "release", &mut OsEntropy)
            .unwrap();
        let ask = Act::JoinAsk {
            room: device.room,
            personal_room_seat: run.seat,
        };
        let ask = event(&ask, &mut OsEntropy).unwrap();
        let address = self.store.append(device.writer, &[ask]).unwrap()[0];
        let ask = join::ask_at(&self.store, node.this(), address).unwrap();
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, writer) = (&mut self.store, run.writer);

        join::record(store, node, &key, writer, &ask.unwrap(), &mut OsEntropy).unwrap()
    }

    /// Says that the log of `seat` is of the run `name`: a harness session,
    /// and the harness's agent id after a slash.
    pub(super) fn record_run(&mut self, seat: &StoredSeat, name: &str) {
        let (session, agent) = name.split_once('/').unzip();
        self.store
            .add_run(&IngestedRun {
                writer: seat.writer,
                path: format!("/t/{name}.jsonl"),
                harness_session: session.unwrap_or(name).to_owned(),
                agent_id: agent.map(str::to_owned),
            })
            .unwrap();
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
        record(&mut self.store, &self.node, act, &[], &mut OsEntropy).unwrap()
    }

    /// Pins `text` here, with the pin type `pin_type`.
    pub(super) fn pin(&mut self, pin_type: &str, text: &str) -> Address {
        self.act(&Act::PinAdd {
            room: self.node.personal_room().to_string(),
            pin_type: pin_type.to_owned(),
            priority: 1,
            text: text.to_owned(),
        })
    }

    /// Creates a room titled `title` here; gives back this node's device
    /// seat in it.
    pub(super) fn room(&mut self, title: &str) -> StoredSeat {
        self.node
            .create_room(&self.home, &mut self.store, title, &mut OsEntropy)
            .unwrap()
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
            Some(purge::Behind::Act(act, &|_, _| Vec::new())),
            &[],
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

    /// Runs `statement` in the store behind parinn's back.
    pub(super) fn sql(&self, statement: &str) {
        sql(&self.home.store(), statement);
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
            .reinstate(&copy.store, &plan.reinstated, device, &[], &[], fine)
            .unwrap();
    }
}

impl Copy {
    /// Runs `statement` in the copy behind parinn's back.
    pub(super) fn sql(&self, statement: &str) {
        sql(&self.path, statement);
    }

    /// The copy with `statement` run in it behind parinn's back.
    pub(super) fn changed(self, statement: &str) -> Self {
        self.sql(statement);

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
        Planned::Refused { causes, .. } => panic!("refused: {causes:?}"),
    }
}

pub(super) fn refused(planned: Planned) -> Vec<Refusal> {
    match planned {
        Planned::Ready(plan) => panic!("ready: {plan:?}"),
        Planned::Refused { causes, .. } => causes,
    }
}

#[test]
fn a_copy_checks_against_the_key_of_the_node_it_was_taken_of() {
    let (a, b) = (fixture("a"), fixture("b"));
    let copy = b.copy().store;

    let report = verify_copy(&copy).unwrap();
    let under_another = verify(&copy, &a.node.device().public()).unwrap_err();

    assert_eq!((report.writers, report.events), (2, 7));
    assert_eq!(
        under_another.to_string(),
        "no device seat of this node's device key holds its inception"
    );
}

#[test]
fn a_broken_copy_is_refused_at_its_first_failure() {
    let b = fixture("b");
    let copy = b.copy().changed(&format!(
        "UPDATE events SET content = '{{\"text\":\"other\"}}' WHERE seq > 1 AND writer = '{}'",
        b.ingest.writer
    ));

    let e = verify_copy(&copy.store).unwrap_err();

    assert_eq!(e.class(), "content", "{e}");
    let first = format!("/w/{}/2 does not open its commitment", b.ingest.writer);
    assert!(e.to_string().ends_with(&first), "{e}");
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

/// The address and the text of each pin that `plan` names.
fn named(plan: &Plan) -> Vec<(Address, &str)> {
    let pins = plan.pins_not_restoring.iter();

    pins.map(|p| (p.address(), p.0.text.as_str())).collect()
}

/// I2, SEC-06: whoever shows a pin of the copy says how to make its words
/// safe.
#[test]
fn a_pin_of_the_copy_gives_its_words_only_as_they_were_made_safe() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    let pin = b.pin("constraint", "never push");
    b.act(&Act::PinEdit {
        pin,
        text: "never push\u{1b}[2J".to_owned(),
    });

    let plan = ready(a.plan(&b.copy()));

    let [of_copy] = &plan.pins_not_restoring[..] else {
        panic!("{:?}", plan.pins_not_restoring);
    };
    assert_eq!(
        (of_copy.address(), of_copy.version(), of_copy.priority()),
        (pin, 2, 1)
    );
    let words = of_copy.words(|raw| raw.escape_default().to_string());
    assert_eq!(words, ["constraint", "never push\\u{1b}[2J"]);
}

#[test]
fn the_pins_of_another_node_that_qualify_are_named() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.pin("constraint", "a's own");
    let pin = b.pin("constraint", "never push");
    b.act(&Act::PinEdit {
        pin,
        text: "never push to main".to_owned(),
    });
    b.pin("fact", "a pin type that restores nowhere");
    let unpinned = b.pin("preference", "unpinned since");
    b.act(&Act::PinUnpin { pin: unpinned });
    let copy = b.copy();

    let first = ready(a.plan(&copy));

    assert_eq!(named(&first), [(pin, "never push to main")]);
    a.reinstate(&copy);
    let second = ready(a.plan(&copy));
    assert_eq!(named(&second), named(&first), "held here, and no pin here");
}

/// PIN-10: the pins of a created room restore to the runs that joined it on
/// the node that created it, and nowhere here.
#[test]
fn a_pin_of_a_room_the_copy_s_node_created_is_named_unless_it_restores_here() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    let personal = b.pin("constraint", "never push");
    let seat = b.room("release");
    let pin = Act::PinAdd {
        room: seat.room.to_string(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "of the created room".to_owned(),
    };
    let (store, node) = (&mut b.store, &b.node);
    let of_room = record_in(store, node, seat.writer, &pin, &[], &mut OsEntropy).unwrap();
    let copy = b.copy();

    let restore_nowhere = [(personal, "never push"), (of_room, "of the created room")];
    assert_eq!(named(&ready(a.plan(&copy))), restore_nowhere);
    assert_eq!(named(&ready(b.plan(&copy))), []);

    b.act(&Act::QuarantineAdd {
        selector: Selector::Room(seat.room),
        reason: "poisoned page".to_owned(),
        class: Class::Widening,
        seen: Vec::new(),
    });
    assert_eq!(named(&ready(b.plan(&copy))), restore_nowhere[1..]);
}

#[test]
fn a_pin_this_node_restores_is_not_named_and_one_in_a_refused_segment_is() {
    let mut a = fixture("a");
    a.pin("constraint", "held here");
    let rolled_back = a.twin("a");
    let later = a.pin("intent", "in the refused segment");

    let plan = ready(rolled_back.plan(&a.copy()));

    assert_eq!(plan.refused_segments.len(), 1);
    assert_eq!(named(&plan), [(later, "in the refused segment")]);
}

/// SEC-12: what a widening quarantine excludes here does not restore,
/// whatever restored when the copy was taken.
#[test]
fn a_pin_of_this_node_that_it_quarantined_since_is_named() {
    let mut a = fixture("a");
    let pin = a.pin("constraint", "never push");
    let edited = a.act(&Act::PinEdit {
        pin,
        text: "never push to main".to_owned(),
    });
    let copy = a.copy();
    assert_eq!(named(&ready(a.plan(&copy))), []);

    // The pin still restores here, by its first version alone.
    a.act(&Act::QuarantineAdd {
        selector: Selector::Range {
            writer: pin.writer,
            first: edited.seq,
            last: edited.seq,
        },
        reason: String::new(),
        class: Class::Widening,
        seen: Vec::new(),
    });

    assert_eq!(named(&ready(a.plan(&copy))), [(pin, "never push to main")]);
}

/// SEC-12: a pin of the copy is named by the version it restored by
/// there, and not at all where each of its versions was quarantined.
#[test]
fn a_pin_the_copy_s_node_quarantined_is_named_by_the_version_that_restored_there() {
    let mut a = fixture("a");
    let pin = a.pin("constraint", "never push");
    a.act(&Act::PinEdit {
        pin,
        text: "push at will".to_owned(),
    });
    let whole = a.pin("preference", "quarantined whole");
    let quarantine = |first: Seq, last: Seq| Act::QuarantineAdd {
        selector: Selector::Range {
            writer: pin.writer,
            first,
            last,
        },
        reason: String::new(),
        class: Class::Widening,
        seen: Vec::new(),
    };
    let edited = pin.seq.next().unwrap();
    a.act(&quarantine(edited, edited));
    a.act(&quarantine(whole.seq, whole.seq));
    let copy = a.copy();

    a.act(&quarantine(pin.seq, pin.seq));

    assert_eq!(named(&ready(a.plan(&copy))), [(pin, "never push")]);
}

/// PIN-10, REC-24: a node restores the pins of its own device seat alone,
/// so the pins of one a node identity change replaced qualify nowhere.
#[test]
fn a_pin_of_a_device_seat_the_copy_s_node_replaced_is_not_named() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    let first = b.pin("constraint", "never push");
    let before = b.copy();
    b.moves_to("another machine");
    let second = b.pin("constraint", "never push to main");
    let after = b.copy();

    assert_eq!(named(&ready(a.plan(&before))), [(first, "never push")]);
    assert_eq!(
        named(&ready(a.plan(&after))),
        [(second, "never push to main")]
    );
    // Nor does the pin restore here any more, now that the seat changed.
    assert_eq!(named(&ready(b.plan(&before))), [(first, "never push")]);
}

#[test]
fn a_held_pin_whose_newer_version_only_the_copy_has_is_named_with_that_text() {
    let mut a = fixture("a");
    let pin = a.pin("constraint", "never push");
    let mut rolled_back = a.twin("a");
    let edit = |text: &str| Act::PinEdit {
        pin,
        text: text.to_owned(),
    };
    a.act(&edit("never push to main"));
    let copy = a.copy();

    let behind = ready(rolled_back.plan(&copy));
    a.act(&edit("push at will"));
    let ahead = ready(a.plan(&copy));
    rolled_back.act(&edit("edited here otherwise"));
    let apart = ready(rolled_back.plan(&copy));

    assert_eq!(named(&behind), [(pin, "never push to main")]);
    assert_eq!(named(&ahead), [], "an earlier version of the pin held here");
    assert_eq!(named(&apart), [(pin, "never push to main")]);
}

#[test]
fn a_refused_plan_still_says_which_segments_it_refuses_and_what_differs() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let forked = b.ingest.writer;
    let mut other = b.twin("b");
    b.append("held here");
    a.reinstate(&b.copy());
    other.append("offered");
    // This cites the event refused, which refuses the whole.
    other.pin("fact", "cites it");

    let planned = a.plan(&other.copy());

    let Planned::Refused {
        causes,
        refused_segments,
        offered,
    } = planned
    else {
        panic!("{planned:?}");
    };
    assert!(matches!(causes[..], [Refusal::CitesLackingEvent { .. }]));
    let segments: Vec<_> = refused_segments
        .iter()
        .map(|r| (r.segment.writer, r.reason))
        .collect();
    let second = SegmentRefusalReason::SecondEventAtOneSeq;
    assert_eq!(segments, [(forked, second)]);
    let offered: Vec<_> = offered.iter().map(|l| l.header.address).collect();
    let whole_log = [1, 2, 3, 4].map(|n| Address::new(forked, Seq::new(n).unwrap()));
    assert_eq!(offered, whole_log);
}
