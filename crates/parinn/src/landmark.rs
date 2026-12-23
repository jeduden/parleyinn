//! `parinn landmark list [--json]` (LMK-01): the spans of the runs this
//! node records, each an address range with what started it and whether
//! it is closed, derived from the record on every call. It shows
//! structural fields alone, never a line's text; landmarks join it with
//! LMK-02.

use std::io::Write;

use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use ingest::run_end;
use ingest::spans::{Span, derive};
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
    let (spans, unread) = match spans(&store, &node) {
        Ok(read) => read,
        Err(e) => return store_failed(ctx, "landmark list", &e, stderr),
    };
    for _ in 0..unread {
        crate::logged(
            "audit an unread run end",
            ctx.audit(&Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::RunEndUnread,
                operation: "landmark list",
                detail: "a recorded run end does not read and closes no span",
            }),
        );
    }
    if unread > 0 {
        let _ = writeln!(
            stderr,
            "parinn landmark list: {unread} recorded run ends do not read and close no span"
        );
    }

    written(writeln!(stdout, "{}", shown(&spans, as_json)), stderr)
}

/// The spans of the runs `node` records itself, and how many of its run
/// ends do not read.
fn spans(store: &Store, node: &Node) -> Result<(Vec<Span>, usize), StoreError> {
    let logs = run_end::logs(store, &node.device().public())?;
    let held = run_end::recorded(store, node.device_writer())?;

    Ok((derive(&logs, &held.ends), held.unread))
}

/// The list as printed: one object, or a line for each span.
fn shown(spans: &[Span], as_json: bool) -> String {
    let address = |span: &Span, seq| Address::new(span.writer, seq).to_string();
    if as_json {
        let spans: Vec<_> = spans
            .iter()
            .map(|s| {
                json!({
                    "run": s.run.name(),
                    "writer": s.writer.to_string(),
                    "from": address(s, s.from),
                    "to": address(s, s.to),
                    "start": s.start.as_str(),
                    "closed": s.closed,
                })
            })
            .collect();
        return json!({"spans": spans}).to_string();
    }
    if spans.is_empty() {
        return "no span is recorded".to_owned();
    }

    spans
        .iter()
        .map(|s| {
            format!(
                "{} {}-{} {} {}",
                crate::event::safe(&s.run.name()),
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
