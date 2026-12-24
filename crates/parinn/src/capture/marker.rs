//! What an MCP server's start marker names, each on a line of its own:
//! the transcripts its server ingests, for `parinn verify` and the other
//! servers (ADM-09, REC-04), and the run seats whose keys it holds, for
//! `parinn run join`: no other server can record those runs' joins
//! (LANE-23, SEC-10).

use std::path::{Path, PathBuf};

use record::id::WriterId;

/// What the line of a run seat begins with, before its writer's id. A
/// transcript's line is an absolute path, so it never begins so.
const RUN_SEAT: &str = "run-seat writer ";

/// What a start marker names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) transcripts: Vec<PathBuf>,
    /// The writer of each run seat.
    pub(crate) run_seats: Vec<WriterId>,
}

impl Named {
    /// What the start marker holding `text` names.
    pub(super) fn read(text: &str) -> Self {
        let mut named = Self::default();
        for line in text.split_terminator('\n') {
            let writer = line.strip_prefix(RUN_SEAT).map(WriterId::parse);
            match writer {
                Some(Ok(writer)) => named.run_seats.push(writer),
                _ => named.transcripts.push(PathBuf::from(on_lines(line))),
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
        } = other;

        transcripts.iter().all(|t| self.transcripts.contains(t))
            && run_seats.iter().all(|w| self.run_seats.contains(w))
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
