//! Why a whole backup restore is refused, and what the principal does
//! about it.

use std::fmt;

use record::id::{Address, SeatId, Seq, WriterId};

use crate::purge::Scope;

/// A cause that refuses a whole backup restore (ADM-06): what the copy
/// holds, or what this node does, would mean something else once the two
/// were together. Nothing is reinstated while one stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The quarantine that the act at `act` of the copy added is in force
    /// there and not held here, and a quarantine stays in force (SEC-12).
    QuarantineInForce { act: Address },
    /// A tombstone of the copy names the events `first` to `last` of
    /// `writer`, whose content this node still holds: a purge is
    /// widening, so it takes effect here only once the principal takes it
    /// here (ADM-07). The tombstone is the copy's claim: nothing proves
    /// that the principal took that purge. No requirement names this
    /// cause: it is the backup restore's own choice to fail closed, so
    /// that the record never says of content held here that it is purged.
    PurgedInTheCopy {
        writer: WriterId,
        first: Seq,
        last: Seq,
        /// The writer's seat, when the events hold a principal act or a
        /// create room act: only a purge of its room or author erases one.
        author: Option<SeatId>,
    },
    /// The copy holds another seat, room or seat certificate for `writer`
    /// than this node does (PRV-11).
    OtherSeat { writer: WriterId },
    /// The copy holds a seat that this node does not hold, or events of
    /// one, in this node's personal room, and it is no segment refused as
    /// a writer of this node: a device key this node replaced certified
    /// the seat, or a node clone's, or the seat holds no event.
    PersonalRoom { writer: WriterId },
    /// The purge act at `act` of this node has a scope, and the scope
    /// covers events that would be reinstated; none for a scope that does
    /// not read, of which that cannot be told (ADM-07).
    PurgedHere { act: Address, scope: Option<Scope> },
    /// The run named `run` is quarantined here by that name alone, which
    /// `writer`, its writer in the copy, does not keep once reinstated.
    QuarantinedRun { run: String, writer: WriterId },
    /// The event at `citing`, which would be reinstated, cites the one at
    /// `cited` of the copy, which this node neither holds nor would
    /// reinstate, as its segment is refused. The home would not pass
    /// [`verify`](crate::verify::verify) with it, as a backup restore has
    /// to leave it (ADM-06): each head an event cites has to name an event
    /// held, by its hash.
    CitesLackingEvent { citing: Address, cited: Address },
    /// `writer` shares its search index slot with `with`, and the index
    /// holds the events of one of the two alone. No requirement names this
    /// limit of the index: it is the backup restore's own choice to fail
    /// closed, as the other writer's text would go unindexed (REC-11).
    SharedIndexSlot { writer: WriterId, with: WriterId },
}

impl Refusal {
    /// The cause as the audit entry's detail names it.
    #[must_use]
    pub fn detail(&self) -> &'static str {
        match self {
            Self::QuarantineInForce { .. } => {
                "refused: a quarantine in force in the copy is not held here"
            }
            Self::PurgedInTheCopy { .. } => {
                "refused: a tombstone of the copy names content this node still holds"
            }
            Self::OtherSeat { .. } => {
                "refused: the copy holds another seat certificate for a writer held here"
            }
            Self::PersonalRoom { .. } => {
                "refused: the copy holds more of this node's personal room than this node"
            }
            Self::PurgedHere { scope: Some(_), .. } => {
                "refused: a purge act of this node covers events of the copy"
            }
            Self::PurgedHere { scope: None, .. } => {
                "refused: a purge act of this node has a scope that does not read"
            }
            Self::QuarantinedRun { .. } => {
                "refused: a run of the copy is quarantined here by its name alone"
            }
            Self::CitesLackingEvent { .. } => {
                "refused: an event of the copy cites one this node would not hold"
            }
            Self::SharedIndexSlot { .. } => {
                "refused: the search index holds the events of only one of two writers"
            }
        }
    }

    /// The writer, range or event the audit entry's key names.
    #[must_use]
    pub fn key(&self) -> Option<String> {
        Some(match self {
            Self::QuarantineInForce { act } | Self::PurgedHere { act, .. } => act.to_string(),
            Self::CitesLackingEvent { cited, .. } => cited.to_string(),
            Self::PurgedInTheCopy {
                writer,
                first,
                last,
                ..
            } => format!("{writer}:{first}-{last}"),
            Self::OtherSeat { writer }
            | Self::PersonalRoom { writer }
            | Self::QuarantinedRun { writer, .. }
            | Self::SharedIndexSlot { writer, .. } => writer.to_string(),
        })
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QuarantineInForce { act } => write!(
                f,
                "the copy holds a quarantine in force, added at {act}, that this node does not \
                 hold: it has to stay in force, and this parinn cannot carry it over yet"
            ),
            Self::PurgedInTheCopy {
                writer,
                first,
                last,
                author,
            } => {
                let range = format!("{writer}:{first}-{last}");
                let asked = match author {
                    None => format!("--range {range} first, which cannot be undone"),
                    Some(seat) => format!(
                        "--author {seat} first, as an act is in it, which cannot be \
                         undone and erases everything that seat wrote here, pin texts included, \
                         not {range} alone"
                    ),
                };
                write!(
                    f,
                    "a tombstone of the copy claims a purge of {range}, whose content this \
                     node still holds: that is the copy's word and no proof that you took that \
                     purge, so only if you did, run parinn purge {asked}"
                )
            }
            Self::OtherSeat { writer } => write!(
                f,
                "the copy holds another seat certificate for writer {writer} than this node"
            ),
            Self::PersonalRoom { writer } => write!(
                f,
                "the copy holds more of writer {writer} than this node, in this node's personal \
                 room: this parinn cannot reinstate it yet"
            ),
            Self::PurgedHere {
                act,
                scope: Some(scope),
            } => {
                let scope = scope.describe();
                write!(
                    f,
                    "the purge act at {act} of this node, of scope {scope}, covers events this \
                     backup restore would reinstate: run parinn purge --{scope} where the copy \
                     was taken, then take a new backup there"
                )
            }
            Self::PurgedHere { act, scope: None } => write!(
                f,
                "the purge act at {act} of this node has a scope this parinn does not read, so \
                 it cannot tell whether it covers events of the copy"
            ),
            Self::QuarantinedRun { run, writer } => write!(
                f,
                "run {run} is quarantined here by its name, which its writer {writer} does not \
                 keep once reinstated: run parinn quarantine add --writer {writer} --reason TEXT \
                 first"
            ),
            Self::CitesLackingEvent { citing, cited } => write!(
                f,
                "event {citing} of the copy cites event {cited}, which this node neither holds \
                 nor would reinstate, so its record would not pass verify: to recall what the \
                 copy holds, make this backup restore in a new home: PARINN_HOME names its \
                 directory"
            ),
            Self::SharedIndexSlot { writer, with } => write!(
                f,
                "the search index can hold the events of only one of writer {writer} of the \
                 copy and writer {with}: this parinn cannot reinstate writer {writer}"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
