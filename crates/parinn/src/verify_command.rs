//! The `parinn verify` command and its report.

use super::*;
use administration::refused_segment;
use key::random::OsEntropy;

/// `parinn verify [--json]`: checks the record against this node's
/// device key, exiting 3 at the first failure, which it names. No log
/// is signed yet, so a record that passes is `unsigned` (§9.7.5). It
/// changes nothing it checks, though it records the first refusal of a
/// writer's segment (REC-21): a pending purge is reported by its
/// residue, whose search index entries it leaves unchecked, for the next
/// purge, ingest or rebuild to finish (ADM-09, ENG-06).
pub(crate) fn verify_command(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let Some(as_json) = json_flag("verify", args, stderr) else {
        return EXIT_USAGE;
    };
    let (home, mut store) = match verified_store(ctx, stderr) {
        Ok(opened) => opened,
        Err(code) => return code,
    };
    let refused = match segments::refuse(ctx, &store, "verify", stderr) {
        Ok(refused) => refused,
        Err(e) => return store_failed(ctx, "verify", &e, stderr),
    };
    let incomplete = match completeness(ctx, &home, &mut store, &refused, stderr) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let read = store
        .refused_forks()
        .and_then(|forks| Ok((forks, pending_residue(ctx, &store)?)));
    let (forks, residue) = match read {
        Ok(read) => read,
        Err(e) => return store_failed(ctx, "verify", &e, stderr),
    };
    let mut shape = Shape::Checked;
    let verified = match verify_audited(ctx, &home, &store, stderr) {
        Ok(verified) => verified.and_then(|(r, staged)| {
            shape = checked_shape(ctx, "verify", &store)?;
            Ok((r, staged))
        }),
        Err(e) => return failed("verify", &e, stderr),
    };
    let checked = match verified {
        Ok((r, staged)) => Log::new(home.audit())
            .verify()
            .map(|a| (r, staged, a))
            .map_err(Err),
        Err(e) => Err(Ok(e)),
    };
    let (code, line) = match checked {
        Ok((r, staged, _)) if !forks.is_empty() => {
            refused_report(as_json, &r, staged, &forks, stderr)
        }
        Ok(_) if incomplete.failure().is_some() => broken_json(
            as_json,
            "transcript_source_completeness",
            "transcript source completeness",
            None,
            &incomplete.failure().unwrap_or_default(),
            stderr,
        ),
        Ok((r, staged, a)) => (
            EXIT_OK,
            verified_line(
                as_json,
                &r,
                staged,
                &a,
                &incomplete,
                Checks {
                    shape,
                    residue: &residue,
                },
            ),
        ),
        Err(Ok(VerifyError::Store(e))) => return failed("verify", &e, stderr),
        Err(Err(e @ AuditError::Broken { .. })) => {
            broken_json(as_json, "audit", "hash chain", None, &e.to_string(), stderr)
        }
        Err(Err(e)) => return failed("verify", &e, stderr),
        Err(Ok(broken)) => broken_record(ctx, as_json, &broken, stderr),
    };
    if line.is_empty() {
        return code;
    }

    match written(writeln!(stdout, "{line}"), stderr) {
        EXIT_OK => code,
        other => other,
    }
}

/// How far the transcript sources are short of their ends, or the exit
/// code of the failure it reported. With a segment `refused`, its
/// refusal is recorded and no source is read, as the record's check then
/// fails (REC-21).
fn completeness(
    ctx: &Context,
    home: &Home,
    store: &mut Store,
    refused: &[store::Segment],
    stderr: &mut dyn Write,
) -> Result<sources::Completeness, u8> {
    if refused.is_empty() {
        return sources::verified(ctx, home, store).map_err(|e| failed("verify", &e, stderr));
    }
    record_refused(ctx, home, store, stderr);

    Ok(sources::Completeness::default())
}

/// Records each refused segment in the node's device seat, auditing and
/// naming on `stderr` why it could not (REC-21, I6).
fn record_refused(ctx: &Context, home: &Home, store: &mut Store, stderr: &mut dyn Write) {
    let Err(e) = refused_segment::record_in(home, store, &mut OsEntropy) else {
        return;
    };
    let _ = writeln!(stderr, "parinn verify: record the refusal: {e}");
    let unrecorded = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::SegmentRefused,
        operation: "verify",
        detail: "a segment refusal could not be recorded",
    };
    if let Err(e) = ctx.audit(&unrecorded) {
        let _ = writeln!(stderr, "parinn verify: audit the refusal: {e}");
    }
}

/// [`verify_record`], auditing and counting a key or signature it
/// refused, or a void key event it found (PRV-18, I6).
fn verify_audited(
    ctx: &Context,
    home: &Home,
    store: &Store,
    stderr: &mut dyn Write,
) -> Result<Result<(Report, bool), VerifyError>, administration::AdminError> {
    let verified = verify_record(home, store);
    let refused = match &verified {
        Ok(Err(VerifyError::Algorithm { .. })) => Some(algorithm_refused("verify")),
        Ok(Err(VerifyError::KeyEvent { .. })) => Some(Occurrence::Degraded {
            kind: Kind::Rejected,
            counter: Counter::KeyEventVoid,
            operation: "verify",
            detail: "a key event is void, or a node identity change event does not check",
        }),
        Err(administration::AdminError::Key(e)) if e.is_algorithm_refusal() => {
            Some(algorithm_refused("verify"))
        }
        _ => None,
    };
    if let Some(refused) = refused
        && let Err(e) = ctx.audit(&refused)
    {
        let _ = writeln!(stderr, "parinn verify: audit the refusal: {e}");
    }

    verified
}

/// The audit occurrence of a key or signature `operation` refused for
/// the signature algorithm it names, or for one it lacks.
pub(crate) fn algorithm_refused(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::AlgorithmRefused,
        operation,
        detail: "a key or signature was refused for its signature algorithm",
    }
}

/// Audits and counts what `operation` found `broken` in a copy, under the
/// counter `parinn verify` has for it: a digest of a hash the store does
/// not record (REC-31) or a signature algorithm. Any other failure has no
/// counter here (I6).
pub(crate) fn count_refused_algorithm(
    ctx: &Context,
    operation: &'static str,
    broken: &VerifyError,
    stderr: &mut dyn Write,
) {
    match broken {
        VerifyError::Digest { .. } => refused_digest(ctx, operation, stderr),
        VerifyError::Algorithm { .. } => {
            super::refused(ctx, operation, &algorithm_refused(operation), stderr);
        }
        _ => {}
    }
}

/// Reports the record breaking at `broken`, a refused digest audited
/// and counted (REC-31, I6).
fn broken_record(
    ctx: &Context,
    as_json: bool,
    broken: &VerifyError,
    stderr: &mut dyn Write,
) -> (u8, String) {
    if matches!(broken, VerifyError::Digest { .. }) {
        refused_digest(ctx, "verify", stderr);
    }

    broken_json(
        as_json,
        broken.class(),
        broken.check(),
        broken.address(),
        &broken.to_string(),
        stderr,
    )
}

/// The home and the store `parinn verify` checks, or the exit code of
/// the failure it reported on `stderr`.
pub(crate) fn verified_store(ctx: &Context, stderr: &mut dyn Write) -> Result<(Home, Store), u8> {
    let home = ctx.home().map_err(|e| failed("verify", &e, stderr))?;
    if !home.store().exists() {
        let missing = format!("no store at {}", home.store().display());
        return Err(failed("verify", &missing, stderr));
    }
    let store = appending_store(ctx, &home).map_err(|e| store_failed(ctx, "verify", &e, stderr))?;

    Ok((home, store))
}

/// The residue pending purges have still to clear, audited and counted
/// once when there is any, or when the purge journal does not read (I6):
/// the next purge, ingest or rebuild finishes them.
pub(crate) fn pending_residue(
    ctx: &Context,
    store: &Store,
) -> Result<Vec<store::Residue>, store::StoreError> {
    let read = store.residue();
    let pending = match &read {
        Ok(residue) if residue.is_empty() => return read,
        Ok(_) => purge::unnamed_residue(purge::Pending::CutShort),
        Err(_) => purge::unread_residue(purge::Pending::CutShort),
    };
    crate::logged("audit a pending purge", ctx.audit(&pending));

    read
}

/// What `parinn verify` checked beside the record: the store's shape,
/// and the residue pending purges leave, whose search index entries it
/// left unchecked.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Checks<'a> {
    pub(crate) shape: Shape,
    pub(crate) residue: &'a [store::Residue],
}

/// How long a check of a store, the home's or a backup's, derives the
/// search index again before it leaves the index unchecked (ADM-09,
/// ENG-03), in seconds on its clock.
pub(crate) const INDEX_CHECK_SECS: u64 = 60;

/// The shape of `store`, its search index derived again while
/// [`INDEX_CHECK_SECS`] last on `ctx`'s clock and compared outside the
/// ranges a pending purge has still to clear, whose residue it holds; a
/// derivation that ran out of time is audited as `operation`'s and
/// counted (I6).
pub(crate) fn checked_shape(
    ctx: &Context,
    operation: &'static str,
    store: &Store,
) -> Result<Shape, VerifyError> {
    let ends = (ctx.clock)().saturating_add(INDEX_CHECK_SECS);
    let shape = administration::verify::verify_shape(store, &|| (ctx.clock)() < ends)?;
    if shape == Shape::IndexUnfinished {
        let _ = ctx.audit(&Occurrence::Degraded {
            kind: Kind::TimedOut,
            counter: Counter::VerifyTimedOut,
            operation,
            detail: "the search index was not derived again in time and is unchecked",
        });
    }

    Ok(shape)
}

/// The record in `store`, verified against the device key `home` keeps,
/// or against the key an interrupted first start staged, which its next
/// start places, with whether it was staged; an empty record while that
/// start has recorded nothing yet, as a crash can leave a home (ENG-06).
pub(crate) fn verify_record(
    home: &Home,
    store: &Store,
) -> Result<Result<(Report, bool), VerifyError>, administration::AdminError> {
    Ok(match administration::node::verifying_key(home, store)? {
        Some((key, staged)) => {
            let verified = verify(store, &key);
            // The worktrees' names derive from the device key, which a
            // staged first start has not placed yet.
            if verified.is_ok() && !staged {
                let node = Node::find(home, store)?;
                if let Err(e) = administration::verify::kept_worktrees_agree(store, &node) {
                    return Ok(Err(e));
                }
            }
            verified.map(|r| (r, staged))
        }
        None => Ok((
            Report {
                writers: 0,
                events: 0,
                order: Vec::new(),
                rooms: BTreeMap::new(),
                seats: Vec::new(),
                open_segments: Vec::new(),
                void_create_room_acts: Vec::new(),
            },
            true,
        )),
    })
}

/// What `parinn verify` says of a record that verified, `staged` while
/// the node's first start is still to finish, as JSON when asked.
pub(crate) fn verified_line(
    as_json: bool,
    r: &Report,
    staged: bool,
    a: &audit::log::Checked,
    incomplete: &sources::Completeness,
    checks: Checks<'_>,
) -> String {
    let index_checked = checks.shape == Shape::Checked;
    if as_json {
        let residue: Vec<String> = checks.residue.iter().map(ToString::to_string).collect();
        let ranges = index_ranges(checks.residue);
        return json!({
            "integrity": "unsigned",
            "writers": r.writers,
            "events": r.events,
            "order": r.full_order(),
            "seats": seats_json(&r.seats),
            "open_segments": segments::open_json(&r.open_segments),
            "void_create_room_acts": r.full_void_create_room_acts(),
            "short_sources": incomplete.short,
            "purge_residue": residue,
            "index_residue_ranges": ranges,
            "index_checked": index_checked,
            "index_checked_outside_pending_purges": index_checked && !ranges.is_empty(),
            "staged": staged,
            "audit": {"files": a.files, "entries": a.entries},
            "refused": [],
            "broken": null,
        })
        .to_string();
    }
    let staged = if staged {
        "; the node's first start was interrupted, and its next start finishes it"
    } else {
        ""
    };
    let pending = pending_text(checks.residue, index_checked);
    let unchecked = if index_checked {
        ""
    } else {
        "; the search index was not derived again in time, so it is unchecked: \
         run parinn verify again"
    };

    format!(
        "checked {} writers and {} events: every chain, commitment and seat certificate \
         holds; integrity unsigned, as no log is signed yet, so a log cut at its tail or \
         rewritten whole goes unseen until seals; completeness covers only the transcript \
         sources the record names; the audit log's chain holds over {} entries{}{}{}{pending}{unchecked}\
         {staged}",
        r.writers,
        r.events,
        a.entries,
        open_text(&r.open_segments),
        incomplete.short_text(),
        void_text(r)
    )
}

/// Whether `left` is a range's search index entries.
fn is_index(left: &&store::Residue) -> bool {
    matches!(left, store::Residue::Index { .. })
}

/// The address ranges whose search index entries `residue` holds.
fn index_ranges(residue: &[store::Residue]) -> Vec<String> {
    residue
        .iter()
        .filter(is_index)
        .filter_map(store::Residue::at)
        .collect()
}

/// What `parinn verify` adds for a pending purge: each address range whose
/// search index entries are left, the rest of its `residue`, and, when the
/// index was checked, that those entries were not (ADM-09). Nothing when
/// no purge is pending.
fn pending_text(residue: &[store::Residue], index_checked: bool) -> String {
    if residue.is_empty() {
        return String::new();
    }
    let (entries, rest): (Vec<_>, Vec<_>) = residue.iter().partition(is_index);
    let named = |of: &[&store::Residue]| of.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut left = named(&entries);
    if !rest.is_empty() {
        left.push(purge::listed(&named(&rest)));
    }
    let unchecked = if entries.is_empty() || !index_checked {
        ""
    } else {
        "; the search index was checked but for those entries"
    };

    format!(
        "; a purge is pending; {}; not cleared: {}{unchecked}",
        purge::pending::FINISHES,
        left.join(", ")
    )
}

/// What `parinn verify` adds for the void create room acts, each naming a
/// room id its seat's first key does not derive: nothing when there is
/// none (LANE-35).
fn void_text(r: &Report) -> String {
    if r.void_create_room_acts.is_empty() {
        return String::new();
    }

    format!(
        "; void create room acts, each naming a room id its seat's first key does not derive: {}",
        r.full_void_create_room_acts().join(", ")
    )
}

/// What `parinn verify` says of a record whose chains hold but which
/// refused a second event at one (writer, seq): each fork on `stderr`,
/// exiting 3, with the integrity status `refused` and the forks as JSON
/// when asked (PEER-10, VIEW-10). The writer is not marked, and no
/// choice between forks is offered: only the two digests are shown.
pub(crate) fn refused_report(
    as_json: bool,
    r: &Report,
    staged: bool,
    forks: &[store::Fork],
    stderr: &mut dyn Write,
) -> (u8, String) {
    for line in forks::lines(forks) {
        let _ = writeln!(stderr, "parinn verify: {line}");
    }
    if !as_json {
        return (EXIT_INTEGRITY, String::new());
    }
    let line = json!({
        "integrity": "refused",
        "writers": r.writers,
        "events": r.events,
        "staged": staged,
        "refused": forks::json(forks),
        "broken": null,
    });

    (EXIT_INTEGRITY, line.to_string())
}

/// What `parinn verify` adds for writer chains that ended without a
/// closed segment: nothing when none did (REC-19).
pub(crate) fn open_text(open: &[store::Segment]) -> String {
    if open.is_empty() {
        return String::new();
    }

    format!(
        "; writer chains ended without a closed segment: {}",
        segments::open_list(open)
    )
}

/// Each seat as `parinn verify --json` reports it: its writer, and its
/// seat id, room, seat kind, ingest flag and seat certificate, all read
/// from that certificate (PRV-11).
pub(crate) fn seats_json(seats: &[administration::verify::SeatReport]) -> Value {
    seats
        .iter()
        .map(|s| {
            json!({
                "writer": s.writer.to_string(),
                "seat": s.seat.to_string(),
                "room": s.room.to_string(),
                "seat_kind": s.seat_kind.as_str(),
                "ingest_seat": s.ingest_seat,
                "certificate": s.certificate,
            })
        })
        .collect()
}

/// Reports a broken record or audit log on `stderr`, exiting 3, with
/// the failure's class, address and message as JSON when asked; the
/// line is empty when no JSON was asked for.
pub(crate) fn broken_json(
    as_json: bool,
    class: &str,
    check: &str,
    address: Option<&str>,
    message: &str,
    stderr: &mut dyn Write,
) -> (u8, String) {
    let _ = writeln!(stderr, "parinn verify: {check}: {message}");
    if !as_json {
        return (EXIT_INTEGRITY, String::new());
    }
    let line = json!({
        "integrity": "broken",
        "writers": null,
        "events": null,
        "order": null,
        "seats": null,
        "audit": null,
        "broken": {"class": class, "check": check, "address": address, "message": message},
    });

    (EXIT_INTEGRITY, line.to_string())
}
