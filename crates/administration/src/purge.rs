//! Purge (ADM-07, REC-17, SEC-22): what a range of one writer's events
//! may lose, and the tombstone that records it. The store erases the
//! content, the commitment key, the preview and the payload of each
//! event (`store::Store::purge`); this decides which ranges it may, and
//! builds what the record keeps in their place.
//!
//! A tombstone is a structural event of the device seat. It holds the
//! range, how many events it held, why it was purged and a digest over
//! those events' commitments in order, never content; the chained
//! headers keep the commitments themselves, and without its key a
//! commitment confirms no guess (REC-17). `parinn verify` accepts an
//! event without content only under a tombstone that holds its
//! commitment.
//!
//! A purge erases content only: a range holding an event the key set or
//! room state derives from is refused, since erasing it would change
//! what derives from the record (ADM-07). A scope that is not a range (a
//! run, a writer, a room, an author, a time window or a provenance
//! class) instead leaves such events in place, names them, and purges
//! the ranges between them. A room or an author scope erases principal
//! acts too: their tombstone keeps their structural fields ([`kept`]),
//! so what derives from them derives as before.
//! A scope holding a writer with a pending ingest marker is refused,
//! until `parinn ingest` brings its run in.

pub mod kept;

use std::collections::BTreeSet;

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
pub use store::Commitments;
use store::{Erase, NewEvent, RangeEvent, Store, StoredSeat};

use crate::AdminError;
use crate::node::Node;
use crate::purge::kept::KeptAct;
use crate::quarantine::{Invalid, Selector, device_writers, utc_seconds};

/// The kinds of event whose content a purge may erase: a transcript
/// line, a line the parser could not read, a hook observation, a recall
/// and a pin candidate. Every other kind holds no content, or is one the key set or
/// room state derives from (ADM-07).
pub const PURGEABLE: [EventKind; 5] = [
    EventKind::TranscriptLine,
    EventKind::UnparsedLine,
    EventKind::HookObservation,
    EventKind::Recall,
    EventKind::PinCandidate,
];

/// The label a tombstone's digest of commitments is taken under.
const DIGEST_LABEL: &[u8] = b"parinn tombstone commitments v2\0";

/// Why a range was purged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The principal purged it (ADM-07).
    Purged,
    /// The retention policy `policy`, a settings key, aged it out
    /// (REC-15, SEC-22).
    Retention { policy: String },
}

impl Reason {
    /// The word a tombstone and the envelope show.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Purged => "purged",
            Self::Retention { .. } => "retention",
        }
    }
}

/// A tombstone: what the record keeps of a purged range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    pub writer: WriterId,
    pub first: Seq,
    pub last: Seq,
    /// How many events the range held.
    pub count: u64,
    pub reason: String,
    /// The retention policy, when one purged the range.
    pub policy: Option<String>,
    /// A digest over the commitments of the events, in seq order.
    pub commitments: RecordDigest,
    /// What it keeps of each principal act in the range.
    pub acts: Vec<KeptAct>,
}

impl Tombstone {
    /// The tombstone as its event holds it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut value = json!({
            "writer": self.writer.to_string(),
            "first": self.first.get(),
            "last": self.last.get(),
            "count": self.count,
            "reason": self.reason,
            "commitments": self.commitments.to_string(),
        });
        if let Some(policy) = &self.policy {
            value["policy"] = json!(policy);
        }
        if !self.acts.is_empty() {
            let acts: Vec<Value> = self.acts.iter().map(KeptAct::to_value).collect();
            value["acts"] = Value::Array(acts);
        }

        value
    }

    /// The tombstone `value` holds; none for content that is not one.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let seq = |name: &str| Seq::new(value.get(name)?.as_u64()?);

        Some(Self {
            writer: WriterId::parse(value.get("writer")?.as_str()?).ok()?,
            first: seq("first")?,
            last: seq("last")?,
            count: value.get("count")?.as_u64()?,
            reason: value.get("reason")?.as_str()?.to_owned(),
            policy: value
                .get("policy")
                .and_then(Value::as_str)
                .map(str::to_owned),
            commitments: RecordDigest::from_text(value.get("commitments")?.as_str()?).ok()?,
            acts: match value.get("acts") {
                None => Vec::new(),
                Some(acts) => acts
                    .as_array()?
                    .iter()
                    .map(KeptAct::from_value)
                    .collect::<Option<_>>()?,
            },
        })
    }

    /// Whether the tombstone covers the event at `address`.
    #[must_use]
    pub fn covers(&self, address: Address) -> bool {
        address.writer == self.writer && self.first <= address.seq && address.seq <= self.last
    }
}

/// The tombstones the device seats of `room`, the node's personal room,
/// record, in the order they were recorded: what says an event without
/// content was purged and not lost (ADM-07, RCL-06).
///
/// # Errors
///
/// Fails when the store does.
pub fn recorded(store: &Store, room: RoomId) -> Result<Vec<Tombstone>, AdminError> {
    let mut out = Vec::new();
    for device in device_writers(store, room)? {
        let found = store.contents(device, EventKind::Tombstone)?;
        out.extend(
            found
                .iter()
                .filter_map(|(_, content)| Tombstone::from_value(content)),
        );
    }

    Ok(out)
}

/// The digest over `commitments`, as a tombstone holds it.
#[must_use]
pub fn commitments_digest(commitments: &[String]) -> RecordDigest {
    let mut parts: Vec<&[u8]> = vec![DIGEST_LABEL];
    for commitment in commitments {
        parts.push(commitment.as_bytes());
        parts.push(b"\0");
    }

    RecordDigest::of(&parts)
}

/// Why a range may not be purged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The writer holds no event in the range.
    NothingHeld,
    /// The event at `address` is of a kind the key set or room state
    /// derives from, or one that holds no content (ADM-07).
    Kept { address: Address, kind: EventKind },
    /// The scope holds no event that still has content to erase.
    NothingSelected,
    /// The writer's run still has lines past its ingest marker or hook
    /// observations held at it (ADM-07, REC-19).
    PendingIngest { writer: WriterId },
}

impl Refusal {
    /// The cause as the audit entry's detail and key name it.
    #[must_use]
    pub fn detail(&self) -> &'static str {
        match self {
            Self::NothingHeld => "refused: the range holds no event",
            Self::NothingSelected => "refused: the scope holds no event to purge",
            Self::Kept { .. } => "refused: the range holds an event of a kind a purge keeps",
            Self::PendingIngest { .. } => {
                "refused: the range lies in a run with a pending ingest marker"
            }
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NothingHeld => f.write_str("the writer holds no event in the range"),
            Self::NothingSelected => f.write_str("the scope holds no event left to purge"),
            Self::Kept { address, kind } => write!(
                f,
                "{address} is a {} event, which a purge keeps: the key set or room state derives from it",
                kind.as_str()
            ),
            Self::PendingIngest { writer } => write!(
                f,
                "writer {writer} has a pending ingest marker: run parinn ingest to bring its run in first"
            ),
        }
    }
}

/// A range ready to purge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub erase: Erase,
    pub tombstone: Tombstone,
    /// How many of its events still hold content.
    pub held: u64,
}

/// The outcome of planning a purge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    Ready(Box<Plan>),
    Refused(Vec<Refusal>),
}

/// Plans the purge of `writer`'s events `first` to `last` under
/// `reason`: the range is cut to the events there are, and refused for
/// each cause that applies (ADM-07).
///
/// # Errors
///
/// Fails when the store does.
pub fn plan(
    store: &Store,
    writer: WriterId,
    first: Seq,
    last: Seq,
    reason: &Reason,
) -> Result<Planned, AdminError> {
    let events = store.range_events(writer, first, last)?;
    if events.is_empty() {
        return Ok(Planned::Refused(vec![Refusal::NothingHeld]));
    };
    let mut refusals: Vec<Refusal> = events
        .iter()
        .filter(|e| !PURGEABLE.contains(&e.kind))
        .map(|e| Refusal::Kept {
            address: Address::new(writer, e.seq),
            kind: e.kind,
        })
        .collect();
    if pending_ingest(store, writer)? {
        refusals.push(Refusal::PendingIngest { writer });
    }
    let held = events.iter().filter(|e| !e.erased).count() as u64;
    if refusals.is_empty() && held == 0 {
        refusals.push(Refusal::NothingHeld);
    }
    if !refusals.is_empty() {
        return Ok(Planned::Refused(refusals));
    }

    let plan = planned_range(writer, &events, reason);

    Ok(Planned::Ready(Box::new(plan)))
}

/// The plan that purges `events`, a contiguous run of `writer`'s that
/// holds no principal act, under `reason`.
fn planned_range(writer: WriterId, events: &[RangeEvent], reason: &Reason) -> Plan {
    planned(writer, events, Vec::new(), reason)
}

/// The plan that purges `events`, a contiguous run of `writer`'s, under
/// `reason`, its tombstone keeping `acts`. `events` is not empty.
fn planned(writer: WriterId, events: &[RangeEvent], acts: Vec<KeptAct>, reason: &Reason) -> Plan {
    let first = events.first().map_or(Seq::FIRST, |e| e.seq);
    let last = events.last().map_or(Seq::FIRST, |e| e.seq);
    let commitments: Vec<String> = events.iter().map(|e| e.commitment.to_string()).collect();
    let policy = match reason {
        Reason::Purged => None,
        Reason::Retention { policy } => Some(policy.clone()),
    };

    Plan {
        erase: Erase {
            writer,
            first,
            last,
        },
        tombstone: Tombstone {
            writer,
            first,
            last,
            count: events.len() as u64,
            reason: reason.as_str().to_owned(),
            policy,
            commitments: commitments_digest(&commitments),
            acts,
        },
        held: events.iter().filter(|e| !e.erased).count() as u64,
    }
}

/// The kinds of event that may hold a recall result: a transcript line,
/// read or not.
const COPYING: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

/// The copies a purge leaves behind (SEC-31).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Copies {
    /// One plan for each contiguous range of them.
    pub plans: Vec<Plan>,
    /// How many lines could not be read to look for a recall result.
    pub unread: u64,
}

/// The copies `plans` leave behind (SEC-31): the recorded lines, in any
/// writer, whose recall results name an event the plans purge, and in
/// turn those naming a copy, one plan under `reason` for each
/// contiguous range of them. Every line that still holds content is
/// read, so this is not for a hook's budget; a damaged one is passed
/// over and counted.
///
/// # Errors
///
/// Fails when the store does.
pub fn copies(store: &Store, plans: &[Plan], reason: &Reason) -> Result<Copies, AdminError> {
    let planned = |a: Address| plans.iter().any(|p| p.tombstone.covers(a));
    let mut lines = Vec::new();
    let mut unread = 0;
    for writer in store.writers()? {
        let Some(head) = store.head(writer)? else {
            continue;
        };
        for event in store.range_events(writer, Seq::FIRST, head)? {
            let address = Address::new(writer, event.seq);
            if event.erased || !COPYING.contains(&event.kind) || planned(address) {
                continue;
            }
            let content = match store.event(address) {
                Err(e) if e.damaged_event() => {
                    unread += 1;
                    None
                }
                read => read?.and_then(|s| s.content),
            };
            let named = content
                .as_ref()
                .and_then(|c| c["text"].as_str())
                .map(envelope::recalled)
                .unwrap_or_default();
            if !named.is_empty() {
                lines.push((writer, event, named));
            }
        }
    }
    let mut found: BTreeSet<Address> = BTreeSet::new();
    loop {
        let before = found.len();
        for (writer, event, named) in &lines {
            if named.iter().any(|a| planned(*a) || found.contains(a)) {
                found.insert(Address::new(*writer, event.seq));
            }
        }
        if found.len() == before {
            break;
        }
    }
    let mut out = Vec::new();
    let mut run: Vec<RangeEvent> = Vec::new();
    let mut of = None;
    for (writer, event, _) in lines {
        if !found.contains(&Address::new(writer, event.seq)) {
            continue;
        }
        let follows = run.last().and_then(|e| e.seq.next()) == Some(event.seq);
        if let Some(held) = of.filter(|held| *held != writer || !follows) {
            out.push(planned_range(held, &run, reason));
            run.clear();
        }
        of = Some(writer);
        run.push(event);
    }
    if let Some(held) = of {
        out.push(planned_range(held, &run, reason));
    }

    Ok(Copies { plans: out, unread })
}

/// What `parinn purge` selects apart from an address range (ADM-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The writers of the run with this name.
    Run(String),
    /// This writer's events.
    Writer(WriterId),
    /// The writers of the seats in this room.
    Room(RoomId),
    /// The writers of this seat, their author.
    Author(SeatId),
    /// Events whose transcript timestamp is before this time.
    Before(String),
    /// Events of this provenance class.
    Provenance(Provenance),
}

impl Scope {
    /// The run scope for `name`, as [`Selector::run`] reads it.
    ///
    /// # Errors
    ///
    /// Fails on a name that is not plain.
    pub fn run(name: &str) -> Result<Self, Invalid> {
        Selector::run(name)?;

        Ok(Self::Run(name.to_owned()))
    }

    /// The time window that ends before `time`, an RFC 3339 date or
    /// time, as [`Selector::since`] reads it.
    ///
    /// # Errors
    ///
    /// Fails on text that is no RFC 3339 date or time.
    pub fn before(time: &str) -> Result<Self, Invalid> {
        Selector::since(time)?;

        Ok(Self::Before(time.to_owned()))
    }

    /// The provenance scope for `class`.
    ///
    /// # Errors
    ///
    /// Fails on a name that is no provenance class.
    pub fn provenance(class: &str) -> Result<Self, Invalid> {
        Provenance::parse(class)
            .map(Self::Provenance)
            .ok_or(Invalid("not a provenance class"))
    }

    /// The scope in words, as the principal act and the audit log name
    /// it.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Run(name) => format!("run {name}"),
            Self::Writer(writer) => format!("writer {writer}"),
            Self::Room(room) => format!("room {room}"),
            Self::Author(seat) => format!("author {seat}"),
            Self::Before(time) => format!("before {time}"),
            Self::Provenance(class) => format!("provenance {}", class.name()),
        }
    }

    /// Whether the scope may erase an event of `kind`: a room or an
    /// author scope takes the principal acts too, their tombstone
    /// keeping their structural fields (ADM-07).
    fn erases(&self, kind: EventKind) -> bool {
        PURGEABLE.contains(&kind)
            || (kind == EventKind::PrincipalAct && matches!(self, Self::Room(_) | Self::Author(_)))
    }
}

/// The ranges a scope purges and what it leaves in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// One plan for each contiguous range, by writer and seq.
    pub plans: Vec<Plan>,
    /// The events the scope holds of a kind a purge keeps.
    pub kept: Vec<Refusal>,
    /// The events a time window could not date: they hold content of a
    /// kind a purge may erase, and no transcript timestamp.
    pub undated: u64,
    /// The prompt commitments recorded inside the scope (SEC-31).
    pub commitments: Commitments,
}

/// The outcome of selecting a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    Ready(Selection),
    Refused(Vec<Refusal>),
}

/// Whether an event lies in a scope, so far as it can be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Match {
    In,
    Out,
    Undated,
}

/// Plans the purge of what `scope` holds that still has content: one
/// range for each contiguous run of events a purge may erase. It is
/// refused when a writer it may hold has a pending ingest marker, a time
/// window or a provenance class holding every writer's, or when it holds
/// nothing to erase (ADM-07).
///
/// # Errors
///
/// Fails when the store does.
pub fn select(store: &Store, scope: &Scope) -> Result<Selected, AdminError> {
    let writers: Vec<WriterId> = match scope {
        Scope::Run(name) => store
            .ingested_runs()?
            .into_iter()
            .filter(|r| r.run_name() == *name)
            .map(|r| r.writer)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        Scope::Writer(writer) => vec![*writer],
        Scope::Room(room) => seat_writers(store, |s| s.room == *room)?,
        Scope::Author(seat) => seat_writers(store, |s| s.seat == *seat)?,
        Scope::Before(_) | Scope::Provenance(_) => store.writers()?,
    };
    let mut refusals = Vec::new();
    for writer in &writers {
        if pending_ingest(store, *writer)? {
            refusals.push(Refusal::PendingIngest { writer: *writer });
        }
    }
    if !refusals.is_empty() {
        return Ok(Selected::Refused(refusals));
    }
    let mut selection = Selection {
        commitments: commitments(store, scope, &writers)?,
        ..Selection::default()
    };
    for writer in writers {
        select_writer(store, writer, scope, &mut selection)?;
    }
    if selection.plans.is_empty() {
        let mut why = selection.kept;
        why.push(Refusal::NothingSelected);
        return Ok(Selected::Refused(why));
    }

    Ok(Selected::Ready(selection))
}

/// The prompt commitments recorded inside `scope`, whose writers are
/// `writers` (SEC-31): those of each harness session a main run of them
/// is, since a prompt is typed to the main run; those before a time
/// window's end; and all of them for the `user` class, which is what
/// they commit to.
fn commitments(
    store: &Store,
    scope: &Scope,
    writers: &[WriterId],
) -> Result<Commitments, AdminError> {
    Ok(match scope {
        Scope::Run(_) | Scope::Writer(_) | Scope::Room(_) | Scope::Author(_) => Commitments {
            sessions: store
                .ingested_runs()?
                .into_iter()
                .filter(|r| r.agent_id.is_none() && writers.contains(&r.writer))
                .map(|r| r.harness_session)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            ..Commitments::default()
        },
        Scope::Before(time) => Commitments {
            before: utc_seconds(time).and_then(|t| u64::try_from(t).ok()),
            ..Commitments::default()
        },
        Scope::Provenance(class) => Commitments {
            all: *class == Provenance::User,
            ..Commitments::default()
        },
    })
}

/// The writers of the seats `wanted` accepts.
fn seat_writers(
    store: &Store,
    wanted: impl Fn(&StoredSeat) -> bool,
) -> Result<Vec<WriterId>, AdminError> {
    let seats = store.seats()?;

    Ok(seats
        .iter()
        .filter(|s| wanted(s))
        .map(|s| s.writer)
        .collect())
}

/// Adds what `scope` holds of `writer`'s log to `selection`.
fn select_writer(
    store: &Store,
    writer: WriterId,
    scope: &Scope,
    selection: &mut Selection,
) -> Result<(), AdminError> {
    let Some(head) = store.head(writer)? else {
        return Ok(());
    };
    let mut run = Vec::new();
    let mut acts = Vec::new();
    for event in store.range_events(writer, Seq::FIRST, head)? {
        let found = if event.erased {
            Match::Out
        } else {
            matches(store, writer, scope, &event)?
        };
        let purgeable = scope.erases(event.kind);
        if found == Match::In && purgeable {
            if event.kind == EventKind::PrincipalAct {
                acts.extend(kept_act(store, writer, &event)?);
            }
            run.push(event);
            continue;
        }
        if found == Match::In {
            selection.kept.push(Refusal::Kept {
                address: Address::new(writer, event.seq),
                kind: event.kind,
            });
        }
        if found == Match::Undated && purgeable {
            selection.undated += 1;
        }
        close(writer, &mut run, &mut acts, selection);
    }
    close(writer, &mut run, &mut acts, selection);

    Ok(())
}

/// What the tombstone keeps of the principal act `event` of `writer`.
fn kept_act(
    store: &Store,
    writer: WriterId,
    event: &RangeEvent,
) -> Result<Option<KeptAct>, AdminError> {
    let stored = store.event(Address::new(writer, event.seq))?;

    Ok(stored.and_then(|s| s.content).map(|content| KeptAct {
        seq: event.seq,
        provenance: event.provenance.clone(),
        fields: kept::structural(&content),
    }))
}

/// Plans the range gathered in `run`, if any, and empties it and the
/// `acts` it keeps.
fn close(
    writer: WriterId,
    run: &mut Vec<RangeEvent>,
    acts: &mut Vec<KeptAct>,
    selection: &mut Selection,
) {
    if !run.is_empty() {
        let kept = std::mem::take(acts);
        selection
            .plans
            .push(planned(writer, run, kept, &Reason::Purged));
        run.clear();
    }
}

/// Whether `event` of `writer`, whose content is held, lies in `scope`;
/// `scope`'s writers were chosen already.
fn matches(
    store: &Store,
    writer: WriterId,
    scope: &Scope,
    event: &RangeEvent,
) -> Result<Match, AdminError> {
    Ok(match scope {
        Scope::Run(_) | Scope::Writer(_) | Scope::Room(_) | Scope::Author(_) => Match::In,
        Scope::Provenance(class) if *class == event.provenance => Match::In,
        Scope::Provenance(_) => Match::Out,
        Scope::Before(time) => {
            let stamp = store
                .event_facts(Address::new(writer, event.seq))?
                .and_then(|f| f.timestamp)
                .and_then(|t| utc_seconds(&t));
            match (stamp, utc_seconds(time)) {
                (Some(stamp), Some(before)) if stamp < before => Match::In,
                (Some(_), _) => Match::Out,
                (None, _) => Match::Undated,
            }
        }
    })
}

/// Whether `writer` records a run whose transcript has lines past the
/// ingest marker, or hook observations held at it that never reached
/// the record (ADM-07, REC-19).
fn pending_ingest(store: &Store, writer: WriterId) -> Result<bool, AdminError> {
    let Some(run) = store
        .ingested_runs()?
        .into_iter()
        .find(|r| r.writer == writer)
    else {
        return Ok(false);
    };
    let unread = store
        .sources()?
        .iter()
        .any(|s| s.path == run.path && !s.position.complete());
    // A tool call's hook observation keeps no path (PRV-08): its harness
    // session names the main run it is ingested into.
    let held = store.hook_observations()?.iter().any(|h| {
        let o = &h.observation;
        !h.appended
            && (o.transcript_path == run.path
                || (o.transcript_path.is_empty()
                    && run.agent_id.is_none()
                    && o.harness_session == run.harness_session))
    });

    Ok(unread || held)
}

/// What a purge recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The principal act, when a principal took one.
    pub act: Option<Address>,
    /// One tombstone for each range, in the order planned.
    pub tombstones: Vec<Address>,
    /// How many events lost their content.
    pub erased: u64,
    /// How many prompt commitments lost their key (SEC-31).
    pub prompts: u64,
    /// How many purged events could not be read for their `prompt_id`.
    pub unread: u64,
    /// What finishing the purge did: whether the logs were checkpointed
    /// and both files vacuumed (SEC-14).
    pub finished: store::Finished,
}

/// Purges the planned ranges: records `act` if there is one, then a
/// tombstone for each range, in the node's device seat, in the one
/// transaction that erases their content and the prompt commitments
/// they carry and `selected` names (ADM-07, SEC-31).
///
/// # Errors
///
/// Fails, changing nothing, when no key can be drawn or the store
/// fails; the steps after the transaction stay journalled when they
/// fail (`store::Store::finish_purge`).
pub fn carry_out(
    store: &mut Store,
    node: &Node,
    plans: &[Plan],
    act: Option<NewEvent>,
    selected: &Commitments,
    entropy: &mut dyn Entropy,
) -> Result<Done, AdminError> {
    let acted = act.is_some();
    let mut record: Vec<NewEvent> = act.into_iter().collect();
    for plan in plans {
        record.push(NewEvent {
            kind: EventKind::Tombstone,
            provenance: Provenance::Structural,
            content: plan.tombstone.to_value(),
            commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
            transcript_timestamp: None,
        });
    }
    let erase: Vec<Erase> = plans.iter().map(|p| p.erase).collect();
    let purged = store.purge_selecting(node.device_writer(), &record, &erase, selected)?;
    let mut appended = purged.appended.into_iter();
    let act = if acted { appended.next() } else { None };
    let tombstones: Vec<Address> = appended.collect();
    Ok(Done {
        act,
        tombstones,
        erased: purged.events,
        prompts: purged.prompts,
        unread: purged.unread,
        finished: purged.finished,
    })
}

#[cfg(test)]
mod tests;
