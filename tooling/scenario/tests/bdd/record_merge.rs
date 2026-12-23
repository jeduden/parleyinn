//! Steps for the deferred merge of closed segments (REC-25): `parinn
//! ingest`, which runs under no hook budget, merges what a writer closed
//! and changes no address, commitment or chain head.

use ::record::commitment::CommitmentKey;
use ::record::event::{EventKind, Provenance};
use ::record::id::WriterId;
use administration::node::Node;
use cucumber::{given, then, when};
use key::random::OsEntropy;
use serde_json::json;
use store::{NewEvent, Store, Stored};

use crate::World;
use crate::record::{first_start, home, last_run, run_core};

/// The writer that closed the segments and its log as it then stood.
#[derive(Debug, Default)]
pub struct MergeSteps {
    closed: Option<(WriterId, Vec<Stored>)>,
}

fn open(w: &World) -> Result<Store, String> {
    Store::open(&home(w)?.store()).map_err(|e| e.to_string())
}

fn closed(w: &mut World) -> Result<(WriterId, Vec<Stored>), String> {
    w.section::<MergeSteps>()
        .closed
        .clone()
        .ok_or_else(|| "no step closed a writer's segments".to_owned())
}

#[given(regex = r"^a writer that closed (\d+) segments during one day of activity$")]
fn closed_segments(w: &mut World, count: u64) -> Result<(), String> {
    let home = first_start(w)?;
    let mut store = open(w)?;
    let node = Node::open(&home, &mut store, &mut OsEntropy).map_err(|e| e.to_string())?;
    let writer = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .map_err(|e| e.to_string())?
        .writer;
    // Each append closes the segment it ends, as a core append does.
    for n in 0..count {
        let new = NewEvent {
            kind: EventKind::UnparsedLine,
            provenance: Provenance::Unparsed,
            content: json!({"line": n + 1, "text": "a line"}),
            commitment_key: CommitmentKey::from_bytes(
                key::random::draw(&mut OsEntropy).map_err(|e| e.to_string())?,
            ),
            transcript_timestamp: Some(format!("2026-10-14T12:{:02}:{:02}Z", n / 60, n % 60)),
        };
        store.append(writer, &[new]).map_err(|e| e.to_string())?;
    }
    let held = store.segments(writer).map_err(|e| e.to_string())?.len() as u64;
    if held != count {
        return Err(format!("the writer closed {held} segments, not {count}"));
    }
    let log = store.log(writer).map_err(|e| e.to_string())?;
    w.section::<MergeSteps>().closed = Some((writer, log));

    Ok(())
}

#[when(regex = r"^the deferred merge runs outside every hook budget$")]
fn merge_runs(w: &mut World) -> Result<(), String> {
    run_core(w, &["ingest", "--all", "--json"], None)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }

    Err(format!(
        "parinn ingest exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

#[then(regex = r"^the writer has at most (\d+) stored segments for that day$")]
fn at_most(w: &mut World, most: usize) -> Result<(), String> {
    let (writer, _) = closed(w)?;
    // The writer was active on that day alone, so all its segments are
    // that day's.
    let held = open(w)?.segments(writer).map_err(|e| e.to_string())?.len();
    if held <= most {
        return Ok(());
    }

    Err(format!("the writer has {held} stored segments"))
}

#[then(regex = r"^every address, commitment and chain head is unchanged$")]
fn unchanged(w: &mut World) -> Result<(), String> {
    let (writer, before) = closed(w)?;
    let after = open(w)?.log(writer).map_err(|e| e.to_string())?;
    if after == before {
        return Ok(());
    }

    Err(format!(
        "the writer's log of {} events changed to {} events",
        before.len(),
        after.len()
    ))
}
