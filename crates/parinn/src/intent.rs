//! `parinn intent set` (§9.5): the owner of a room sets its intent, its
//! lead pin, of type `intent` and at the highest pin priority, in a
//! widening principal act at a terminal (LANE-20, LANE-26, OWN-12). A
//! room has at most one (LANE-35): `parinn pin edit` revises it, each
//! edit a new version (PIN-04).

use std::io::Write;

use administration::{act, pin};
use record::id::{Address, RoomId};
use serde_json::json;

use crate::act::{Taking, at_terminal};
use crate::pin::{Add, HAS_INTENT, place, rejected};
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, written};

const OP: &str = "intent set";

/// The highest pin priority: lower goes first.
const HIGHEST: u64 = 0;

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
        room: RoomId::parse(room).map_err(|_| format!("{room:?} is no room id"))?,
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
    let acts = act::acts(&taking.store, &taking.node).map_err(|e| failed(OP, &e, stderr))?;
    let room = asked.room.to_string();
    if pin::intent_of(&pin::pins(&acts), &room).is_some() {
        return Err(rejected(ctx, OP, HAS_INTENT, EXIT_FAILURE, stderr));
    }
    let intent = Add {
        room: Some(room),
        pin_type: pin::INTENT.to_owned(),
        priority: HIGHEST,
        text: asked.text.clone(),
    };

    // Until joins ship, a room in which this node's device seat has the
    // pin capability `place` checks is one its principal owns (LANE-23).
    place(&mut taking, ctx, OP, intent, stderr)
}

#[cfg(test)]
mod tests;
