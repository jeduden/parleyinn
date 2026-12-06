//! `parinn pin add|list` (§9.5): a pin is text a principal adds in a
//! widening act at a terminal (PIN-01, OWN-12), recorded as an
//! `operator` event in this node's device seat. No other verb, tool or
//! file makes a pin (I2).

use std::io::Write;

use administration::act::{self, Act};
use administration::pin::{self, Pin};
use serde_json::json;

use crate::act::{Taking, at_terminal};
use crate::{Context, EXIT_USAGE, failed, json_flag, written};

/// The pin type and priority a pin takes when the person names none.
const DEFAULT_TYPE: &str = "constraint";
const DEFAULT_PRIORITY: u64 = 1;

/// What `parinn pin add` was asked to add; no room means the personal one.
#[derive(Debug, PartialEq, Eq)]
struct Add {
    room: Option<String>,
    pin_type: String,
    priority: u64,
    text: String,
}

/// Reads the arguments of `parinn pin add`: flags, then the text, which
/// is stored verbatim.
fn parse_add(args: impl Iterator<Item = String>) -> Result<Add, String> {
    let mut args = args;
    let mut add = Add {
        room: None,
        pin_type: DEFAULT_TYPE.to_owned(),
        priority: DEFAULT_PRIORITY,
        text: String::new(),
    };
    let mut text = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--room" => add.room = Some(args.next().ok_or("--room wants a room id")?),
            "--type" => {
                add.pin_type = args.next().ok_or("--type wants a pin type")?;
                if !pin::is_type(&add.pin_type) {
                    return Err(format!("{:?} is no pin type", add.pin_type));
                }
            }
            "--priority" => {
                let n = args.next().ok_or("--priority wants a number")?;
                add.priority = n.parse().map_err(|_| format!("{n:?} is no priority"))?;
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag:?}")),
            _ if text.is_some() => return Err("want one text".to_owned()),
            _ => text = Some(arg),
        }
    }
    add.text = text.ok_or("want the pin's text")?;

    Ok(add)
}

/// `parinn pin add|list`.
pub(crate) fn pin(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match args.next().as_deref() {
        Some("add") => add(args, ctx, stdout, stderr),
        Some("list") => list(args, ctx, stdout, stderr),
        _ => {
            let _ = writeln!(stderr, "parinn pin: want add or list");
            EXIT_USAGE
        }
    }
}

fn add(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin add";
    let parsed = match parse_add(args) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let room = parsed
        .room
        .unwrap_or_else(|| taking.node.personal_room().to_string());
    let act = Act::PinAdd {
        room,
        pin_type: parsed.pin_type,
        priority: parsed.priority,
        text: parsed.text,
    };
    let address = match taking.take(ctx, OP, &act, stderr) {
        Ok(a) => a,
        Err(code) => return code,
    };

    written(writeln!(stdout, "pinned at {address}"), stderr)
}

fn list(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin list";
    let Some(as_json) = json_flag(OP, args, stderr) else {
        return EXIT_USAGE;
    };
    let taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let acts = act::acts(&taking.store, &taking.node);
    let pins = acts
        .map(|acts| pin::pins(&acts))
        .map_err(|e| failed(OP, &e, stderr));

    pins.map_or_else(
        |code| code,
        |p| written(write_pins(&p, as_json, stdout), stderr),
    )
}

/// Writes `pins`, one a line, or as one JSON array.
fn write_pins(pins: &[Pin], as_json: bool, out: &mut dyn Write) -> std::io::Result<()> {
    if as_json {
        let items: Vec<_> = pins.iter().map(as_value).collect();
        return writeln!(out, "{}", json!(items));
    }
    for pin in pins {
        let (seq, kind, priority) = (pin.seq, &pin.pin_type, pin.priority);
        let standing = if pin.qualifies() {
            "qualifying"
        } else {
            "not restoring"
        };
        let line = format!("{seq} {kind} {priority} {standing}: {}", pin.text);
        writeln!(out, "{line}")?;
    }

    Ok(())
}

fn as_value(pin: &Pin) -> serde_json::Value {
    json!({
        "seq": pin.seq.to_string(),
        "room": pin.room,
        "type": pin.pin_type,
        "priority": pin.priority,
        "text": pin.text,
        "qualifying": pin.qualifies(),
    })
}

#[cfg(test)]
mod tests;
