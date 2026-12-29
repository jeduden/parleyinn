//! Retention (REC-15 in part, SEC-22): a retention policy, set per room
//! and provenance class by the principal's configuration or managed
//! policy, has the node purge what it holds of that class once it is
//! older than the policy's window. The purge is the node's own act, not
//! a principal's: it leaves a tombstone naming the policy, is audited
//! and is counted (ADM-07, SEC-22). The default policy keeps everything.
//!
//! An event ages from the first time mark after it in causal order,
//! never from a transcript timestamp (REC-15). A time mark is a
//! structural event the node records in its device seat at intervals
//! ([`mark`]), and it follows an event in causal order when a device seat
//! event at or before it cites a head of the event's writer at or past
//! the event (PRV-12), or, for the device seat's own events, when it
//! lies after them. An event no mark follows has no age yet.
//!
//! M1 records marks only while a retention policy is set, and applies
//! the policies when `parinn ingest` runs; the rest of REC-15 is M5's.

use std::collections::{BTreeMap, BTreeSet};

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::json;
use store::{Beside, NewEvent, Owing, PromptCommitmentName, Store};

use crate::AdminError;
use crate::node::Node;
use crate::purge::{self, Behind, Done, PURGEABLE, Plan, Planned, Reason, Refusal};
use crate::quarantine::device_writers;

/// How long, in seconds, a time mark waits for the next.
pub const MARK_EVERY: u64 = 3_600;

/// Seconds in a day.
pub const DAY: u64 = 86_400;

/// A retention policy: events of `class` in `room` older than `days`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// The settings key that sets it, which the purge names.
    pub key: String,
    /// The room it covers; none covers every room.
    pub room: Option<RoomId>,
    pub class: Provenance,
    pub days: u64,
}

/// A range the policies have aged out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aged {
    pub writer: WriterId,
    pub first: Seq,
    pub last: Seq,
    /// The key of the policy that aged it.
    pub policy: String,
}

/// Records a time mark in `node`'s device seat when the last one is at
/// least [`MARK_EVERY`] seconds before `now`, or there is none; the
/// mark's address when it recorded one.
///
/// # Errors
///
/// Fails when no key can be drawn or the store fails.
pub fn mark(
    store: &mut Store,
    node: &Node,
    now: u64,
    entropy: &mut dyn Entropy,
) -> Result<Option<Address>, AdminError> {
    let marks = marks(store, node.device_writer())?;
    if marks
        .last()
        .is_some_and(|(_, last)| now < last.saturating_add(MARK_EVERY))
    {
        return Ok(None);
    }
    let event = NewEvent {
        kind: EventKind::TimeMark,
        provenance: Provenance::Structural,
        content: json!({"time": now}),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    };

    Ok(store
        .append(node.device_writer(), &[event])?
        .into_iter()
        .next())
}

/// The time marks of `device`'s log, with their seqs and the node's
/// clock they read, in seq order.
fn marks(store: &Store, device: WriterId) -> Result<Vec<(Seq, u64)>, AdminError> {
    Ok(store
        .contents(device, EventKind::TimeMark)?
        .into_iter()
        .filter_map(|(seq, content)| Some((seq, content["time"].as_u64()?)))
        .collect())
}

/// The seqs of one writer that the first mark after them dates alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    first: u64,
    last: u64,
    /// The clock of the first time mark after them.
    time: u64,
}

/// The blocks of `writer`'s events the marks of `device` date.
fn blocks(
    store: &Store,
    device: WriterId,
    writer: WriterId,
    marks: &[(Seq, u64)],
) -> Result<Vec<Block>, AdminError> {
    let mut out = Vec::new();
    let mut before = 0;
    if writer == device {
        for (seq, time) in marks {
            out.push(Block {
                first: before + 1,
                last: seq.get() - 1,
                time: *time,
            });
            before = seq.get();
        }
        return Ok(out);
    }
    for (citing, cited) in store.citations(device, writer)? {
        let Some((_, time)) = marks.iter().find(|(seq, _)| *seq >= citing) else {
            break;
        };
        if cited.get() > before {
            out.push(Block {
                first: before + 1,
                last: cited.get(),
                time: *time,
            });
            before = cited.get();
        }
    }

    Ok(out)
}

/// The policy covering events of `class` in `room`: the room's own, else
/// the policy for every room.
fn covering<'a>(policies: &'a [Policy], room: RoomId, class: &Provenance) -> Option<&'a Policy> {
    let of = |wanted: Option<RoomId>| {
        policies
            .iter()
            .find(|p| p.room == wanted && p.class == *class)
    };

    of(Some(room)).or_else(|| of(None))
}

/// The ranges `policies` have aged out of the node's rooms at `now`: the
/// events of a covered class whose window has passed since the first
/// mark after them, that still hold content and that a purge may erase,
/// grouped into runs of one writer and one policy. `personal` is the
/// node's personal room, whose device seats record the marks.
///
/// # Errors
///
/// Fails when the store does.
pub fn aged(
    store: &Store,
    personal: RoomId,
    policies: &[Policy],
    now: u64,
) -> Result<Vec<Aged>, AdminError> {
    let devices = device_writers(store, personal)?;
    let mut found = Vec::new();
    for seat in store.seats()? {
        let covered = policies
            .iter()
            .any(|p| p.room.is_none_or(|r| r == seat.room));
        let Some(head) = store.head(seat.writer)?.filter(|_| covered) else {
            continue;
        };
        let mut dated = Vec::new();
        for device in &devices {
            let marks = marks(store, *device)?;
            dated.extend(blocks(store, *device, seat.writer, &marks)?);
        }
        let mut run: Option<Aged> = None;
        for event in store.range_events(seat.writer, Seq::FIRST, head)? {
            let policy = covering(policies, seat.room, &event.provenance).filter(|p| {
                !event.erased
                    && PURGEABLE.contains(&event.kind)
                    && dated.iter().any(|b| {
                        b.first <= event.seq.get()
                            && event.seq.get() <= b.last
                            && now > b.time.saturating_add(p.days.saturating_mul(DAY))
                    })
            });
            match (policy, run.as_mut()) {
                (Some(p), Some(open))
                    if open.policy == p.key && open.last.next() == Some(event.seq) =>
                {
                    open.last = event.seq;
                }
                (policy, _) => {
                    found.extend(run.take());
                    run = policy.map(|p| Aged {
                        writer: seat.writer,
                        first: event.seq,
                        last: event.seq,
                        policy: p.key.clone(),
                    });
                }
            }
        }
        found.extend(run);
    }

    Ok(found)
}

/// The prompt commitments `policies` have aged out, each with the policy
/// that did.
type AgedPrompts<'a> = Vec<(PromptCommitmentName, &'a Policy)>;

/// The prompt commitments `policies` have aged out at `now`: those whose
/// window has passed since the first time mark after them, by the policy
/// covering the `user` class, which is what they commit to, in the room
/// of the run seat ingest recorded the main run of its harness session
/// with, the personal room whatever other room that run joins, or in
/// every room until an ingest records that run (REC-15). A prompt commitment is in no log, so the first mark after it is the
/// first of any of the `devices` as late as its hook, both read off the
/// node's clock and neither from a transcript (REC-15). No derived
/// artifact depends on it: a prompt match is an event of its own (I10).
/// The store holds a prompt commitment in one transaction with the hook
/// observation that dates it and deletes neither, so one without a time
/// is damage: it has no age, and stays until a purge by scope takes it.
/// How many of those a policy covers comes beside the aged ones (I6).
fn aged_prompt_commitments<'a>(
    store: &Store,
    devices: &[WriterId],
    policies: &'a [Policy],
    now: u64,
) -> Result<(AgedPrompts<'a>, u64), AdminError> {
    let rooms: BTreeMap<WriterId, RoomId> = store
        .seats()?
        .into_iter()
        .map(|s| (s.writer, s.room))
        .collect();
    let sessions = purge::prompts::main_writers(store)?;
    let everywhere = policies
        .iter()
        .find(|p| p.room.is_none() && p.class == Provenance::User);
    let covering_session = |session: &str| {
        let main = sessions.get(session).into_iter().flatten();

        main.filter_map(|w| rooms.get(w))
            .find_map(|room| covering(policies, *room, &Provenance::User))
            .or(everywhere)
    };
    let mut times = BTreeSet::new();
    for device in devices {
        times.extend(marks(store, *device)?.into_iter().map(|(_, time)| time));
    }
    let mut aged = Vec::new();
    let mut undated = 0;
    for held in store.held_prompt_commitments()? {
        let Some(policy) = covering_session(&held.name.0) else {
            continue;
        };
        let Some(at) = held.at else {
            undated += 1;
            continue;
        };
        let window = policy.days.saturating_mul(DAY);
        let marked = times.range(at..).next();
        if marked.is_some_and(|time| now > time.saturating_add(window)) {
            aged.push((held.name, policy));
        }
    }

    Ok((aged, undated))
}

/// What applying the policies did.
#[derive(Debug, Default)]
pub struct Applied {
    /// The purge of the ranges and prompt commitments they aged out and
    /// of every copy of those ranges, each range's tombstone naming the
    /// policy behind it; none when nothing had aged out.
    pub purged: Option<Done>,
    /// The ranges a purge refused, with the causes (ADM-07).
    pub refused: Vec<(Aged, Vec<Refusal>)>,
    /// How many prompt commitments under a policy have no hook time, so
    /// no policy can age them out.
    pub undated: u64,
}

/// The audit entries a retention purge owes the audit log for the ranges it
/// purged and what it erased beside them, the settings keys of every
/// policy behind it coming last, in order (ADM-07).
pub type OwedUnder<'a> = dyn Fn(&[Plan], Beside, &[String]) -> Vec<Owing> + 'a;

/// Applies `policies` at `now`: records a time mark if one is due, then
/// purges every range and prompt commitment the policies have aged out,
/// in one purge of the node's own whose tombstones name each range's
/// policy (SEC-22, SEC-31). With no policy it does nothing: the default
/// policy keeps everything (REC-15). The purge owes the audit log what
/// `owes` gives, in the transaction that erases (ADM-07). It adds what it did to `applied` as
/// it goes, so that a range refused before a failure is still reported.
///
/// # Errors
///
/// Fails, purging nothing, when no key can be drawn or the store fails.
pub fn apply(
    store: &mut Store,
    node: &Node,
    policies: &[Policy],
    now: u64,
    entropy: &mut dyn Entropy,
    owes: &OwedUnder<'_>,
    applied: &mut Applied,
) -> Result<(), AdminError> {
    if policies.is_empty() {
        return Ok(());
    }
    mark(store, node, now, entropy)?;
    let mut plans = Vec::new();
    for range in aged(store, node.personal_room(), policies, now)? {
        let reason = Reason::Retention {
            policy: range.policy.clone(),
        };
        match purge::plan(store, range.writer, range.first, range.last, &reason)? {
            Planned::Ready(plan) => plans.push(*plan),
            Planned::Refused(why) => applied.refused.push((range, why)),
        }
    }
    let devices = device_writers(store, node.personal_room())?;
    let (aged, undated) = aged_prompt_commitments(store, &devices, policies, now)?;
    applied.undated = undated;
    if plans.is_empty() && aged.is_empty() {
        return Ok(());
    }
    let mut behind: BTreeSet<String> = aged.iter().map(|(_, p)| p.key.clone()).collect();
    behind.extend(plans.iter().filter_map(|p| p.tombstone.policy.clone()));
    let prompts: Vec<PromptCommitmentName> = aged.into_iter().map(|(name, _)| name).collect();
    let behind: Vec<String> = behind.into_iter().collect();
    let owed = |plans: &[Plan], beside| owes(plans, beside, &behind);
    let by = Some(Behind::Policies(&owed));
    let done = purge::carry_out(store, node, &plans, by, &prompts, entropy)?;
    applied.purged = Some(done);

    Ok(())
}

#[cfg(test)]
mod tests;
