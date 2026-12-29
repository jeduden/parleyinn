//! What an MCP server's start marker names, each on a line of its own:
//! the transcripts its server ingests, for `parinn verify` and the other
//! servers (ADM-09, REC-04), and the run seats whose keys it holds, for
//! `parinn run join`: no other server can record those runs' joins
//! (LANE-23, SEC-10).

use std::path::{Path, PathBuf};

use audit::entry::{Counter, Kind, Occurrence};
use record::id::WriterId;

use super::{Running, StartMarker, Unwritten};

const UNMARKED: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::StartMarkerUnwritten,
    operation: "mcp",
    detail: "the MCP server's start marker could not be written; a read a second later tries again",
};

/// What the line of a run seat begins with, before its writer's id. A
/// transcript's line is an absolute path, so it never begins so.
const RUN_SEAT: &str = "run-seat writer ";

/// What a start marker names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) transcripts: Vec<PathBuf>,
    /// The writer of each run seat.
    pub(crate) run_seats: Vec<WriterId>,
    /// How many of its lines are of a run seat but name no writer. An ask
    /// for a run none of whose run seats another line names is refused with
    /// that cause, and a listing says of a subagent without a seat that its
    /// key may be held; both are audited and counted
    /// ([`held_run_seats`](super::held_run_seats), I6). A server writes its
    /// own marker from the keys it holds, never from this.
    pub(crate) unread: usize,
}

impl Named {
    /// What the start marker holding `text` names.
    pub(super) fn read(text: &str) -> Self {
        let mut named = Self::default();
        for line in text.split_terminator('\n') {
            match line.strip_prefix(RUN_SEAT).map(WriterId::parse) {
                Some(Ok(writer)) => named.run_seats.push(writer),
                Some(Err(_)) => named.unread += 1,
                None => named.transcripts.push(PathBuf::from(on_lines(line))),
            }
        }

        named
    }

    /// The text of a start marker naming this.
    pub(super) fn text(&self) -> String {
        let transcripts = self.transcripts.iter().map(|t| on_one_line(t));
        let run_seats = self.run_seats.iter().map(|w| format!("{RUN_SEAT}{w}"));

        let lines = transcripts.chain(run_seats);
        lines.map(|line| line + "\n").collect()
    }

    /// Whether this names all that `other` does.
    pub(super) fn names_all_of(&self, other: &Self) -> bool {
        let Self {
            transcripts,
            run_seats,
            unread: _,
        } = other;

        transcripts.iter().all(|t| self.transcripts.contains(t))
            && run_seats.iter().all(|w| self.run_seats.contains(w))
    }
}

impl Running {
    /// Leaves the start marker anew unless it names each of `transcripts`
    /// and each run seat whose key this server holds already. One that
    /// cannot be written is audited, and tried again a second later (I6).
    pub(super) fn leave_start_marker(&mut self, transcripts: &[PathBuf]) {
        let run_seats = self.seats.runs().into_iter().map(|(_, writer)| writer);
        let named = Named {
            transcripts: transcripts.to_vec(),
            run_seats: run_seats.collect(),
            unread: 0,
        };
        let left = self.marker.as_ref().map(|m| &m.named);
        if left.unwrap_or(&Named::default()).names_all_of(&named) {
            return;
        }
        let now = self.now();
        if !self.unmarked.is_due(now) {
            return;
        }
        match StartMarker::leave(&self.capture.home, named, self.marker.take()) {
            Ok(marker) => {
                self.marker = Some(marker);
            }
            Err(Unwritten { old, why }) => {
                self.marker = old;
                self.unmarked.failed(now);
                let why = why.to_string();
                tracing::warn!(error = why.as_str(), "write the start marker");
                self.audit(&UNMARKED);
            }
        }
    }
}

/// `path` on one line: `%0A` stands for a line break, and `%25` for the
/// `%` of a path that holds one, so that no path names another.
fn on_one_line(path: &Path) -> String {
    let path = path.display().to_string();

    path.replace('%', "%25").replace('\n', "%0A")
}

/// The path that [`on_one_line`] wrote as `line`.
fn on_lines(line: &str) -> String {
    line.replace("%0A", "\n").replace("%25", "%")
}

#[cfg(test)]
pub(super) mod tests;
