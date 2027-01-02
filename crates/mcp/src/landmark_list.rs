//! `landmark_list` (§9.2, LMK-02): the landmarks of the closed spans the
//! call's recall scope reaches, each run's newest first, in an envelope
//! marked structural. A landmark holds structural fields alone, so the
//! envelope holds no item (RCL-04). The server asks [`Landmarks`] for
//! them, as it reads no transcript line itself, and stops at [`CAP`] with
//! a cursor.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use administration::quarantine::Quarantine;
use envelope::{Envelope, Landmark, Structural, tokens};
pub use envelope::{Names, StructuralHeadline};
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::Value;
use store::Store;

use crate::cursor::{BAD_CURSOR, Cursor};
use crate::expand::shown_range;
use crate::item::run_of;
use crate::refusal::{Refusal, unread};
use crate::scope::Scope;
use crate::{Note, Served, Server, Unread};

/// The most estimated model tokens one call returns (§9.2).
pub const CAP: u64 = 4_000;

const TOOL: &str = "landmark_list";
const BAD_TIER: &str = "the tier is not a short word";

/// The one tier there is until landmarks roll up (LMK-05).
const FINEST: &str = "T0";

/// A closed span and what its landmark says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedSpan {
    pub writer: WriterId,
    pub from: Seq,
    pub to: Seq,
    pub headline: StructuralHeadline,
}

/// Why no landmark could be read.
#[derive(Debug)]
pub enum LandmarksError {
    /// The deadline passed first.
    TimedOut,
    /// No closed span holds the address to go on from.
    NoSuchSpan,
    /// The record does not read: why, for the log alone.
    Unread(Box<dyn Error + Send + Sync>),
}

impl Display for LandmarksError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut => f.write_str("the deadline passed"),
            Self::NoSuchSpan => f.write_str("no closed span holds the address"),
            Self::Unread(cause) => write!(f, "the landmarks do not read: {cause}"),
        }
    }
}

impl Error for LandmarksError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unread(cause) => Some(&**cause),
            Self::TimedOut | Self::NoSuchSpan => None,
        }
    }
}

/// What reads the landmarks of the record.
pub trait Landmarks {
    /// Starts the deadline of one call, and tells from then on whether it
    /// has passed (ENG-03).
    fn deadline(&self) -> Box<dyn Fn() -> bool>;

    /// Hands `take` the closed spans of the runs the writers of `record`
    /// record in its store, each run's newest first, until it returns false. It begins with the span
    /// that holds `from`, where given. An event `quarantine` holds only
    /// counts (LMK-04).
    ///
    /// # Errors
    ///
    /// Fails when the deadline has `passed` before the record is read, or
    /// it cannot be read, or no span holds `from`.
    fn read(
        &self,
        record: (&Store, &BTreeSet<WriterId>),
        from: Option<Address>,
        quarantine: &Quarantine<'_>,
        take: &mut dyn FnMut(ClosedSpan) -> bool,
        passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError>;
}

/// What a server given no reader of landmarks asks: its calls are refused
/// and noted, never answered as if the record held none (I6).
pub(crate) struct NoReader;

impl Landmarks for NoReader {
    fn deadline(&self) -> Box<dyn Fn() -> bool> {
        Box::new(|| false)
    }

    fn read(
        &self,
        _record: (&Store, &BTreeSet<WriterId>),
        _from: Option<Address>,
        _quarantine: &Quarantine<'_>,
        _take: &mut dyn FnMut(ClosedSpan) -> bool,
        _passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        let none = "this server was given no reader of landmarks";

        Err(LandmarksError::Unread(none.into()))
    }
}

/// What a call has gathered within its cap.
struct Listing {
    left: u64,
    landmarks: Vec<Landmark>,
    /// The first span that did not fit.
    next: Option<Cursor>,
}

impl Listing {
    fn new() -> Self {
        Self {
            left: CAP.saturating_sub(tokens::estimate(
                &enveloped(Vec::new(), Some(longest())).render(),
            )),
            landmarks: Vec::new(),
            next: None,
        }
    }

    /// Takes `landmark` if it fits, and the first whatever it costs, so a
    /// call makes progress: LMK-02's limits keep each within the cap.
    fn take(&mut self, landmark: Landmark) -> bool {
        let cost = landmark.tokens();
        if cost > self.left && !self.landmarks.is_empty() {
            return false;
        }
        self.left = self.left.saturating_sub(cost);
        self.landmarks.push(landmark);

        true
    }
}

/// The cursor text that costs the most model tokens.
fn longest() -> String {
    "0a".repeat(Cursor::LONGEST)
}

fn enveloped(landmarks: Vec<Landmark>, next_cursor: Option<String>) -> Envelope {
    Envelope {
        structural: Some(Structural::Landmarks(landmarks)),
        truncated: next_cursor.is_some(),
        next_cursor,
        ..Envelope::default()
    }
}

/// Whether the tier `arguments` name holds landmarks: the finest does,
/// named or not.
fn finest(arguments: &Value) -> Result<bool, &'static str> {
    match &arguments["tier"] {
        Value::Null => Ok(true),
        Value::String(tier)
            if tier.len() <= 16 && tier.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            Ok(tier.eq_ignore_ascii_case(FINEST))
        }
        _ => Err(BAD_TIER),
    }
}

impl Server {
    /// `landmark_list`: the landmarks of the scope, in the envelope.
    pub(crate) fn landmark_list(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> Result<Served, Refusal> {
        // What the call reads before the landmarks counts against it too.
        let passed = self.landmarks.deadline();
        let finest = finest(arguments)?;
        let from = match &arguments["cursor"] {
            Value::Null => None,
            Value::String(text) => Some(Cursor::decode(text)?),
            _ => return Err(BAD_CURSOR.into()),
        };
        let scope = self.scope_of(arguments, run, TOOL)?;
        self.note_extended(TOOL, &scope);
        let listing = if finest {
            self.listing(&scope, from, &passed)?
        } else {
            self.quarantine()?;
            Listing::new()
        };
        if listing.next.is_some() {
            self.notes.borrow_mut().push(Note::Truncated(TOOL));
        }

        Ok(Served {
            envelope: enveloped(listing.landmarks, listing.next.map(|c| c.encode())),
            scope: Some(scope.name),
        })
    }

    /// The landmarks `scope` reaches, from where `from` stopped, unless
    /// the deadline has `passed`.
    fn listing(
        &self,
        scope: &Scope,
        from: Option<Cursor>,
        passed: &dyn Fn() -> bool,
    ) -> Result<Listing, Refusal> {
        let quarantine = self.quarantine()?;
        let seats = self.store.seats().map_err(unread(Unread::Record))?;
        let rooms: BTreeMap<WriterId, RoomId> = seats
            .iter()
            .filter(|seat| scope.covers(seat.writer, seat.room))
            .map(|seat| (seat.writer, seat.room))
            .collect();
        let writers = rooms.keys().copied().collect();
        let mut listing = Listing::new();
        let from = from.map(|c| Address::new(c.writer, c.seq));
        let mut take = |span: ClosedSpan| {
            let Some(room) = rooms.get(&span.writer) else {
                return true;
            };
            let fits = listing.take(Landmark {
                address_range: shown_range((*room, span.writer, None), span.from, span.to),
                run: run_of(scope, span.writer),
                headline: span.headline,
            });
            if !fits {
                listing.next = Some(Cursor {
                    writer: span.writer,
                    seq: span.from,
                    offset: 0,
                    to: span.to,
                });
            }
            fits
        };
        let record = (&self.store, &writers);
        let read = self
            .landmarks
            .read(record, from, &quarantine, &mut take, passed);
        match read {
            Ok(()) => Ok(listing),
            Err(LandmarksError::NoSuchSpan) => Err(BAD_CURSOR.into()),
            Err(e @ LandmarksError::TimedOut) => Err(unread(Unread::LandmarksInTime)(e)),
            Err(LandmarksError::Unread(cause)) => Err(unread(Unread::Record)(cause)),
        }
    }
}

#[cfg(test)]
mod tests;
