//! `parinn landmark list [--json]` (LMK-01): the spans of the runs
//! recorded under this node's device key or one it replaced (REC-24),
//! each an address range with what started it and whether it is closed,
//! derived from the record on every call. It shows structural fields
//! alone, never a line's text. A quarantine changes no span: each says
//! how many of its events are quarantined, and one that holds any shows
//! its run's name, which its lines give, as a hash (SEC-12, LMK-04). A
//! closed span shows its landmark too (LMK-02).

pub(crate) mod served;

use std::fmt;
use std::io::Write;
use std::time::Duration;

use administration::AdminError;
use administration::node::Node;
use administration::origin::DeviceKeys;
use administration::quarantine::Quarantine;
use audit::entry::{Counter, Kind, Occurrence};
use ingest::spans::Span;
use ingest::{IngestError, landmark as of_span, run_end};
use mcp::landmark_list::StructuralHeadline;
use record::id::Address;
use serde_json::json;
use store::Store;

use crate::repository_identity::deadline;
use crate::{Context, EXIT_INTEGRITY, EXIT_USAGE, failed, json_flag, store_failed, written};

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

    list(as_json, ctx, &deadline(LIST_WITHIN), stdout, stderr)
}

/// How long a listing may take (ENG-03): long enough for a store of the
/// ten million events NFR-05 asks for, on a slower machine too. As
/// extrapolated from smaller stores, those take about 200 s in all, or
/// about 260 s in all where a quarantine is counted. A principal runs it
/// by hand and can stop it sooner.
const LIST_WITHIN: Duration = Duration::from_secs(600);

/// Lists the spans, or fails and prints none once the deadline has
/// `passed`.
fn list(
    as_json: bool,
    ctx: &Context,
    passed: &dyn Fn() -> bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let home = match ctx.home() {
        Ok(home) => home,
        Err(e) => return failed("landmark list", &e, stderr),
    };
    if !home.store().exists() {
        // Counted where there is a home: none is made to count it in.
        if home.root().exists() {
            let none = "there is no record to list";
            let counter = Counter::LandmarkListFailed;
            audit_not_listed(ctx, (Kind::Rejected, counter, none), "failed", stderr);
        }
        let none = format!("no store at {}", home.store().display());
        return failed("landmark list", &none, stderr);
    }
    let store = match Store::open(&home.store()) {
        Ok(store) => store,
        Err(e) => return not_listed(ctx, &IngestError::Store(e).into(), stderr),
    };
    let node = match Node::find(&home, &store) {
        Ok(node) => node,
        Err(e) => return not_listed(ctx, &e.into(), stderr),
    };
    let listed = match listed(&store, &node, passed) {
        Ok(read) => read,
        Err(e) => return not_listed(ctx, &e, stderr),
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
    if listed.unread > 0 {
        let _ = writeln!(
            stderr,
            "parinn landmark list: {} recorded run ends do not read and close no span",
            listed.unread
        );
    }

    written(writeln!(stdout, "{}", shown(&listed, as_json)), stderr)
}

/// Reports a list that failed with `e`, audited and counted once
/// (OPS-01, I6): a refused store by its refusal, any other here.
fn not_listed(ctx: &Context, e: &ReadError, stderr: &mut dyn Write) -> u8 {
    let code = match e {
        ReadError::Ingest(IngestError::Store(e)) => store_failed(ctx, "landmark list", e, stderr),
        _ => failed("landmark list", e, stderr),
    };
    if code == EXIT_INTEGRITY {
        return code;
    }
    let (entry, list) = match e {
        ReadError::Ingest(IngestError::DeadlinePassed) => (
            (
                Kind::TimedOut,
                Counter::LandmarkListTimedOut,
                "the record was not read in time and no span is listed",
            ),
            "timed-out",
        ),
        _ => (
            (
                Kind::Failed,
                Counter::LandmarkListFailed,
                "the record could not be read and no span is listed",
            ),
            "failed",
        ),
    };
    audit_not_listed(ctx, entry, list, stderr);

    code
}

/// Audits and counts a list that printed no span, saying so on `stderr`
/// when the audit log cannot take it (I6).
fn audit_not_listed(
    ctx: &Context,
    (kind, counter, detail): (Kind, Counter, &'static str),
    list: &str,
    stderr: &mut dyn Write,
) {
    let audited = ctx.audit(&Occurrence::Degraded {
        kind,
        counter,
        operation: "landmark list",
        detail,
    });
    if let Err(e) = audited {
        let _ = writeln!(stderr, "parinn landmark list: audit the {list} list: {e}");
    }
}

/// One span as listed.
struct SpanListed {
    span: Span,
    /// How many of its events are quarantined.
    quarantined: usize,
    /// What its landmark says; none while it is open (LMK-02).
    headline: Option<StructuralHeadline>,
}

/// What the list shows, and what it cannot read.
struct Listed {
    spans: Vec<SpanListed>,
    /// Recorded run ends that did not read.
    unread: usize,
    /// Transcript lines a purge erased, whose marks are gone.
    purged: usize,
}

/// Why the record could not be listed.
#[derive(Debug)]
enum ReadError {
    Ingest(IngestError),
    Admin(AdminError),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ingest(e) => write!(f, "{e}"),
            Self::Admin(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Ingest(e) => Some(e),
            Self::Admin(e) => Some(e),
        }
    }
}

impl From<IngestError> for ReadError {
    fn from(e: IngestError) -> Self {
        Self::Ingest(e)
    }
}

impl From<AdminError> for ReadError {
    fn from(e: AdminError) -> Self {
        Self::Admin(e)
    }
}

/// The spans of the runs recorded under the device key of `node` or one
/// it replaced (REC-24).
fn listed(store: &Store, node: &Node, passed: &dyn Fn() -> bool) -> Result<Listed, ReadError> {
    let keys = DeviceKeys::load(store, &node.device().public()).map_err(IngestError::Store)?;
    let held = run_end::recorded(store, &keys, passed)?;
    let read = run_end::spans(store, &keys, &held.ends, None, passed)?;
    let quarantine = Quarantine::load(store, node.personal_room())?;
    let mut spans = Vec::new();
    for (span, turn) in of_span::with_turns(read.spans) {
        // An open span has no landmark, so none of its events is parsed.
        let (quarantined, headline) = if span.closed {
            let read = of_span::read(store, &span, &quarantine, passed)?;
            (read.quarantined, Some(served::headline(&read, turn)))
        } else {
            (quarantined(&span, &quarantine, passed)?, None)
        };
        spans.push(SpanListed {
            span,
            quarantined,
            headline,
        });
    }

    Ok(Listed {
        spans,
        unread: held.unread,
        purged: read.purged,
    })
}

/// How many events of `span` `quarantine` holds, unless the deadline has
/// `passed`, which is looked at first and again every [`CHECKED`] events.
fn quarantined(
    span: &Span,
    quarantine: &Quarantine<'_>,
    passed: &dyn Fn() -> bool,
) -> Result<usize, ReadError> {
    let mut held = 0;
    let seqs = std::iter::successors(Some(span.from), |s| s.next());
    for (counted, seq) in seqs.take_while(|s| *s <= span.to).enumerate() {
        if counted % CHECKED == 0 && passed() {
            return Err(IngestError::DeadlinePassed.into());
        }
        held += usize::from(quarantine.holds(Address::new(span.writer, seq))?);
    }

    Ok(held)
}

/// How many events are counted between two looks at the deadline.
const CHECKED: usize = 256;

/// The list as printed: one object, or a line for each span and one for
/// the purged transcript lines.
fn shown(listed: &Listed, as_json: bool) -> String {
    let spans = &listed.spans;
    let address = |span: &Span, seq| Address::new(span.writer, seq).to_string();
    let run = |s: &SpanListed| match s.quarantined {
        0 => s.span.run.shown(),
        _ => s.span.run.shown_as_hash(),
    };
    if as_json {
        let spans: Vec<_> = spans
            .iter()
            .map(|listed| {
                let s = &listed.span;
                let mut shown = json!({
                    "run": run(listed),
                    "writer": s.writer.to_string(),
                    "from": address(s, s.from),
                    "to": address(s, s.to),
                    "start": s.start.as_str(),
                    "closed": s.closed,
                    "quarantined_events": listed.quarantined,
                });
                if let Some(headline) = &listed.headline {
                    shown["landmark"] = headline.to_value();
                }
                shown
            })
            .collect();
        return json!({"spans": spans, "purged_transcript_lines": listed.purged}).to_string();
    }
    let mut lines: Vec<String> = spans
        .iter()
        .map(|listed| {
            let s = &listed.span;
            let held = match listed.quarantined {
                0 => String::new(),
                1 => ", 1 quarantined event".to_owned(),
                n => format!(", {n} quarantined events"),
            };
            format!(
                "{} {}-{} {} {}{held}{}",
                run(listed),
                address(s, s.from),
                s.to,
                s.start.as_str(),
                if s.closed { "closed" } else { "open" },
                listed.headline.as_ref().map(in_words).unwrap_or_default(),
            )
        })
        .collect();
    if spans.is_empty() {
        lines.push("no span is listed".to_owned());
    }
    lines.push(match listed.purged {
        1 => "1 purged transcript line starts and names no span".to_owned(),
        n => format!("{n} purged transcript lines start and name no span"),
    });

    lines.join("\n")
}

/// What a landmark says, as the end of its span's line.
fn in_words(headline: &StructuralHeadline) -> String {
    let mut words = String::new();
    let mut say = |part: String| {
        words.push_str(", ");
        words.push_str(&part);
    };
    if let Some((turn, _)) = headline.turns {
        say(format!("turn {turn}"));
    }
    for (kind, n) in &headline.events {
        say(format!("{n} {kind}"));
    }
    match headline.errors {
        0 => {}
        1 => say("1 error".to_owned()),
        n => say(format!("{n} errors")),
    }
    match headline.purged {
        0 => {}
        1 => say("1 purged event".to_owned()),
        n => say(format!("{n} purged events")),
    }
    let tools: Vec<_> = headline
        .tools
        .shown
        .iter()
        .map(|(t, n)| format!("{t} x{n}"))
        .collect();
    let files: Vec<_> = headline
        .files
        .shown
        .iter()
        .map(|(f, _)| f.clone())
        .collect();
    for (what, names, left_out) in [
        ("tools", tools, headline.tools.left_out),
        ("files", files, headline.files.left_out),
    ] {
        let more = (left_out > 0).then(|| format!("and {left_out} more"));
        let names: Vec<String> = names.into_iter().chain(more).collect();
        if !names.is_empty() {
            say(format!("{what}: {}", names.join(" ")));
        }
    }

    words
}

#[cfg(test)]
mod tests;
