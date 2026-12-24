//! The restore block a hook returns: a `SessionStart` after a
//! compaction (INJ-01), at a run's start or harness resume (INJ-02), and
//! a prompt while `restore_block.on_prompt` is on (INJ-04). Built by the `restore_block` crate from trusted
//! text alone: nothing a stored event says reaches it (I2).

use administration::act;
use administration::home::Home;
use administration::node::Node;
use administration::origin::is_device_seat;
use administration::pin;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use configuration::Sources;
use hook::Hook;
use key::KeyError;
use key::key_store::Entry;
use key::signing::DeviceKey;
use record::id::{Address, RoomId, Seq};
use restore_block::{PinBudget, PinLines, TrustedText, block, over_limit, pin_lines, pins_block};
use std::fmt;
use std::io::Write;
use std::panic::{self, AssertUnwindSafe};
use store::{Store, StoreError, StoredSeat};

use administration::AdminError;

use crate::settings::{self, InForce};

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
}

impl RestoreError {
    /// The fixed words the audit log holds for it.
    fn detail(&self) -> &'static str {
        match self {
            Self::Store(_) => "store not read",
            Self::Node(_) => "node not found",
            Self::Acts(_) => "acts not read",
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
            Self::Node(e) | Self::Acts(e) => e.to_string(),
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Node(e) | Self::Acts(e) => Some(e),
        }
    }
}

/// What a restore block's build gives: the hook answer carrying the
/// block, how many pins it left out for the pin bounds, how many the
/// pin budget omitted and it names, and whether the block is over the
/// restore block limit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Built {
    pub answer: String,
    pub refused: usize,
    pub omitted: usize,
    pub over_limit: bool,
}

/// What a restore notes in the audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Note {
    /// The block was not built, for this reason.
    Failed(&'static str),
    /// A pin's text no longer passes the pin bounds.
    Refused,
    /// The pin budget omitted this many pins (PIN-08).
    Omitted(usize),
    /// The block is over the restore block limit (INJ-07).
    OverLimit,
}

impl Note {
    /// Its audit entry under `operation`.
    fn occurrence(self, operation: &'static str) -> Occurrence<'static> {
        let (kind, counter, detail) = match self {
            Self::Failed(detail) => (Kind::Failed, Counter::RestoreFailed, detail),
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
                return Occurrence::Counted {
                    kind: Kind::Dropped,
                    counter: Counter::RestorePinOmitted,
                    operation,
                    count,
                    detail: "pins omitted over the pin budget",
                };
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

/// The answer at `at`: a restore block of the node's qualifying pins,
/// each by its newest version no quarantine excludes (PIN-10), within the
/// pin budget `sources` and the acts set, and the recall hint, measured
/// against the restore block limit (INJ-07). After a compaction the hint
/// stands even without any pin (INJ-01); at a start or on a prompt only
/// once the personal room has history, and with neither there is no block
/// (INJ-02). A record that does not read is an error naming what failed.
pub(crate) fn build(
    store: &Store,
    node: &Node,
    sources: &Sources,
    at: At,
) -> Result<Built, RestoreError> {
    let acts = act::acts(store, node).map_err(RestoreError::Acts)?;
    // Until room joins ship, a run has a seat in its personal room alone.
    let seated = [node.personal_room()];
    let in_force = settings::in_force_from(sources, &acts);
    let budget = PinBudget {
        seated: &seated,
        max_model_tokens: limit(&in_force, "pin_budget.max_model_tokens"),
    };
    let qualifying = pin::qualifying(store, node, &acts).map_err(RestoreError::Acts)?;
    let pins = pin_lines(&qualifying, &budget);
    let hint = at == At::Compaction || has_history(store, node).map_err(RestoreError::Store)?;

    let block = block_of(&pins, hint);
    let total = limit(&in_force, "restore_block.max_model_tokens");

    Ok(Built {
        over_limit: block.as_ref().is_some_and(|b| over_limit(b, total)),
        answer: block.map_or_else(String::new, |b| answer(at, &b)),
        refused: pins.refused,
        omitted: pins.omitted_count,
    })
}

/// The block of `pins`, with the recall hint when `hint`; none with
/// neither a pin, held or omitted, nor the hint.
fn block_of(pins: &PinLines, hint: bool) -> Option<TrustedText> {
    let none = pins.lines.is_empty() && pins.omitted.is_empty();
    match (hint, none) {
        (true, _) => Some(block(&pins.lines, &pins.omitted)),
        (false, false) => Some(pins_block(&pins.lines, &pins.omitted)),
        (false, true) => None,
    }
}

/// Whether an event of `seat` is history of the personal room `room`: a
/// run seat's in it.
fn counts_as_history(seat: &StoredSeat, room: RoomId) -> bool {
    seat.room == room && !is_device_seat(seat)
}

/// Whether the personal room holds an event of a run seat: something an
/// agent run saw or produced, for recall to reach. The personal room is
/// the only room a run has a seat in until room joins ship (INJ-02).
fn has_history(store: &Store, node: &Node) -> Result<bool, StoreError> {
    for seat in store.seats()? {
        if counts_as_history(&seat, node.personal_room())
            && store
                .event(Address::new(seat.writer, Seq::FIRST))?
                .is_some()
        {
            return Ok(true);
        }
    }

    Ok(false)
}

/// The restore block `hook` returns, for a `SessionStart` that began as
/// `source`, empty when it returns none.
pub(crate) fn returned(
    home: &Home,
    sources: &Sources,
    hook: Hook,
    source: Option<&str>,
    now: u64,
) -> String {
    let on_prompt = hook == Hook::UserPromptSubmit && on_prompt(sources);

    at_of(hook, source, on_prompt).map_or_else(String::new, |at| of(home, sources, at, now))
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

/// The answer of the hook at `at` in `home`, empty when there is no
/// block. The hook fails open (I9), and each failure and each pin left
/// out is audited and counted (I6).
pub(crate) fn of(home: &Home, sources: &Sources, at: At, now: u64) -> String {
    let log = Log::new(home.audit());
    let note = |note: Note| {
        let audited = log.append(&note.occurrence(at.operation()), now);
        let _ = audited.map_err(|e| tracing::warn!(error = %e, "audit a restore refusal"));
    };
    let built = match open(home, at) {
        Ok(Some((store, node))) => build(&store, &node, sources, at),
        Ok(None) => return String::new(),
        Err(error) => Err(error),
    };

    report(built, &note)
}

/// The answer `built` gives, each failure, each pin left out, the pins
/// omitted and a block over its limit noted.
fn report(built: Result<Built, RestoreError>, note: &dyn Fn(Note)) -> String {
    match built {
        Ok(built) => {
            for _ in 0..built.refused {
                note(Note::Refused);
            }
            if built.omitted > 0 {
                note(Note::Omitted(built.omitted));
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
