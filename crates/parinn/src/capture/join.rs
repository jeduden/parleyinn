//! Takes up the asks for this server's runs to join a room (LANE-23).
//!
//! Every poll reads the principal acts recorded since the last. An ask
//! naming a run seat this server holds joins that run at once; one whose
//! join cannot be recorded is tried again at the next poll. An ask naming
//! a run seat it does not hold is another server's, or names a seat whose
//! key went with a server that stopped: only a new ask joins that run.
//!
//! Once the asks are taken up, each poll joins every subagent whose run
//! seat this server holds to the rooms its main run joined under it. So a
//! subagent that started before the ask joins with its main run, and a
//! later one at its first poll, with no further principal act.

use administration::AdminError;
use administration::join::{self, Ask};
use administration::node::{Node, ThisNode};
use record::event::EventKind;
use record::id::{Address, RoomId};
use store::{AddressedContent, RecordedTo};

use super::*;

/// How far the principal acts are read, and the asks still to take up.
#[derive(Debug, Default)]
pub(super) struct Asks {
    read: RecordedTo,
    waiting: Vec<Waiting>,
    /// Whether the last look failed: audited once, until one succeeds.
    unread: bool,
    /// The subagents, each with the room, whose join failed: audited once,
    /// until it is recorded.
    failed: BTreeSet<(RunKey, RoomId)>,
}

/// An ask for a run seat held here that has not taken effect.
#[derive(Debug)]
struct Waiting {
    ask: Address,
    /// Whether an audit entry says that its join failed.
    audited: bool,
}

const UNREAD: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "the asks for runs to join a room could not be read; the next look tries again",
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
    detail: "a join its principal asked for could not be recorded; the next look tries again",
};
const SUBAGENT_FAILED: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::JoinRefused,
    operation: "mcp",
    detail: "a subagent's join under its main run's could not be recorded; the next look tries again",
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
        self.asks.read = end.unwrap_or_default();
    }

    /// Joins each run an ask recorded since the last look names, whose
    /// run seat this server holds, and each whose join failed before, then
    /// the subagents of the runs that joined. A server that holds no run
    /// seat has nothing to look for.
    pub(super) fn take_up_asks(&mut self) {
        if self.seats.runs().is_empty() {
            return;
        }
        let looked = self.look_for_asks();
        if let Err(why) = &looked {
            tracing::warn!(error = why.as_str(), "look for asks to join a room");
            if !self.asks.unread {
                self.audit(&UNREAD);
            }
        }
        self.asks.unread = looked.is_err();
    }

    fn look_for_asks(&mut self) -> Result<(), String> {
        let home = &self.capture.home;
        let threshold = self.capture.inputs.payload.payload_threshold;
        let mut store = Store::open(&home.store())
            .map_err(|e| e.to_string())?
            .with_payload_threshold(threshold);
        let (acts, read) = store
            .recorded_past(self.asks.read, EventKind::PrincipalAct)
            .map_err(|e| e.to_string())?;
        let to_join = !self.asks.waiting.is_empty() || !self.seats.subagents_to_join().is_empty();
        if !acts.is_empty() || to_join {
            let node = Node::find(home, &store).map_err(|e| e.to_string())?;
            let asks = asks_among(&store, node.this(), &acts).map_err(|e| e.to_string())?;
            let ours = asks
                .iter()
                .filter(|ask| {
                    self.seats
                        .holds(node.personal_room(), ask.personal_room_seat)
                })
                .map(|ask| Waiting {
                    ask: ask.address,
                    audited: false,
                });
            self.asks.waiting.extend(ours);
            self.join_waiting(&mut store, &node);
            self.join_subagents(&mut store, &node);
        }
        self.asks.read = read;
        self.audit_unread(&acts);

        Ok(())
    }

    /// Audits each act of `acts` that cannot be read back: it may ask for
    /// the join of a run whose run seat this server holds.
    fn audit_unread(&self, acts: &[AddressedContent]) {
        for why in acts.iter().filter_map(|(_, read)| read.as_ref().err()) {
            tracing::warn!(error = %why, "read a principal act");
            self.audit(&UNREAD_ACT);
        }
    }

    /// Joins the run each waiting ask names; one whose join fails waits
    /// on, audited once.
    fn join_waiting(&mut self, store: &mut Store, node: &Node) {
        for mut waiting in std::mem::take(&mut self.asks.waiting) {
            let Err(why) = self.take_up(store, node, waiting.ask) else {
                continue;
            };
            tracing::warn!(error = why.as_str(), "record a run's join");
            if !waiting.audited {
                self.audit(&FAILED);
            }
            waiting.audited = true;
            self.asks.waiting.push(waiting);
        }
    }

    /// Joins each subagent to each room its main run joined; one whose
    /// join fails is tried again at the next poll, audited once.
    fn join_subagents(&mut self, store: &mut Store, node: &Node) {
        for (run, room) in self.seats.subagents_to_join() {
            let joined = self
                .seats
                .join_under(store, node, &run, room, &mut OsEntropy);
            let place = (run, room);
            let Err(why) = joined else {
                self.asks.failed.remove(&place);
                continue;
            };
            tracing::warn!(error = %why, "record a subagent's join");
            if self.asks.failed.insert(place) {
                self.audit(&SUBAGENT_FAILED);
            }
        }
    }

    /// Joins the run the ask at `address` names, unless it is no principal
    /// act of this node's principal in the room, which is refused.
    fn take_up(&mut self, store: &mut Store, node: &Node, address: Address) -> Result<(), String> {
        let Some(ask) = join::ask_at(store, node.this(), address).map_err(|e| e.to_string())?
        else {
            self.audit(&REFUSED);
            return Ok(());
        };

        self.seats
            .join(store, node, &ask, &mut OsEntropy)
            .map(|_| ())
            .map_err(|e| e.to_string())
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
