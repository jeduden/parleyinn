//! Ingest by the harness session's MCP server as the harness appends
//! (REC-13): each complete line past a transcript's ingest position goes
//! to its run's run seat, whose key the server mints and keeps in its
//! memory alone (SEC-10), certified by the device key as a run seat and
//! no ingest seat, so its events derive origin `witnessed` (PRV-13).
//!
//! - A line still being written, with no line break yet, waits for the
//!   next read.
//! - A held hook observation of the transcript's harness session goes to
//!   the main run's run seat at the offset where its hook fired (REC-19).
//! - A witnessed line is never a repeat reference: one whose `uuid`
//!   another transcript's event recorded is its own event, counted for
//!   the caller to audit, and refused when that event was purged. A
//!   fork's line no event holds yet is held for a transcript another
//!   MCP server holds a session binding for, and goes at once, counted,
//!   into its own run's run seat when none does (REC-04).
//! - An append another ingest got ahead of is refused in its transaction
//!   ([`store::StoreError::PositionMoved`]); the next read goes on from
//!   where that one left off (REC-06).

use std::collections::BTreeMap;
use std::path::Path;

use administration::AdminError;
use administration::home::Home;
use administration::join::{self, Ask, JoinedSeat};
use administration::node::Node;
use key::random::Entropy;
use key::signing::SeatKey;
use record::id::{RoomId, SeatId, WriterId};
use redaction::Redactor;
use store::{Position, Store};

use crate::observed::Observed;
use crate::run::{Defaults, RunKey};
use crate::survey::Survey;
use crate::{IngestError, Ingested, Inputs, read, reading};

/// The run seats of the runs one MCP server serves, each key held here
/// alone: never written to the key store, a file, a log or any output
/// (SEC-10). A key is lost with the server, so a run it serves again
/// after a restart goes on in a new run seat.
#[derive(Default)]
pub struct RunSeats {
    /// Each run's seat in the personal room.
    seats: BTreeMap<RunKey, SeatKey>,
    /// The key of the seat each run joined another room with, and that
    /// seat (LANE-23). They are here for the keys, no table of a run's
    /// seats: those derive from the record. A server that starts again
    /// holds no key of an earlier run seat, so no ask for one adds a second
    /// seat: the run goes on on a new run seat, and joins again only on an
    /// ask naming that one, and its subagents under it.
    joined: BTreeMap<(RunKey, RoomId), (SeatKey, JoinedSeat)>,
}

impl std::fmt::Debug for RunSeats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The runs alone; a key never reaches any output.
        f.debug_list().entries(self.seats.keys()).finish()
    }
}

impl RunSeats {
    /// Whether a run's seat in the personal room `personal_room` is
    /// `seat`, its key held here.
    #[must_use]
    pub fn holds(&self, personal_room: RoomId, seat: SeatId) -> bool {
        self.run_of(personal_room, seat).is_some()
    }

    /// The run whose seat in the personal room `personal_room` is `seat`,
    /// if its key is held here.
    fn run_of(&self, personal_room: RoomId, seat: SeatId) -> Option<&RunKey> {
        self.seats
            .iter()
            .find(|(_, key)| SeatId::derive(&personal_room, key.public().as_bytes()) == seat)
            .map(|(run, _)| run)
    }

    /// Joins the run whose run seat `ask` names to the room it names
    /// (LANE-23): with a new seat key, held here alone from then on, whose
    /// seat certificate, join request and join `store` records at once.
    /// None when this server holds the key of no such run seat, or when
    /// the run joined the room already.
    ///
    /// # Errors
    ///
    /// Fails, recording nothing, when the key cannot be minted or the
    /// store fails.
    pub fn join(
        &mut self,
        store: &mut Store,
        node: &Node,
        ask: &Ask,
        entropy: &mut dyn Entropy,
    ) -> Result<Option<JoinedSeat>, IngestError> {
        let run = self.run_of(node.personal_room(), ask.personal_room_seat);
        let Some((run, writer)) = run.and_then(|run| Some((run.clone(), self.writer(run)?))) else {
            return Ok(None);
        };

        self.join_once((run, ask.room), entropy, |key, entropy| {
            join::record(store, node, key, writer, ask, entropy)
        })
    }

    /// Each subagent's run whose run seat is held here, with each room the
    /// main run of its harness session joined with a key held here and it
    /// has not joined yet: the joins [`join_under`](Self::join_under)
    /// records (LANE-23).
    #[must_use]
    pub fn subagents_to_join(&self) -> Vec<(RunKey, RoomId)> {
        let mut found = Vec::new();
        // No run's main run is a subagent's, and a main run that joined is
        // among those that have.
        for (main, room) in self.joined.keys() {
            let of_main = self.seats.keys().filter(|run| run.main_run() == *main);
            let places = of_main.map(|run| (run.clone(), *room));
            found.extend(places.filter(|place| !self.joined.contains_key(place)));
        }

        found
    }

    /// Joins `run`, a subagent's, to `room` under the join of its harness
    /// session's main run (LANE-23): with a new seat key, held here alone
    /// from then on, whose seat certificate and join `store` records at
    /// once. None when this server holds no run seat of `run`, when the
    /// main run joined no such room here, or when `run` joined it already.
    ///
    /// # Errors
    ///
    /// Fails, recording nothing, when the key cannot be minted or the
    /// store fails.
    pub fn join_under(
        &mut self,
        store: &mut Store,
        node: &Node,
        run: &RunKey,
        room: RoomId,
        entropy: &mut dyn Entropy,
    ) -> Result<Option<JoinedSeat>, IngestError> {
        let main = self.joined.get(&(run.main_run(), room));
        let Some((own, (_, main))) = self.seats.get(run).zip(main) else {
            return Ok(None);
        };
        let own = SeatId::derive(&node.personal_room(), own.public().as_bytes());
        let main = *main;

        self.join_once((run.clone(), room), entropy, |key, entropy| {
            join::record_under(store, node, key, &main, own, entropy)
        })
    }

    /// Joins the run and room of `place` with a new seat key, held here
    /// alone from then on, as `record` records it; none when that run
    /// joined that room already.
    fn join_once(
        &mut self,
        place: (RunKey, RoomId),
        entropy: &mut dyn Entropy,
        record: impl FnOnce(&SeatKey, &mut dyn Entropy) -> Result<JoinedSeat, AdminError>,
    ) -> Result<Option<JoinedSeat>, IngestError> {
        if self.joined.contains_key(&place) {
            return Ok(None);
        }
        let key = SeatKey::mint(entropy).map_err(IngestError::Key)?;
        let joined = record(&key, entropy).map_err(IngestError::Admin)?;
        self.joined.insert(place, (key, joined));

        Ok(Some(joined))
    }

    /// The writer of the run seat `run` holds here, if it holds one.
    #[must_use]
    pub fn writer(&self, run: &RunKey) -> Option<WriterId> {
        self.seats
            .get(run)
            .map(|key| WriterId::derive(key.public().as_bytes()))
    }

    /// How many runs have a run seat here. No run's is let go or replaced
    /// while the server runs, so a new one alone changes this.
    #[must_use]
    pub fn count(&self) -> usize {
        self.seats.len()
    }

    /// Each run with a run seat here, and its writer.
    #[must_use]
    pub fn runs(&self) -> Vec<(RunKey, WriterId)> {
        self.seats
            .keys()
            .filter_map(|run| Some((run.clone(), self.writer(run)?)))
            .collect()
    }

    /// The writer of `run`'s run seat: one held here, or a new one
    /// minted in memory and certified by `node`'s device key as a run
    /// seat and no ingest seat, recorded in `store`.
    ///
    /// # Errors
    ///
    /// Fails when the key cannot be minted or the store fails.
    pub(crate) fn ensure(
        &mut self,
        store: &mut Store,
        node: &Node,
        run: &RunKey,
        entropy: &mut dyn Entropy,
    ) -> Result<WriterId, IngestError> {
        if let Some(writer) = self.writer(run) {
            return Ok(writer);
        }
        let key = SeatKey::mint(entropy).map_err(IngestError::Key)?;
        let seat = node
            .certify_run_seat(store, &key, entropy)
            .map_err(IngestError::Admin)?;
        self.seats.insert(run.clone(), key);

        Ok(seat.writer)
    }
}

/// Ingests what the transcript source at `path`, a path resolved within
/// the allowed roots, gained past its ingest position, into the node in
/// `home`, each run in its run seat in `seats`: each complete line,
/// redacted by `redactor` and the harness account identifiers the
/// transcript names, and the held hook observations of its harness
/// session, at the offset where each hook fired. `limit`, when given,
/// stops it at that many lines of the transcript: a development build's
/// seam for the tests, never set in a release build.
///
/// The deadline, or any other reason to stop, is looked at between the
/// pieces it reads. Once it has `passed`, a read that is still finding
/// where to go on fails, and one that records stops after a window as if
/// the lines ended there ([`Ingested::cut`]), so what that window told is
/// still reported. The next ingest goes on from the position it left. A
/// read that comes to a new line before the deadline records that window,
/// so reads cut again and again still get through a transcript.
///
/// None when it gained nothing: no complete line past its position and
/// no hook observation held for it, so no run seat starts for nothing.
///
/// # Errors
///
/// As [`crate::ingest_with`], [`IngestError::DeadlinePassed`], and
/// [`IngestError::Partial`] holding [`store::StoreError::PositionMoved`]
/// when another ingest got ahead. A transcript not found at first fails as
/// [`IngestError::Read`], one that disappears after that as
/// [`IngestError::Gone`].
#[expect(
    clippy::too_many_arguments,
    reason = "what to read, how, into which seats, and the two ways to stop it early"
)]
pub fn ingest_live(
    home: &Home,
    path: &Path,
    redactor: &Redactor,
    inputs: &Inputs,
    seats: &mut RunSeats,
    limit: Option<usize>,
    entropy: &mut dyn Entropy,
    passed: &dyn Fn() -> bool,
) -> Result<Option<Ingested>, IngestError> {
    let failed = |source| IngestError::Read {
        path: path.to_path_buf(),
        source,
    };
    let complete = read::complete_end(path, limit).map_err(failed)?;
    let mut ingest_gained = || {
        if !gained(home, path, complete, passed)? {
            return Ok(None);
        }
        let survey = Survey::of(path, inputs.window(), complete, passed)?;

        reading::ingest(
            home,
            &survey,
            redactor,
            inputs,
            &mut reading::Recorder::Live(seats),
            entropy,
            passed,
        )
        .map(Some)
    };

    ingest_gained().map_err(IngestError::once_found)
}

/// Whether the transcript source at `path`, whose complete lines take
/// `complete` bytes, gained a line past its
/// ingest position, was rewritten, or holds a hook observation not yet
/// in the record.
fn gained(
    home: &Home,
    path: &Path,
    complete: u64,
    passed: &dyn Fn() -> bool,
) -> Result<bool, IngestError> {
    home.create().map_err(IngestError::Admin)?;
    let store = Store::open(&home.store())?;
    let source = store.source(&path.to_string_lossy())?;
    let position = source
        .as_ref()
        .map_or_else(Position::start, |s| s.position.clone());
    let session = Defaults::of(path).own();
    // An observation whose hook fired past the complete lines waits.
    let held = session.agent_id.is_none()
        && Observed::load(&store)?
            .pending(&session.harness_session)
            .iter()
            .any(|h| h.observation.offset.is_none_or(|o| o <= complete));
    // A line past the position is gain enough: the prefix is not read
    // to say so.
    if position.offset < complete {
        return Ok(true);
    }
    // A position past the complete lines is another ingest's, ahead,
    // unless what it consumed changed: a new transcript generation.
    // The bytes of each purged line count as zeros (SEC-31).
    let purged = source.as_ref().map_or(&[][..], |s| &s.purged[..]);
    let prefix = read::prefix_digest(path, position.offset, purged, passed)?;
    let rewritten = prefix != Some(position.prefix);

    Ok(rewritten || (held && position.offset == complete))
}

#[cfg(test)]
mod tests;
