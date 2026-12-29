//! What an audit entry says of an ingest's failures: for each its
//! cause, in fixed text, as its own text may name a path (I6, SEC-31).

use crate::IngestError;

impl IngestError {
    /// The cause of each failure of this ingest, in the order they came:
    /// what stopped it, then each beside it.
    #[must_use]
    pub fn causes(&self) -> Vec<&'static str> {
        match self {
            Self::Partial {
                source,
                other_failures,
                ..
            } => std::iter::once(&**source)
                .chain(other_failures)
                .map(Self::cause)
                .collect(),
            alone => vec![alone.cause()],
        }
    }

    /// The cause of this one failure; of one that stopped part way, what
    /// stopped it.
    #[must_use]
    pub fn cause(&self) -> &'static str {
        match self {
            Self::Read { .. } | Self::List { .. } => "a transcript could not be read",
            Self::NotUtf8(_) => "a transcript is not UTF-8",
            Self::Empty(_) => "a transcript holds no line",
            Self::Spool(_) => "the file a long transcript line waits in failed",
            Self::Changed { .. } => "a transcript changed while it was read",
            Self::Gone { .. } => "a transcript disappeared while it was read",
            Self::Redaction(_) => "a harness account identifier is too long to redact",
            Self::Key(_) => "the random source or a key failed as a transcript was ingested",
            Self::Admin(_) => "the home or the node failed as a transcript was ingested",
            Self::Store(_) => "the store failed as a transcript was ingested",
            Self::Unreported(_) => {
                "what an ingest of a transcript recorded could not be read back whole, so its entries may name fewer runs"
            }
            Self::Partial { source, .. } => source.cause(),
            Self::Waits { .. } => "a rewritten transcript waits for `parinn ingest`",
            Self::DeadlinePassed => "the deadline passed before all of a transcript was read",
        }
    }
}

#[cfg(test)]
mod tests;
