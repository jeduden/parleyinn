//! `parinn landmark list [--json]` (LMK-01): the spans of the runs this
//! node records, each an address range with what started it and whether
//! it is closed, derived from the record on every call. It shows
//! structural fields alone, never a line's text, and leaves out each span
//! that holds a quarantined event (SEC-12), counting it; landmarks join
//! it with LMK-02.

use std::io::Write;

use administration::AdminError;
use administration::node::Node;
use administration::origin::DeviceKeys;
use administration::quarantine::Quarantine;
use audit::entry::{Counter, Kind, Occurrence};
use ingest::run_end;
use ingest::spans::Span;
use record::id::Address;
use serde_json::json;
use store::{Store, StoreError};

use crate::{Context, EXIT_USAGE, failed, json_flag, store_failed, written};

/// `parinn landmark ...`.
pub(crate) fn landmark(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    if args.next().as_deref() != Some("list") {
        let _ = writeln!(stderr, "parinn landmark: want list");
        return EXIT_USAGE;
    }
    let Some(as_json) = json_flag("landmark list", args, stderr) else {
        return EXIT_USAGE;
    };
    let home = match ctx.home() {
        Ok(home) => home,
        Err(e) => return failed("landmark list", &e, stderr),
    };
    if !home.store().exists() {
        let none = format!("no store at {}", home.store().display());
        return failed("landmark list", &none, stderr);
    }
    let store = match Store::open(&home.store()) {
        Ok(store) => store,
        Err(e) => return store_failed(ctx, "landmark list", &e, stderr),
    };
    let node = match Node::find(&home, &store) {
        Ok(node) => node,
        Err(e) => return failed("landmark list", &e, stderr),
    };
    let listed = match listed(&store, &node) {
        Ok(read) => read,
        Err(ReadError::Store(e)) => return store_failed(ctx, "landmark list", &e, stderr),
        Err(ReadError::Admin(e)) => return failed("landmark list", &e, stderr),
    };
    for _ in 0..listed.unread {
        let audited = ctx.audit(&Occurrence::Degraded {
            kind: Kind::Dropped,
            counter: Counter::RunEndUnread,
            operation: "landmark list",
            detail: "a recorded run end does not read and closes no span",
        });
        if let Err(e) = audited {
            let _ = writeln!(stderr, "parinn landmark list: audit an unread run end: {e}");
        }
    }
    for (count, what) in [
        (
            listed.unread,
            "recorded run ends do not read and close no span",
        ),
        (
            listed.quarantined,
            "spans left out, holding quarantined events",
        ),
        (
            listed.purged,
            "purged transcript lines start and name no span",
        ),
    ] {
        if count > 0 {
            let _ = writeln!(stderr, "parinn landmark list: {count} {what}");
        }
    }

    written(writeln!(stdout, "{}", shown(&listed, as_json)), stderr)
}

/// What the list shows, and what it leaves out or cannot read.
struct Listed {
    spans: Vec<Span>,
    /// Recorded run ends that did not read.
    unread: usize,
    /// Spans left out for holding a quarantined event.
    quarantined: usize,
    /// Transcript lines a purge erased, whose marks are gone.
    purged: usize,
}

/// Why the record could not be listed.
enum ReadError {
    Store(StoreError),
    Admin(AdminError),
}

impl From<StoreError> for ReadError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<AdminError> for ReadError {
    fn from(e: AdminError) -> Self {
        Self::Admin(e)
    }
}

/// The spans of the runs `node` records itself, but those holding a
/// quarantined event.
fn listed(store: &Store, node: &Node) -> Result<Listed, ReadError> {
    let keys = DeviceKeys::load(store, &node.device().public())?;
    let held = run_end::recorded(store, &keys)?;
    let read = run_end::spans(store, &keys, &held.ends)?;
    let quarantine = Quarantine::load(store, node.personal_room())?;
    let total = read.spans.len();
    let spans = if quarantine.set().is_empty() {
        read.spans
    } else {
        unquarantined(read.spans, &quarantine)?
    };

    Ok(Listed {
        quarantined: total - spans.len(),
        spans,
        unread: held.unread,
        purged: read.purged,
    })
}

/// The spans of `spans` that hold no event `quarantine` does.
fn unquarantined(spans: Vec<Span>, quarantine: &Quarantine<'_>) -> Result<Vec<Span>, AdminError> {
    let mut kept = Vec::new();
    'spans: for span in spans {
        let seqs = std::iter::successors(Some(span.from), |s| s.next());
        for seq in seqs.take_while(|s| *s <= span.to) {
            if quarantine.holds(Address::new(span.writer, seq))? {
                continue 'spans;
            }
        }
        kept.push(span);
    }

    Ok(kept)
}

/// The list as printed: one object, or a line for each span.
fn shown(listed: &Listed, as_json: bool) -> String {
    let spans = &listed.spans;
    let address = |span: &Span, seq| Address::new(span.writer, seq).to_string();
    if as_json {
        let spans: Vec<_> = spans
            .iter()
            .map(|s| {
                json!({
                    "run": s.run.shown(),
                    "writer": s.writer.to_string(),
                    "from": address(s, s.from),
                    "to": address(s, s.to),
                    "start": s.start.as_str(),
                    "closed": s.closed,
                })
            })
            .collect();
        return json!({"spans": spans, "quarantined": listed.quarantined, "purged": listed.purged})
            .to_string();
    }
    if spans.is_empty() {
        let left_out = listed.quarantined + listed.purged > 0;
        let none = if left_out { "listed" } else { "recorded" };
        return format!("no span is {none}");
    }

    spans
        .iter()
        .map(|s| {
            format!(
                "{} {}-{} {} {}",
                s.run.shown(),
                address(s, s.from),
                s.to,
                s.start.as_str(),
                if s.closed { "closed" } else { "open" },
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
