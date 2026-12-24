//! What `parinn backup restore` says (ADM-06): what of the copy it would
//! reinstate, what this node holds already, each refused segment and each
//! pin that will not restore, none of them cut, and then what it recorded
//! and which rooms to name to recall what it reinstated. The copy may be
//! another node's, so no text taken from it, nor its path, reaches the
//! terminal with a character it would act on (SEC-06).

use std::fmt::Display;

use administration::backup_restore::{Done, PinOfCopy, Plan};
use administration::refused_segment::{RefusedSegment, SegmentRefusalReason};
use serde_json::{Value, json};

use crate::event::{inline, safe_json};
use crate::purge::listed;

/// Where what a refused segment holds can be recalled, whatever it is
/// refused for here: its writer is none of a new home's own, and a new home
/// holds no event of that writer yet.
const IN_A_NEW_HOME: &str = "to recall what a refused segment holds, make this backup restore in a \
                             new home: PARINN_HOME names its directory";

/// What making it asks of every other parinn process of this home: it
/// reinstates everything in one transaction.
const HOLDS_THE_HOME: &str = "while a backup restore runs, this home takes no other write: other \
                              parinn processes wait for theirs, or fail it";

/// What a home set back to an earlier state should not do where the copy
/// holds more of this node's own writers: what `--yes` records stands in
/// the device seat, maybe at a seq where the copy holds another event, so a
/// later backup restore would find two events there and record that
/// (REC-21, PEER-10).
const SET_BACK: &str = "if this home was set back to an earlier state, do not pass --yes here, but \
                        make this backup restore in a new home: what --yes records here can make \
                        every later parinn verify report the integrity status refused and exit 3";

/// What there is to say of a copy and of the plan made for it.
#[derive(Clone, Copy)]
pub(super) struct Said<'a> {
    /// The copy's directory, as the audit log names it.
    pub(super) copy: &'a str,
    pub(super) plan: &'a Plan,
    /// Whether the copy's search index was derived again in time.
    pub(super) index_checked: bool,
}

impl Said<'_> {
    /// That the copy holds nothing this node lacks; none when the plan
    /// reinstates or refuses something.
    pub(super) fn nothing(&self) -> Option<String> {
        let nothing = self.plan.reinstates_nothing() && self.plan.refused_segments.is_empty();

        nothing.then(|| {
            format!(
                "this node holds every event of the copy at {} already, and content purged \
                 here stays purged: there is nothing to reinstate",
                inline(self.copy)
            )
        })
    }

    /// What the backup restore does, or would do until it is `confirmed`,
    /// and then how to confirm it. A line that would say nothing is left
    /// out.
    pub(super) fn lines(&self, confirmed: bool) -> String {
        let plan = self.plan;
        let (reinstates, refuses) = if confirmed {
            ("reinstates", "refuses")
        } else {
            ("would reinstate", "would refuse")
        };
        let (copy, taken) = (inline(self.copy), reinstated(plan));
        let mut lines = vec![format!("a backup restore from {copy} {reinstates} {taken}")];
        if plan.already_held > 0 {
            lines.push(format!(
                "already held by this node: {}; content purged here stays purged",
                number(plan.already_held, "event")
            ));
        }
        let segments = &plan.refused_segments;
        lines.extend(segments.iter().map(|s| format!("{refuses} {}", refused(s))));
        if !segments.is_empty() {
            lines.push(IN_A_NEW_HOME.to_owned());
        }
        if !plan.pins_not_restoring.is_empty() {
            lines.push("pins of the copy that will not restore to any agent here:".to_owned());
            lines.extend(plan.pins_not_restoring.iter().map(pin));
        }
        if !self.index_checked {
            lines.push(
                "the copy's search index is unchecked, as it was not derived again in time"
                    .to_owned(),
            );
        }
        if !confirmed {
            lines.extend(how(plan).into_iter().map(str::to_owned));
        }

        lines.join("\n")
    }

    /// The same as one JSON object. It names no act, as none is taken
    /// before it is written.
    pub(super) fn json(&self) -> String {
        let plan = self.plan;
        let segments: Vec<Value> = plan.refused_segments.iter().map(refused_json).collect();
        let pins: Vec<Value> = plan.pins_not_restoring.iter().map(pin_json).collect();

        safe_json(&json!({
            "backup": self.copy,
            "made": false,
            "reinstates": {
                "events": plan.events,
                "writers": plan.reinstated.ranges.len(),
                "seats": plan.reinstated.seats.len(),
                "ranges": plan.ranges(),
                "rooms": self.rooms(),
            },
            "already_held": plan.already_held,
            "first_refused_segments": segments,
            "pins_not_restoring": pins,
            "index_checked": self.index_checked,
        }))
    }

    /// What was recorded once it was confirmed: its principal act and
    /// arrival events, or none of them where it only refused segments. Then
    /// the rooms to name to recall what it reinstated, none of them cut, as
    /// `parinn event search` reads this node's personal room unless told
    /// another.
    pub(super) fn made(&self, done: Option<&Done>) -> String {
        let Some(done) = done else {
            return "recorded the refusals; there is nothing to reinstate, so no principal act is \
                    taken"
                .to_owned();
        };
        let mut lines = format!("made the backup restore, principal act {}", done.act);
        if !done.arrivals.is_empty() {
            lines.push_str(&format!(", arrival events {}", listed(&arrivals(done))));
        }
        let rooms = self.rooms();
        if !rooms.is_empty() {
            lines.push_str(&format!(
                "\nto recall what it reinstated, name the room it lies in, as in parinn event \
                 search WORDS --room ID: {}",
                rooms.join(", ")
            ));
        }

        lines
    }

    /// The same as one JSON object, but for the rooms, which the plan's
    /// object holds.
    pub(super) fn outcome(&self, done: Option<&Done>) -> String {
        safe_json(&json!({
            "backup": self.copy,
            "made": done.is_some(),
            "act": done.map(|d| d.act.to_string()),
            "arrival_events": done.map(arrivals).unwrap_or_default(),
        }))
    }

    /// The rooms of the events it reinstates.
    fn rooms(&self) -> Vec<String> {
        self.plan.rooms.iter().map(ToString::to_string).collect()
    }
}

/// `n` of what `one` names, which takes an s but where there is one.
pub(super) fn number<N: Display + From<u8> + PartialEq>(n: N, one: &str) -> String {
    let s = if n == N::from(1) { "" } else { "s" };

    format!("{n} {one}{s}")
}

/// The last lines of a preview: what `--yes` would do, and what to know
/// before passing it.
fn how(plan: &Plan) -> Vec<&'static str> {
    let nothing = plan.reinstates_nothing();
    let claimed = plan
        .refused_segments
        .iter()
        .any(|s| s.reason == SegmentRefusalReason::ClaimsWriterOfThisNode);
    let last = if nothing {
        "there is nothing to reinstate: --yes would only record the refusals"
    } else {
        "pass --yes to make this backup restore"
    };
    let lines = [
        (!nothing).then_some(HOLDS_THE_HOME),
        claimed.then_some(SET_BACK),
        Some(last),
    ];

    lines.into_iter().flatten().collect()
}

/// The addresses of the arrival events.
fn arrivals(done: &Done) -> Vec<String> {
    done.arrivals.iter().map(ToString::to_string).collect()
}

/// The events and seats `plan` reinstates, and what they count as: no
/// agent here trusts them on their own (I8).
fn reinstated(plan: &Plan) -> String {
    let ranges = plan.ranges();
    let taken = &plan.reinstated;
    let holds_events = |seat: &&store::StoredSeat| {
        let writer = seat.writer;
        taken.ranges.iter().any(|range| range.writer == writer)
    };
    let eventless = taken.seats.iter().filter(|s| !holds_events(s)).count();
    let mut parts = Vec::new();
    if !ranges.is_empty() {
        let (events, writers) = (plan.events, ranges.len());
        parts.push(format!(
            "{} of {}, {}",
            number(events, "event"),
            number(writers, "writer"),
            listed(&ranges)
        ));
    }
    if eventless > 0 {
        let hold = if eventless == 1 { "holds" } else { "hold" };
        parts.push(format!(
            "{} that {hold} no event",
            number(eventless, "seat")
        ));
    }
    if parts.is_empty() {
        return "nothing".to_owned();
    }
    let counted = match plan.events {
        0 => "",
        1 => {
            ": it counts as received, stays untrusted for agents here, and takes no effect here if \
             it is a principal act"
        }
        _ => {
            ": they count as received, stay untrusted for agents here, and no principal act among \
             them takes effect here"
        }
    };

    format!("{}{counted}", parts.join(", and "))
}

/// One refused segment and why it is refused: every later segment of its
/// writer chains to it, and is refused with it.
pub(super) fn segment(refused: &RefusedSegment) -> String {
    let segment = &refused.segment;

    format!(
        "segment {}:{}-{} and every later one of that writer: {}",
        segment.writer,
        segment.first,
        segment.last,
        refused.reason.as_str()
    )
}

/// One refused segment, and what refusing it brings.
fn refused(refused: &RefusedSegment) -> String {
    let then = match refused.reason {
        SegmentRefusalReason::ClaimsWriterOfThisNode => {
            "; this parinn cannot reinstate this node's own writers yet"
        }
        SegmentRefusalReason::SecondEventAtOneSeq => {
            "; once it is refused, every later parinn verify reports the integrity status \
             refused and exits 3"
        }
        SegmentRefusalReason::UnsupportedVersion => "",
    };

    format!("{}{then}", segment(refused))
}

/// One refused segment as JSON.
fn refused_json(refused: &RefusedSegment) -> Value {
    json!({
        "writer": refused.segment.writer.to_string(),
        "first": refused.segment.first.get(),
        "last": refused.segment.last.get(),
        "digest": refused.digest.to_string(),
        "reason": refused.reason.as_str(),
    })
}

/// The line that names one pin of the copy.
fn pin(pin: &PinOfCopy) -> String {
    let [pin_type, text] = pin.words(inline);
    let (address, version, priority) = (pin.address(), pin.version(), pin.priority());

    format!("  {address} v{version} {pin_type} {priority}: {text}")
}

/// One pin of the copy as JSON, its words as they are: [`safe_json`] makes
/// them safe in the whole object.
fn pin_json(pin: &PinOfCopy) -> Value {
    let [pin_type, text] = pin.words(str::to_owned);

    json!({
        "address": pin.address().to_string(),
        "version": pin.version(),
        "type": pin_type,
        "priority": pin.priority(),
        "text": text,
    })
}

#[cfg(test)]
mod tests;
