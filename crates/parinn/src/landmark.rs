//! `parinn landmark list [--json]` (LMK-01): the spans of the runs this
//! node records, each an address range with what started it and whether
//! it is closed, derived from the record on every call. It shows
//! structural fields alone, never a line's text; landmarks join it with
//! LMK-02.

use std::io::Write;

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
    let spans = match spans(&home.store()) {
        Ok(spans) => spans,
        Err(e) => return store_failed(ctx, "landmark list", &e, stderr),
    };

    written(writeln!(stdout, "{}", shown(&spans, as_json)), stderr)
}

/// The spans of the store at `path`.
fn spans(path: &std::path::Path) -> Result<Vec<Span>, StoreError> {
    let store = Store::open(path)?;

    Ok(derive(&run_end::logs(&store)?, &run_end::recorded(&store)?))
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
