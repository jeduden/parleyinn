//! `parinn intent set` (§9.5): the owner of a room sets its intent, its
//! lead pin, of type `intent` and at the highest pin priority, in a
//! widening principal act at a terminal (LANE-20, LANE-26, OWN-12). A
//! room has at most one (LANE-35): `parinn pin edit` revises it, each
//! edit a new version (PIN-04).

use std::io::Write;

use administration::pin;
use record::id::{Address, RoomId};
use serde_json::json;

use crate::act::{Taking, at_terminal};
use crate::pin::{Add, place, rejected};
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, written};

const OP: &str = "intent set";

/// The highest pin priority: lower goes first.
const HIGHEST: u64 = 0;

/// Why a second intent for a room is refused (LANE-35).
pub(crate) const HAS_INTENT: &str =
    "the room has an intent already: revise it with parinn pin edit";

/// What `parinn intent set` was asked.
struct Set {
    room: RoomId,
    text: String,
    as_json: bool,
}

/// Reads the arguments of `parinn intent set`: the room's id, then the
/// intent's text, which is stored verbatim, and `--json`.
fn parse_set(args: impl Iterator<Item = String>) -> Result<Set, String> {
    let (flags, words): (Vec<String>, Vec<String>) = args.partition(|a| a.starts_with("--"));
    if let Some(flag) = flags.iter().find(|f| *f != "--json") {
        return Err(format!("unknown flag {flag:?}"));
    }
    let [room, text] = words.as_slice() else {
        return Err("want the room's id and the intent's text".to_owned());
    };

    Ok(Set {
        room: RoomId::parse(room).map_err(|_| "the first argument is no room id".to_owned())?,
        text: text.clone(),
        as_json: !flags.is_empty(),
    })
}

/// `parinn intent set`.
pub(crate) fn intent(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    if args.next().as_deref() != Some("set") {
        let _ = writeln!(stderr, "parinn intent: want set");
        return EXIT_USAGE;
    }
    let asked = match parse_set(args) {
        Ok(asked) => asked,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    let address = match at_terminal(ctx, OP, stderr).and_then(|()| set(ctx, &asked, stderr)) {
        Ok(address) => address.to_string(),
        Err(code) => return code,
    };
    let line = if asked.as_json {
        json!({"address": address, "version": 1, "room": asked.room.to_string()}).to_string()
    } else {
        format!("intent set, pinned at {address}")
    };

    written(writeln!(stdout, "{line}"), stderr)
}

/// Pins the intent `asked` gives, unless its room has one, and returns
/// the pin's address.
fn set(ctx: &Context, asked: &Set, stderr: &mut dyn Write) -> Result<Address, u8> {
    let mut taking = Taking::open(ctx).map_err(|e| failed(OP, &e, stderr))?;
    let intent = Add {
        room: Some(asked.room.to_string()),
        pin_type: pin::INTENT.to_owned(),
        priority: HIGHEST,
        text: asked.text.clone(),
    };

    // Until a device seat can join a room, a room in which this node's
    // device seat has the pin capability `place` checks is one its
    // principal owns (LANE-23).
    let placed = place_intent(&mut taking, ctx, OP, intent, stderr)?.ok_or(EXIT_FAILURE)?;
    taking.all_noted()?;

    Ok(placed)
}

/// Adds the pin `intent` as `place` does and returns its address; none,
/// audited and counted, when its room has an intent, which it keeps
/// (LANE-35). Of two commands that add one at once, the later act is
/// void, so the pin list is read again once the act is recorded; the
/// audit log notes the void act too, then its refusal (OPS-07).
pub(crate) fn place_intent(
    taking: &mut Taking,
    ctx: &Context,
    operation: &'static str,
    intent: Add,
    stderr: &mut dyn Write,
) -> Result<Option<Address>, u8> {
    let personal = || taking.node.personal_room().to_string();
    let room = intent.room.clone().unwrap_or_else(personal);
    let mut placed = None;
    if held(taking, operation, &room, stderr)?.is_none() {
        let address = place(taking, ctx, operation, intent, stderr)?;
        placed = held(taking, operation, &room, stderr)?.filter(|kept| *kept == address);
    }
    if placed.is_none() {
        rejected(ctx, operation, HAS_INTENT, EXIT_FAILURE, stderr);
    }

    Ok(placed)
}

/// The address of the intent on `room`'s pin list, if the room has one.
fn held(
    taking: &Taking,
    operation: &'static str,
    room: &str,
    stderr: &mut dyn Write,
) -> Result<Option<Address>, u8> {
    let acts = pin::acts(&taking.store, &taking.node).map_err(|e| failed(operation, &e, stderr))?;

    Ok(pin::intent_of(&pin::pins(&acts), room).map(|p| Address::new(p.writer, p.seq)))
}

#[cfg(test)]
mod tests;
