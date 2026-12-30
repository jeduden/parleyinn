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

mod copies;
pub mod kept;
pub(crate) mod prompts;
pub mod tombstone_writers;

use std::collections::BTreeSet;

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
use store::{
    Beside, Erase, NewEvent, Owing, PromptCommitmentName, RangeEvent, Reinstate, Store, StoredSeat,
};

use crate::node::Node;
use crate::purge::copies::{Copies, EnvelopeLines};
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
    /// The scope holds no event that still has content to erase, and no
    /// prompt commitment that still has its key.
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
            Self::NothingSelected => "refused: the scope holds nothing to purge",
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
            Self::NothingSelected => {
                f.write_str("the scope holds no event and no prompt commitment left to purge")
            }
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
    /// Whether nothing selected it: its events are copies of one that
    /// another plan erases, of two kinds SEC-31 names: a recall result
    /// naming it, or its line recorded again under its harness `uuid`.
    pub copy: bool,
}

impl Plan {
    /// Why it purges its range.
    fn reason(&self) -> Reason {
        match &self.tombstone.policy {
            Some(policy) => Reason::Retention {
                policy: policy.clone(),
            },
            None => Reason::Purged,
        }
    }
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
        copy: false,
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
    /// The events and prompt commitments a time window could not date:
    /// events that hold content of a kind a purge may erase and no
    /// transcript timestamp, and commitments with no hook time.
    pub undated: u64,
    /// The prompt commitments recorded inside the scope (SEC-31).
    pub prompt_commitments: Vec<PromptCommitmentName>,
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
/// range for each contiguous run of events a purge may erase, and the
/// prompt commitments recorded inside it, which may be all it holds
/// (SEC-31). It is refused when a writer it may hold has a pending ingest
/// marker, a time window or a provenance class holding every writer's, or
/// when it holds nothing to erase (ADM-07).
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
    let (prompt_commitments, undated) = prompts::inside(store, scope, &writers)?;
    let mut selection = Selection {
        prompt_commitments,
        undated,
        ..Selection::default()
    };
    for writer in writers {
        select_writer(store, writer, scope, &mut selection)?;
    }
    if selection.plans.is_empty() && selection.prompt_commitments.is_empty() {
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

/// What a purge did.
#[derive(Debug)]
pub struct Done {
    /// The principal act, when a principal took one.
    pub act: Option<Address>,
    /// The ranges purged: those planned, then those of their copies
    /// (SEC-31).
    pub plans: Vec<Plan>,
    /// One tombstone for each range, in the same order.
    pub tombstones: Vec<Address>,
    /// How many events lost their content.
    pub erased: u64,
    /// How many of them were copies: recall results naming another, or
    /// its line recorded again.
    pub copies: u64,
    /// The lines that name an event it purged without being a recall
    /// result of it, so that each may hold a copy: they stay, for a
    /// principal to purge by address (SEC-31, I1, I6).
    pub possible_copies: Vec<Address>,
    /// How many prompt commitments lost their key (SEC-31).
    pub prompt_commitments: u64,
    /// How many payload files no event references went with it: what a
    /// command cut short left (SEC-31).
    pub unreferenced: u64,
    /// How many events could not be read to look for a copy or a
    /// `prompt_id`.
    pub unread: u64,
    /// What finishing the purge did: whether the logs were checkpointed
    /// and both files vacuumed (SEC-14).
    pub finished: store::Finished,
    /// Why a step of finishing it failed, if one did: the erasure stands
    /// all the same, and is the caller's to audit (I6).
    pub finish_failure: Option<store::StoreError>,
}

/// How many times [`carry_out`] plans a purge again that another command
/// overtakes.
pub const TRIES: usize = 8;

/// The audit entries a purge owes the audit log for the ranges it purged
/// and what it erased beside them (OPS-07).
pub type OwedFor<'a> = dyn Fn(&[Plan], Beside) -> Vec<Owing> + 'a;

/// What stands behind a purge, with the audit entries it owes.
pub enum Behind<'a> {
    /// A principal act, which the purge records.
    Act(NewEvent, &'a OwedFor<'a>),
    /// Retention policies, whose purge is the node's own and records no
    /// act (SEC-22).
    Policies(&'a OwedFor<'a>),
}

/// Purges the planned ranges and every copy of their events, a recall
/// result or the same line recorded again (SEC-31): records the act
/// `behind` it if there is one, with what the purge owes the audit log,
/// then a tombstone for each range, in the node's device seat, in the one
/// transaction that erases their content and the prompt commitments whose
/// `prompt_id` they carry or that `prompts` names (ADM-07). When another
/// command overtakes it, by recording a line that may be a copy or moving
/// an ingest position, it looks for the copies of `plans` again, up to
/// [`TRIES`] times; `plans` themselves stay as the
/// caller planned them.
///
/// # Errors
///
/// Fails, changing nothing, when no key can be drawn or the store
/// fails. A step after the transaction that fails stays journalled
/// (`store::Store::finish_purge`), and [`Done::finish_failure`] says why.
/// The caller audits and counts either (I6): this crate writes no audit
/// log. A purge the node's principal asked for is counted as
/// `purge_failed`, one under a retention policy as `retention_failed`.
pub fn carry_out(
    store: &mut Store,
    node: &Node,
    plans: &[Plan],
    behind: Option<Behind<'_>>,
    prompts: &[PromptCommitmentName],
    entropy: &mut dyn Entropy,
) -> Result<Done, AdminError> {
    let (act, owes) = match behind {
        Some(Behind::Act(act, owes)) => (Some(act), Some(owes)),
        Some(Behind::Policies(owes)) => (None, Some(owes)),
        None => (None, None),
    };
    let mut lines = EnvelopeLines::new();
    let mut tries = 1;
    loop {
        // A purge that erases no event leaves no copy to look for.
        let (copies, scan) = if plans.is_empty() {
            (Copies::default(), None)
        } else {
            lines.read_on(store)?;
            (lines.copies(store, plans)?, Some(&lines.scan))
        };
        let mut all = plans.to_vec();
        all.extend(copies.plans.iter().cloned());
        let record = recorded_events(&all, act.as_ref(), entropy)?;
        let erase: Vec<Erase> = all.iter().map(|p| p.erase).collect();
        let device = node.device_writer();
        let owed = |beside| owes.map_or_else(Vec::new, |owes| owes(&all, beside));
        let purged = store.purge_unless_overtaken(device, &record, &erase, prompts, scan, &owed);
        let purged = match purged {
            Err(e) if e.moved() && tries < TRIES => {
                tries += 1;
                continue;
            }
            purged => purged?,
        };
        let mut appended = purged.appended.into_iter();
        lines.unread.extend(purged.unread);

        return Ok(Done {
            act: act.as_ref().and_then(|_| appended.next()),
            plans: all,
            tombstones: appended.collect(),
            erased: purged.events,
            copies: copies.plans.iter().map(|p| p.held).sum(),
            possible_copies: copies.possible,
            prompt_commitments: purged.prompt_commitments,
            unreferenced: purged.unreferenced,
            unread: lines.unread.len() as u64,
            finished: purged.finished,
            finish_failure: purged.finish_failure,
        });
    }
}

/// The events a purge of `plans` appends: `act`, then the tombstones.
fn recorded_events(
    plans: &[Plan],
    act: Option<&NewEvent>,
    entropy: &mut dyn Entropy,
) -> Result<Vec<NewEvent>, AdminError> {
    let mut record: Vec<NewEvent> = act.cloned().into_iter().collect();
    for plan in plans {
        record.push(NewEvent {
            kind: EventKind::Tombstone,
            provenance: Provenance::Structural,
            content: plan.tombstone.to_value(),
            commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
            transcript_timestamp: None,
        });
    }

    Ok(record)
}

#[cfg(test)]
mod tests;
