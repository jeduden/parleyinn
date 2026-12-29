//! Takes up the asks for this server's runs to join a room (LANE-23).
//!
//! Every poll reads the principal acts recorded since the last. An ask
//! naming a run seat this server holds joins that run at once; one whose
//! join cannot be recorded is tried again a second later, and each try that
//! fails is audited and counted (I6). An ask naming a run seat it does not
//! hold is another server's, or names a seat whose key went with a server
//! that stopped: only a new ask joins that run. The command that took the
//! ask counts it when no join follows (I6).
//!
//! Once the asks are taken up, each poll joins every subagent whose run
//! seat this server holds to the rooms its main run joined under it. So a
//! subagent that started before the ask joins with its main run, and a
//! later one at its first poll, with no further principal act. A join of
//! one that cannot be recorded is tried again, audited and counted as a
//! main run's is.

use std::error::Error;

use administration::AdminError;
use administration::join::{self, Ask};
use administration::node::{Node, ThisNode};
use record::event::EventKind;
use record::id::{Address, RoomId};
use store::{AddressedContent, RecordedTo, StoreError};

use super::*;

/// How far the principal acts are read, and the asks still to take up.
#[derive(Debug, Default)]
pub(super) struct Asks {
    read: RecordedTo,
    waiting: Vec<Waiting>,
    /// When a look last failed.
    unread: Tried,
    /// When the join of each subagent, with its room, last failed, until it
    /// is recorded.
    failed: BTreeMap<(RunKey, RoomId), Tried>,
}

/// An ask for a run seat held here that has not taken effect.
#[derive(Debug)]
struct Waiting {
    ask: Address,
    /// When its join last failed.
    failed: Tried,
}

const UNREAD: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "the asks for runs to join a room could not be read; a look a second later tries again",
};
const NO_END: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "how far the record goes could not be read; every ask in it is looked at",
};
const UNREAD_ACT: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "a principal act could not be read; a join it asks for needs a new ask",
};
const FAILED: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "a join this node's principal asked for could not be recorded; a look a second later tries again",
};
const UNREAD_ASK: Occurrence = Occurrence::Degraded {
    kind: Kind::Rejected,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "refused: an ask for a run's join does not say which run, which room or what it covers",
};
const SUBAGENT_FAILED: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "a subagent's join under its main run's could not be recorded; a look a second later tries again",
};
const REFUSED: Occurrence = Occurrence::Degraded {
    kind: Kind::Rejected,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "refused: an ask for a run's join is no principal act of this node's principal in the room",
};

impl Running {
    /// Reads asks from here on: none recorded before this server started
    /// can name a run seat it mints. The whole record is read when it
    /// cannot tell where that is.
    pub(super) fn begin_asks(&mut self) {
        let end = Store::open(&self.capture.home.store()).and_then(|s| s.recorded_to());
        self.asks.read = end.unwrap_or_else(|why| {
            tracing::warn!(error = %why, "find where the record ends");
            self.audit(&NO_END);
            RecordedTo::default()
        });
    }

    /// Joins each run an ask recorded since the last look names, whose
    /// run seat this server holds, and each whose join failed before, then
    /// the subagents of the runs that joined. A server that holds no run
    /// seat has nothing to look for. After a look that failed the next is a
    /// second later.
    pub(super) fn take_up_asks(&mut self) {
        if self.seats.runs().is_empty() {
            return;
        }
        let now = self.now();
        if !self.asks.unread.is_due(now) {
            return;
        }
        if let Err(why) = self.look_for_asks() {
            let cause: &dyn Error = &why;
            tracing::warn!(error = cause, "look for asks to join a room");
            self.asks.unread.failed(now);
            self.audit(&UNREAD);
        }
    }

    fn look_for_asks(&mut self) -> Result<(), AdminError> {
        let home = &self.capture.home;
        let threshold = self.capture.inputs.payload.payload_threshold;
        let mut store = Store::open(&home.store())?.with_payload_threshold(threshold);
        let (recorded, read) = store.recorded_past(self.asks.read, EventKind::PrincipalAct)?;
        let (mut acts, mut unaddressed) = (Vec::new(), Vec::new());
        for act in recorded {
            match act {
                Ok(act) => acts.push(act),
                Err(why) => unaddressed.push(why),
            }
        }
        let to_join = !self.asks.waiting.is_empty() || !self.seats.subagents_to_join().is_empty();
        if !acts.is_empty() || to_join {
            let node = Node::find(home, &store)?;
            let asks = asks_among(&store, node.this(), &acts)?;
            let ours = asks
                .iter()
                .filter(|ask| {
                    self.seats
                        .holds(node.personal_room(), ask.personal_room_seat)
                })
                .map(|ask| Waiting {
                    ask: ask.address,
                    failed: Tried::default(),
                });
            self.asks.waiting.extend(ours);
            self.join_waiting(&mut store, &node);
            self.join_subagents(&mut store, &node);
        }
        self.asks.read = read;
        self.audit_unread(&acts, &unaddressed);

        Ok(())
    }

    /// Audits each act of `acts` that cannot be read back, each ask that
    /// does not read as one, and each act whose address does not read, for
    /// the reasons `unaddressed`: it may ask for the join of a run whose
    /// run seat this server holds.
    fn audit_unread(&self, acts: &[AddressedContent], unaddressed: &[StoreError]) {
        let read = acts
            .iter()
            .filter_map(|(at, act)| Some((*at, act.as_ref().ok()?.as_ref()?)));
        for _ in read.filter(|(at, act)| join::is_ask(act) && Ask::read(*at, act).is_none()) {
            self.audit(&UNREAD_ASK);
        }
        let unread = acts.iter().filter_map(|(_, read)| read.as_ref().err());
        for why in unread.chain(unaddressed) {
            tracing::warn!(error = %why, "read a principal act");
            self.audit(&UNREAD_ACT);
        }
    }

    /// Joins the run each waiting ask names; one whose join fails is
    /// audited, and waits on for a try a second later.
    fn join_waiting(&mut self, store: &mut Store, node: &Node) {
        let now = self.now();
        for mut waiting in std::mem::take(&mut self.asks.waiting) {
            if !waiting.failed.is_due(now) {
                self.asks.waiting.push(waiting);
                continue;
            }
            let Err(why) = self.take_up(store, node, waiting.ask) else {
                continue;
            };
            let cause: &dyn Error = &why;
            tracing::warn!(error = cause, "record a run's join");
            self.audit(&FAILED);
            waiting.failed.failed(now);
            self.asks.waiting.push(waiting);
        }
    }

    /// Joins each subagent to each room its main run joined; one whose join
    /// fails is audited, and tried again a second later.
    fn join_subagents(&mut self, store: &mut Store, node: &Node) {
        let now = self.now();
        for place in self.seats.subagents_to_join() {
            let failed = self.asks.failed.get(&place).copied();
            if !failed.unwrap_or_default().is_due(now) {
                continue;
            }
            let (run, room) = &place;
            let joined = self
                .seats
                .join_under(store, node, run, *room, &mut OsEntropy);
            let Err(why) = joined else {
                self.asks.failed.remove(&place);
                continue;
            };
            let cause: &dyn Error = &why;
            tracing::warn!(error = cause, "record a subagent's join");
            self.audit(&SUBAGENT_FAILED);
            self.asks.failed.entry(place).or_default().failed(now);
        }
    }

    /// Joins the run the ask at `address` names, unless it is no principal
    /// act of this node's principal in the room, which is refused.
    fn take_up(
        &mut self,
        store: &mut Store,
        node: &Node,
        address: Address,
    ) -> Result<(), IngestError> {
        let ask = join::ask_at(store, node.this(), address).map_err(IngestError::Admin)?;
        let Some(ask) = ask else {
            self.audit(&REFUSED);
            return Ok(());
        };

        self.seats.join(store, node, &ask, &mut OsEntropy)?;

        Ok(())
    }
}

/// The asks among the principal acts `acts` that can be read. One a purge
/// erased still asks: its tombstone keeps what it names (ADM-07).
fn asks_among(
    store: &Store,
    node: ThisNode,
    acts: &[AddressedContent],
) -> Result<Vec<Ask>, AdminError> {
    let erased: Vec<Address> = acts
        .iter()
        .filter(|(_, content)| matches!(content, Ok(None)))
        .map(|(address, _)| *address)
        .collect();
    let mut asks: Vec<Ask> = acts
        .iter()
        .filter_map(|(address, content)| Ask::read(*address, content.as_ref().ok()?.as_ref()?))
        .collect();
    asks.extend(join::asks_at(store, node, &erased)?.into_values());

    Ok(asks)
}

#[cfg(test)]
mod tests;
