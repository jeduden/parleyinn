//! Why a recall tool returns no envelope (RCL-04, I6). The agent hears
//! fixed text either way: what is wrong with its call, or what could not
//! be read. A failed read keeps its cause beside that text, never in it,
//! and [`Server::answer`] notes it for the caller to log, count and
//! audit (OPS-01), once for the call. `?` alone makes no refusal of a
//! read's error: [`unread`] does, and keeps its cause.

use std::fmt::Display;

use crate::{Note, Server};

/// What a recall tool could not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The search index: the index search itself failed.
    SearchIndex,
    /// The quarantine set, without which no event may be returned
    /// (RCL-06).
    QuarantineSet,
    /// The record, for whatever the call asked.
    Record,
    /// The record at an address the call asked for: another may still
    /// be read.
    RecordAtAddress,
}

impl Unread {
    /// The fixed text the call is refused with.
    #[must_use]
    pub fn refusal(self) -> &'static str {
        match self {
            Self::SearchIndex => "the search index cannot be read: run parinn verify",
            Self::QuarantineSet => "the quarantine set cannot be read: run parinn verify",
            Self::Record => "the record cannot be read: run parinn verify",
            Self::RecordAtAddress => "the record cannot be read at this address: run parinn verify",
        }
    }
}

/// Why a call is refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Fixed text, naming at most an address it renders anew.
    Text(String),
    /// A read failed: what could not be read, and why, which only the
    /// log is told.
    Unread { what: Unread, cause: String },
}

impl From<&'static str> for Refusal {
    fn from(text: &'static str) -> Self {
        Self::Text(text.to_owned())
    }
}

/// Makes the error of a read the refusal of its call: `what` could not
/// be read, and the error says why.
pub(crate) fn unread<E: Display>(what: Unread) -> impl FnOnce(E) -> Refusal {
    move |e| Refusal::Unread {
        what,
        cause: e.to_string(),
    }
}

impl Refusal {
    /// Why, as the log tells it: the cause of a failed read, else the
    /// fixed text.
    pub(crate) fn into_cause(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Unread { cause, .. } => cause,
        }
    }
}

impl Server {
    /// The fixed text `tool` answers a refused call with. A failed read
    /// is noted here and nowhere else, so a failed call leaves one note
    /// of it (I6).
    pub(crate) fn answer(&self, tool: &'static str, refusal: Refusal) -> String {
        match refusal {
            Refusal::Text(text) => text,
            Refusal::Unread { what, cause } => {
                let note = Note::Unread { tool, what, cause };
                self.notes.borrow_mut().push(note);

                what.refusal().to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests;
