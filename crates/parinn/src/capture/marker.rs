//! What an MCP server's start marker names, each on a line of its own:
//! the transcripts its server ingests, for `parinn verify` and the other
//! servers (ADM-09, REC-04), and the run seats whose keys it holds, for
//! `parinn run join`: no other server can record those runs' joins
//! (LANE-23, SEC-10).

use std::path::PathBuf;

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
        for line in text.lines() {
            let writer = line.strip_prefix(RUN_SEAT).map(WriterId::parse);
            match writer {
                Some(Ok(writer)) => named.run_seats.push(writer),
                _ => named.transcripts.push(PathBuf::from(line)),
            }
        }

        named
    }

    /// The text of a start marker naming this. A transcript whose path
    /// holds a line break is left out: its lines would name others.
    pub(super) fn text(&self) -> String {
        let transcripts = self.transcripts.iter().map(|t| t.display().to_string());
        let named = transcripts.filter(|path| !path.contains('\n'));
        let run_seats = self.run_seats.iter().map(|w| format!("{RUN_SEAT}{w}"));

        named.chain(run_seats).map(|line| line + "\n").collect()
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

#[cfg(test)]
pub(super) mod tests;
