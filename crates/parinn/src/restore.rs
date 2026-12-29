//! The restore block a hook returns: a `SessionStart` after a
//! compaction (INJ-01), at a run's start or harness resume (INJ-02), and
//! a prompt while `restore_block.on_prompt` is on (INJ-04). Built by the `restore_block` crate from trusted
//! text alone: nothing a stored event says reaches it (I2).

use administration::act;
use administration::home::Home;
use administration::node::Node;
use administration::pin;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use configuration::Sources;
use hook::{Hook, HookInput};
use key::KeyError;
use key::key_store::Entry;
use key::signing::DeviceKey;
use record::id::{Address, Seq};
use restore_block::{PinLines, TrustedText, block, over_limit, pin_lines, pins_block};
use std::fmt;
use std::io::Write;
use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};
use store::{Store, StoreError};

use administration::AdminError;

use crate::settings::{self, InForce};
use run_rooms::run_rooms;

mod run_rooms;

/// Where a restore block is returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    /// A `SessionStart` after a compaction (INJ-01).
    Compaction,
    /// A `SessionStart` that starts or resumes a run (INJ-02).
    Start,
    /// A `UserPromptSubmit`, while `restore_block.on_prompt` is on
    /// (INJ-04).
    Prompt,
}

impl At {
    /// The harness's name of the hook.
    fn event(self) -> &'static str {
        match self {
            Self::Compaction | Self::Start => "SessionStart",
            Self::Prompt => "UserPromptSubmit",
        }
    }

    /// The operation its failures are audited under.
    fn operation(self) -> &'static str {
        match self {
            Self::Compaction | Self::Start => "hook SessionStart",
            Self::Prompt => "hook UserPromptSubmit",
        }
    }
}

/// The hook answer for a restore block: the harness's output carrying it
/// as additional context.
pub(crate) fn answer(at: At, block: &TrustedText) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": at.event(),
            "additionalContext": block.as_str(),
        }
    })
    .to_string()
}

/// Why a restore block could not be built, with the cause kept (ENG-04).
#[derive(Debug)]
pub(crate) enum RestoreError {
    Store(StoreError),
    Node(AdminError),
    Acts(AdminError),
    Rooms(AdminError),
}

impl RestoreError {
    /// The fixed words the audit log holds for it.
    fn detail(&self) -> &'static str {
        match self {
            Self::Store(_) => "store not read",
            Self::Node(_) => "node not found",
            Self::Acts(_) => "acts not read",
            Self::Rooms(_) => "the run's rooms not read",
        }
    }
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.detail(), self.source_text())
    }
}

impl RestoreError {
    fn source_text(&self) -> String {
        match self {
            Self::Store(e) => e.to_string(),
            Self::Node(e) | Self::Acts(e) | Self::Rooms(e) => e.to_string(),
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Node(e) | Self::Acts(e) | Self::Rooms(e) => Some(e),
        }
    }
}

/// What a restore block's build gives: the hook answer carrying the
/// block, how many pins it left out for the pin bounds, how many the
/// pin budget omitted and how many qualify for only some candidate runs,
/// and how many name no room id, all named in it, how many joins could not
/// be read back or name no ask, whose rooms' pins it may lack, how many
/// harness sessions' subagents could not be listed, how many quarantines did not read whole, and whether the block is over the restore block limit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Built {
    pub answer: String,
    pub refused: usize,
    pub omitted: usize,
    pub ambiguous: usize,
    pub unplaced: usize,
    pub joins_left_out: usize,
    /// How many harness sessions' subagents could not be listed.
    pub subagents_unlisted: usize,
    /// How many quarantines, or releases of one, did not read whole.
    pub unreadable_quarantine_acts: usize,
    pub over_limit: bool,
}

/// What a restore notes in the audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Note {
    /// The block was not built, or may lack a room's pins, for this
    /// reason.
    Failed(&'static str),
    /// This many like parts of the record could not be taken into it.
    LeftOut(NonZeroUsize, &'static str),
    /// A pin's text no longer passes the pin bounds.
    Refused,
    /// The pin budget omitted this many pins (PIN-08).
    Omitted(NonZeroUsize),
    /// This many pins qualify for only some candidate runs (INJ-05).
    Ambiguous(NonZeroUsize),
    /// This many pins name a room by what is no room id.
    Unplaced(NonZeroUsize),
    /// The block is over the restore block limit (INJ-07).
    OverLimit,
}

impl Note {
    /// Its audit entry under `operation`.
    fn occurrence(self, operation: &'static str) -> Occurrence<'static> {
        let counted = |kind, counter, count, detail| Occurrence::Counted {
            kind,
            counter,
            operation,
            count,
            detail,
        };
        let (kind, counter, detail) = match self {
            Self::Failed(detail) => (Kind::Failed, Counter::RestoreFailed, detail),
            Self::LeftOut(count, detail) => {
                return counted(Kind::Failed, Counter::RestoreFailed, count, detail);
            }
            Self::Refused => (
                Kind::Rejected,
                Counter::RestorePinRefused,
                "pin text no longer passes the pin bounds",
            ),
            Self::OverLimit => (
                Kind::Failed,
                Counter::RestoreOverLimit,
                "restore block over its total limit",
            ),
            Self::Omitted(count) => {
                let detail = "pins omitted over the pin budget";
                return counted(Kind::Dropped, Counter::RestorePinOmitted, count, detail);
            }
            Self::Ambiguous(count) => {
                let detail =
                    "pins omitted as they qualify for only some of the runs the block may be for";
                return counted(Kind::Dropped, Counter::RestoreRunAmbiguous, count, detail);
            }
            Self::Unplaced(count) => {
                let detail = "pins omitted as their room id does not read";
                return counted(Kind::Rejected, Counter::RestorePinRefused, count, detail);
            }
        };

        Occurrence::Degraded {
            kind,
            counter,
            operation,
            detail,
        }
    }
}

/// The model tokens the setting `key` holds in `in_force`. Each key read
/// so has a default, so a value that is no count never occurs; it would
/// omit every pin, by name (PIN-08), or call every block over its limit
/// (INJ-07).
fn limit(in_force: &InForce, key: &str) -> u64 {
    tokens(in_force.resolved.settings.get(key))
}

/// The model tokens `value` counts: none for a value that is no count.
fn tokens(value: Option<&configuration::Value>) -> u64 {
    match value {
        Some(configuration::Value::Integer(n)) => u64::try_from(*n).unwrap_or_default(),
        _ => 0,
    }
}

/// The answer at `at`, for a hook of `harness_session`: a restore block
/// of the qualifying pins of the rooms its run has had a seat in, each by
/// its newest version no quarantine excludes (PIN-10), within the pin
/// budget `sources` and the acts set, and the recall hint, measured
/// against the restore block limit (INJ-07). After a compaction the hint
/// stands even without any pin (INJ-01); at a start or on a prompt only
/// once a room the run has had a seat in has history, and with neither
/// there is no block (INJ-02). A record that does not read is an error
/// naming what failed.
pub(crate) fn build(
    store: &Store,
    node: &Node,
    sources: &Sources,
    at: At,
    harness_session: Option<&str>,
) -> Result<Built, RestoreError> {
    let mut acts = act::acts(store, node).map_err(RestoreError::Acts)?;
    let in_force = settings::in_force_from(sources, &acts);
    let found = run_rooms(store, node.this(), at, harness_session).map_err(RestoreError::Rooms)?;
    let rooms = found.rooms;
    acts.extend(pin::acts_of(store, node, &rooms.others()).map_err(RestoreError::Acts)?);
    let qualifying = pin::qualifying(store, node, &acts).map_err(RestoreError::Acts)?;
    // No pin such an act may cover is among the qualifying ones (I5): this
    // only tells how many acts there are (I6).
    let unreadable = pin::unreadable_quarantine_acts(store, node, &acts);
    let unreadable = unreadable.map_err(RestoreError::Acts)?;
    let budget = limit(&in_force, "pin_budget.max_model_tokens");
    let pins = pin_lines(&qualifying, &rooms, budget);
    let hint = at == At::Compaction || has_history(store, node).map_err(RestoreError::Store)?;

    let block = block_of(&pins, hint);
    let total = limit(&in_force, "restore_block.max_model_tokens");

    Ok(Built {
        over_limit: block.as_ref().is_some_and(|b| over_limit(b, total)),
        answer: block.map_or_else(String::new, |b| answer(at, &b)),
        refused: pins.refused,
        omitted: pins.omitted_count,
        ambiguous: pins.ambiguous_count,
        unplaced: pins.unplaced_count,
        joins_left_out: found.joins_left_out,
        subagents_unlisted: found.subagents_unlisted,
        unreadable_quarantine_acts: unreadable,
    })
}

/// The block of `pins`, with the recall hint when `hint`; none with
/// neither a pin, held or omitted, nor the hint.
fn block_of(pins: &PinLines, hint: bool) -> Option<TrustedText> {
    let none = pins.held == 0 && pins.omitted.is_empty();
    match (hint, none) {
        (true, _) => Some(block(&pins.lines, &pins.omitted)),
        (false, false) => Some(pins_block(&pins.lines, &pins.omitted)),
        (false, true) => None,
    }
}

/// Whether the personal room holds an event of a run seat: something an
/// agent run saw or produced, for recall to reach (INJ-02). It tells for
/// every room of a run: one that joined another room recorded its join
/// request in the personal room first.
fn has_history(store: &Store, node: &Node) -> Result<bool, StoreError> {
    for writer in store.run_seat_writers(node.personal_room())? {
        if store.event(Address::new(writer, Seq::FIRST))?.is_some() {
            return Ok(true);
        }
    }

    Ok(false)
}

/// The restore block `hook` returns for `input`, empty when it returns
/// none.
pub(crate) fn returned(
    home: &Home,
    sources: &Sources,
    hook: Hook,
    input: &HookInput,
    now: u64,
) -> String {
    let on_prompt = hook == Hook::UserPromptSubmit && on_prompt(sources);
    let harness_session = input.session_id.as_deref();

    at_of(hook, input.source.as_deref(), on_prompt).map_or_else(String::new, |at| {
        of(home, sources, at, harness_session, now)
    })
}

/// Where `hook` returns a restore block, for a `SessionStart` that began
/// as `source` and with the block on a prompt turned on or not.
fn at_of(hook: Hook, source: Option<&str>, on_prompt: bool) -> Option<At> {
    match (hook, source) {
        (Hook::SessionStart, Some("compact")) => Some(At::Compaction),
        (Hook::SessionStart, Some("startup" | "resume" | "clear" | "fork")) => Some(At::Start),
        (Hook::UserPromptSubmit, _) if on_prompt => Some(At::Prompt),
        _ => None,
    }
}

/// Whether the settings turn on the restore block on a prompt (INJ-04).
/// No principal act changes this key, so none is read.
fn on_prompt(sources: &Sources) -> bool {
    let in_force = settings::in_force_from(sources, &[]);
    let setting = in_force.resolved.settings.get("restore_block.on_prompt");

    setting == Some(&configuration::Value::Bool(true))
}

/// Writes `out`, what `hook` answers, to `stdout`. A restore block on a
/// prompt is written only once `audit` has taken its injection (INJ-04).
/// A block held back, or one `stdout` does not take, is logged, and
/// counted when the audit log takes the entry (I6).
pub(crate) fn emit(
    hook: Hook,
    out: &str,
    stdout: &mut dyn Write,
    audit: &dyn Fn(&Occurrence) -> bool,
) {
    // A panic in the audit is an entry not taken (ENG-04).
    let taken = |occurrence: &Occurrence| {
        panic::catch_unwind(AssertUnwindSafe(|| audit(occurrence))).unwrap_or(false)
    };
    let lost = |kind, detail: &'static str| {
        tracing::warn!("{detail}");
        let _ = taken(&Occurrence::Degraded {
            kind,
            counter: Counter::RestoreFailed,
            operation: hook.operation(),
            detail,
        });
    };
    let injected = Occurrence::Injected {
        operation: hook.operation(),
        detail: "UserPromptSubmit injection",
    };
    if hook == Hook::UserPromptSubmit && !out.is_empty() && !taken(&injected) {
        lost(
            Kind::Dropped,
            "restore block held back: its injection was not audited",
        );
        return;
    }
    if stdout.write_all(out.as_bytes()).is_err() {
        lost(Kind::Failed, "restore block could not be written");
    }
}

/// The answer at `at`, for a hook of `harness_session` in `home`, empty
/// when there is no block. The hook fails open (I9), and each failure
/// and each pin left out is audited and counted (I6).
pub(crate) fn of(
    home: &Home,
    sources: &Sources,
    at: At,
    harness_session: Option<&str>,
    now: u64,
) -> String {
    let log = Log::new(home.audit());
    let note = |note: Note| {
        let audited = log.append(&note.occurrence(at.operation()), now);
        let _ = audited.map_err(|e| tracing::warn!(error = %e, "audit a restore refusal"));
    };
    let built = match open(home, at) {
        Ok(Some((store, node))) => build(&store, &node, sources, at, harness_session),
        Ok(None) => return String::new(),
        Err(error) => Err(error),
    };

    report(built, &note)
}

/// What the audit log says after the number of joins a block was built
/// without.
const JOINS_LEFT_OUT: &str = "joins not read, on no ask or of a seat not certified here, so the restore block holds no pin of their rooms";

/// What the audit log says after the number of harness sessions whose
/// subagents cannot be listed.
const SUBAGENTS_UNLISTED: &str = "harness sessions whose subagents were not listed, so the restore block may name pins it could hold";

/// What the audit log says after the number of quarantines and releases
/// that do not read.
const QUARANTINES_UNREAD: &str =
    "quarantines or releases not read whole, so the restore block may lack a pin it could hold";

/// The answer `built` gives, each failure, each pin left out, the pins
/// it omits and a block over its limit noted.
fn report(built: Result<Built, RestoreError>, note: &dyn Fn(Note)) -> String {
    match built {
        Ok(built) => {
            for _ in 0..built.refused {
                note(Note::Refused);
            }
            if let Some(omitted) = NonZeroUsize::new(built.omitted) {
                note(Note::Omitted(omitted));
            }
            if let Some(ambiguous) = NonZeroUsize::new(built.ambiguous) {
                note(Note::Ambiguous(ambiguous));
            }
            if let Some(unplaced) = NonZeroUsize::new(built.unplaced) {
                note(Note::Unplaced(unplaced));
            }
            if let Some(joins) = NonZeroUsize::new(built.joins_left_out) {
                note(Note::LeftOut(joins, JOINS_LEFT_OUT));
            }
            if let Some(unlisted) = NonZeroUsize::new(built.subagents_unlisted) {
                note(Note::LeftOut(unlisted, SUBAGENTS_UNLISTED));
            }
            if let Some(acts) = NonZeroUsize::new(built.unreadable_quarantine_acts) {
                note(Note::LeftOut(acts, QUARANTINES_UNREAD));
            }
            if built.over_limit {
                note(Note::OverLimit);
            }
            built.answer
        }
        Err(error) => {
            tracing::warn!(error = %error, "build the restore block");
            note(Note::Failed(error.detail()));
            String::new()
        }
    }
}

/// The store and node of `home`, the store read-only, as a restore only
/// reads. None at a start or on a prompt in a home that holds no device
/// key, as no node has started there: it has no pin and no history, and
/// the store is not opened, which leaves the hook its budget (NFR-02).
fn open(home: &Home, at: At) -> Result<Option<(Store, Node)>, RestoreError> {
    let keys = home.key_store();
    let key = DeviceKey::fetch(keys.as_ref(), &Entry::device());
    if at != At::Compaction && matches!(key, Err(KeyError::Missing { .. })) {
        return Ok(None);
    }
    let store = Store::open_read_only(&home.store()).map_err(RestoreError::Store)?;
    let node = Node::find(home, &store).map_err(RestoreError::Node)?;

    Ok(Some((store, node)))
}

#[cfg(test)]
mod tests;
