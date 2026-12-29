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
//! commitment and that [`tombstone_writers`] counts for its writer.
//!
//! A purge erases content only: a range holding an event the key set or
//! room state derives from is refused, since erasing it would change
//! what derives from the record (ADM-07). A scope that is not a range (a
//! run, a writer, a room, an author, a time window or a provenance
//! class) instead leaves such events in place, names them, and purges
//! the ranges between them. A room or an author scope erases principal
//! acts too, and each create room act that holds text, its room's title.
//! Their tombstone keeps their structural fields ([`kept`]), so what
//! derives from them derives as before.
//! A scope holding a writer with a pending ingest marker is refused,
//! until `parinn ingest` brings its run in.

pub mod kept;
pub mod tombstone_writers;

use std::collections::BTreeSet;

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
use store::{Erase, NewEvent, Owing, RangeEvent, Reinstate, Store, StoredSeat};

use crate::node::Node;
use crate::purge::kept::KeptAct;
use crate::quarantine::{Invalid, Selector, utc_seconds};
use crate::{AdminError, join};

/// The act's name in the record.
pub const ACT: &str = "purge";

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
    /// What it keeps of each act in the range.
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

/// The tombstones the logs of the device seats `writers` hold, each
/// log's in the order they were recorded. Which of them say that content
/// was purged and not lost, [`tombstone_writers`] says.
///
/// # Errors
///
/// Fails when the store does.
pub fn recorded(store: &Store, writers: &[WriterId]) -> Result<Vec<Tombstone>, AdminError> {
    let mut out = Vec::new();
    for writer in writers {
        let found = store.contents(*writer, EventKind::Tombstone)?;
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
            Self::Kept {
                address,
                kind: EventKind::Arrival,
            } => write!(
                f,
                "{address} is an arrival event, which a purge keeps: it says how a range reached this node"
            ),
            Self::Kept {
                address,
                kind: EventKind::Backup,
            } => write!(
                f,
                "{address} is a backup event, which a purge keeps: it says only how much a backup held"
            ),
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

    let plan = planned(writer, &events, Vec::new(), reason);

    Ok(Planned::Ready(Box::new(plan)))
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

    /// The scope `text` names, as [`describe`](Self::describe) writes it
    /// into the principal act; none for text that names none.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (by, value) = text.split_once(' ')?;

        match by {
            "run" => Self::run(value).ok(),
            "writer" => WriterId::parse(value).ok().map(Self::Writer),
            "room" => RoomId::parse(value).ok().map(Self::Room),
            "author" => SeatId::parse(value).ok().map(Self::Author),
            "before" => Self::before(value).ok(),
            "provenance" => Self::provenance(value).ok(),
            _ => None,
        }
    }

    /// Whether the scope may erase an event of `kind`: a room or an
    /// author scope takes acts too, their tombstone keeping their
    /// structural fields (ADM-07), but not one that [`stays`].
    fn erases(&self, kind: EventKind) -> bool {
        PURGEABLE.contains(&kind)
            || (kept::ACTS.contains(&kind) && matches!(self, Self::Room(_) | Self::Author(_)))
    }
}

/// The ranges a scope purges and what it leaves in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// One plan for each contiguous range, by writer and seq.
    pub plans: Vec<Plan>,
    /// The events the scope holds that a purge keeps.
    pub kept: Vec<Refusal>,
    /// The events a time window could not date: they hold content of a
    /// kind a purge may erase, and no transcript timestamp.
    pub undated: u64,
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
    let writers = scope_writers(store, scope)?;
    let mut refusals = Vec::new();
    for writer in &writers {
        if pending_ingest(store, *writer)? {
            refusals.push(Refusal::PendingIngest { writer: *writer });
        }
    }
    if !refusals.is_empty() {
        return Ok(Selected::Refused(refusals));
    }
    let mut selection = Selection::default();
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

/// Whether a purge of `scope` in `store` would erase content of an event
/// in one of `ranges`. A principal act or a create room act that holds its
/// structural fields alone has none to erase.
///
/// # Errors
///
/// Fails when the store does.
pub(crate) fn takes(
    store: &Store,
    scope: &Scope,
    ranges: &[Reinstate],
) -> Result<bool, AdminError> {
    let writers = scope_writers(store, scope)?;
    for range in ranges.iter().filter(|r| writers.contains(&r.writer)) {
        for event in store.range_events(range.writer, range.first, range.last)? {
            if !event.erased
                && scope.erases(event.kind)
                && matches(store, range.writer, scope, &event)? == Match::In
                && loses_content(store, range.writer, &event)?
            {
                return Ok(true);
            }
        }
    }

    Ok(false)
}

/// Whether a purge of `event` of `writer`, whose content is held, loses
/// any of it: of an act its tombstone keeps the structure of, its text.
fn loses_content(store: &Store, writer: WriterId, event: &RangeEvent) -> Result<bool, AdminError> {
    if !kept::ACTS.contains(&event.kind) {
        return Ok(true);
    }
    let act = content_of(store, writer, event)?;

    Ok(act.is_some_and(|content| kept::holds_text(&content)))
}

/// The writers `scope` may hold an event of: a time window's and a
/// provenance class's are every writer.
fn scope_writers(store: &Store, scope: &Scope) -> Result<BTreeSet<WriterId>, AdminError> {
    let writers = match scope {
        Scope::Run(name) => join::run_names(store)?
            .into_iter()
            .filter(|(_, run)| run == name)
            .map(|(writer, _)| writer)
            .collect(),
        Scope::Writer(writer) => vec![*writer],
        Scope::Room(room) => seat_writers(store, |s| s.room == *room)?,
        Scope::Author(seat) => seat_writers(store, |s| s.seat == *seat)?,
        Scope::Before(_) | Scope::Provenance(_) => store.writers()?,
    };

    Ok(writers.into_iter().collect())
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
        let purgeable = scope.erases(event.kind) && !stays(store, writer, &event)?;
        if found == Match::In && purgeable {
            if kept::ACTS.contains(&event.kind) {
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

/// Whether `event` of `writer` is a create room act that holds no text:
/// it stays in place, whatever the scope. The personal room's is one,
/// which verification reads where it lies.
fn stays(store: &Store, writer: WriterId, event: &RangeEvent) -> Result<bool, AdminError> {
    if event.kind != EventKind::CreateRoom {
        return Ok(false);
    }
    let content = content_of(store, writer, event)?;

    Ok(!content.is_some_and(|c| kept::holds_text(&c)))
}

/// What the tombstone keeps of the act `event` of `writer`.
fn kept_act(
    store: &Store,
    writer: WriterId,
    event: &RangeEvent,
) -> Result<Option<KeptAct>, AdminError> {
    Ok(content_of(store, writer, event)?.map(|content| KeptAct {
        seq: event.seq,
        provenance: event.provenance.clone(),
        fields: kept::structural(&content),
    }))
}

/// The content `event` of `writer` still holds.
fn content_of(
    store: &Store,
    writer: WriterId,
    event: &RangeEvent,
) -> Result<Option<Value>, AdminError> {
    let stored = store.event(Address::new(writer, event.seq))?;

    Ok(stored.and_then(|s| s.content))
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
    /// What finishing the purge did: whether the logs were checkpointed
    /// and both files vacuumed (SEC-14).
    pub finished: store::Finished,
}

/// Purges the planned ranges: records `act` if there is one, with the
/// audit entries it owes the audit log (OPS-07), then a
/// tombstone for each range, in the node's device seat, in the one
/// transaction that erases their content (ADM-07).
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
    act: Option<(NewEvent, Vec<Owing>)>,
    entropy: &mut dyn Entropy,
) -> Result<Done, AdminError> {
    let acted = act.is_some();
    let (act, owed) = act.unzip();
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
    let purged = store.purge_owing(
        node.device_writer(),
        &record,
        &erase,
        &owed.unwrap_or_default(),
    )?;
    let mut appended = purged.appended.into_iter();
    let act = if acted { appended.next() } else { None };
    let tombstones: Vec<Address> = appended.collect();
    Ok(Done {
        act,
        tombstones,
        erased: purged.events,
        finished: purged.finished,
    })
}

#[cfg(test)]
mod tests;
