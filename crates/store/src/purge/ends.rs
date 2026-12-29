//! Where each writer's events stop being ones this parinn reads: at its
//! first segment of an unsupported format version (REC-21). What walks
//! the rows of many writers tells by it which to count unread.

use std::collections::BTreeMap;

use record::id::{Address, WriterId};
use rusqlite::Connection;

use crate::{segment, seq_of, sql};

/// The seq each writer's first segment of an unsupported version starts
/// at, looked up once a writer.
#[derive(Debug, Default)]
pub(super) struct Ends(BTreeMap<WriterId, i64>);

impl Ends {
    /// The address of the event whose row gives `writer` and `seq`; none
    /// when either does not convert, which is a damaged row and never a
    /// failure of SQLite, or when it lies in a segment of an unsupported
    /// format version or after one.
    pub(super) fn supported(
        &mut self,
        conn: &Connection,
        writer: rusqlite::Result<String>,
        seq: rusqlite::Result<i64>,
    ) -> rusqlite::Result<Option<Address>> {
        let writer = writer.ok().and_then(|w| WriterId::parse(&w).ok());
        let Some((writer, seq)) = writer.zip(seq.ok().and_then(seq_of)) else {
            return Ok(None);
        };
        let end = match self.0.get(&writer) {
            Some(end) => *end,
            None => {
                let end = match segment::unsupported(conn, writer)? {
                    None => i64::MAX,
                    Some(Ok(segment)) => sql(segment.first),
                    Some(Err(_)) => 0,
                };
                self.0.insert(writer, end);
                end
            }
        };

        Ok((sql(seq) < end).then(|| Address::new(writer, seq)))
    }
}

#[cfg(test)]
mod tests;
