//! `parinn pin add|edit|unpin|list` (§9.5): a pin is text a principal adds
//! in a widening act at a terminal (PIN-01, OWN-12), recorded as an
//! `operator` event in this node's device seat in the pin's room, the
//! personal room or one the principal created; an edit adds a version and
//! keeps every earlier one (PIN-04). No other verb, tool or file makes or
//! changes a pin but `parinn intent set`, for a room's intent, and an
//! accepted configuration (I2). `pin list` whose output is not a terminal is a
//! recall tool: it writes the events holding each pin's current version and
//! the pin candidates inside the envelope and records the recall (OWN-12,
//! RCL-07).

use std::io::Write;

use administration::act::{self, Act};
use administration::pin::{self, Candidate, Pin};
use audit::entry::{Counter, Kind, Occurrence};
use record::id::{Address, Seq, WriterId};
use redaction::Redactor;
use serde_json::json;

use crate::act::{Taking, at_terminal};
use crate::event::inline;
use crate::intent::place_intent;
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, recall, written};

/// The pin type and priority a pin takes when the person names none.
const DEFAULT_TYPE: &str = "constraint";
const DEFAULT_PRIORITY: u64 = 1;

/// What `parinn pin add` was asked to add; no room means the personal one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Add {
    pub(crate) room: Option<String>,
    pub(crate) pin_type: String,
    pub(crate) priority: u64,
    pub(crate) text: String,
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
                if add.pin_type == pin::INTENT {
                    return Err("an intent is set with parinn intent set".to_owned());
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

/// `parinn pin add|edit|unpin|list`.
pub(crate) fn pin(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match args.next().as_deref() {
        Some("add") => add(args, ctx, stdout, stderr),
        Some("edit") => edit(args, ctx, stdout, stderr),
        Some("unpin") => unpin(args, ctx, stdout, stderr),
        Some("list") => list(args, ctx, stdout, stderr),
        _ => {
            let _ = writeln!(stderr, "parinn pin: want add, edit, unpin or list");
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
    if let Err(refusal) = pin::check_text(&parsed.text) {
        return rejected(ctx, OP, refusal.detail(), EXIT_USAGE, stderr);
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let address = match place(&mut taking, ctx, OP, parsed, stderr) {
        Ok(a) => a,
        Err(code) => return code,
    };

    written(writeln!(stdout, "pinned at {address}"), stderr)
}

/// The pin act for `parsed`, after every check `parinn pin add` makes,
/// each refusal audited and counted.
fn checked(
    taking: &Taking,
    ctx: &Context,
    operation: &'static str,
    parsed: Add,
    stderr: &mut dyn Write,
) -> Result<(Act, WriterId), u8> {
    if !pin::is_type(&parsed.pin_type) {
        return Err(rejected(
            ctx,
            operation,
            "no such pin type",
            EXIT_USAGE,
            stderr,
        ));
    }
    check_pin_text(taking, ctx, operation, &parsed.text, stderr)?;
    // Until a device seat can join a room, the principal has a device seat
    // of this node, and so the pin capability, in the personal room and in
    // each room they created here (LANE-23, LANE-26).
    let seats = taking
        .node
        .device_seats(&taking.store)
        .map_err(|e| failed(operation, &e, stderr))?;
    let room = parsed
        .room
        .unwrap_or_else(|| taking.node.personal_room().to_string());
    let Some((_, writer)) = seats.into_iter().find(|(r, _)| r.to_string() == room) else {
        return Err(rejected(
            ctx,
            operation,
            "no pin capability in that room",
            EXIT_FAILURE,
            stderr,
        ));
    };
    let act = Act::PinAdd {
        room,
        pin_type: parsed.pin_type,
        priority: parsed.priority,
        text: parsed.text,
    };

    Ok((act, writer))
}

/// Every check a pin version's `text` passes before an act records it,
/// each refusal audited and counted.
fn check_pin_text(
    taking: &Taking,
    ctx: &Context,
    operation: &'static str,
    text: &str,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    if let Err(refusal) = pin::check_text(text) {
        return Err(rejected(
            ctx,
            operation,
            refusal.detail(),
            EXIT_USAGE,
            stderr,
        ));
    }
    if holds_secret(taking, ctx, operation, text, stderr)? {
        return Err(rejected(
            ctx,
            operation,
            "pin text holds a secret",
            EXIT_USAGE,
            stderr,
        ));
    }

    Ok(())
}

/// Whether the redaction rules in force would change `text`, which is
/// then stored neither verbatim with a secret nor altered (SEC-08,
/// PIN-03). Errs, with the exit code reported, while the principal's
/// configuration fails or the redaction rule set does not compile.
pub(crate) fn holds_secret(
    taking: &Taking,
    ctx: &Context,
    operation: &'static str,
    text: &str,
    stderr: &mut dyn Write,
) -> Result<bool, u8> {
    // While the principal's configuration fails, its redaction patterns
    // are unknown, so no text is checked against them (SEC-08).
    let loaded = &taking.settings.loaded;
    if loaded.principal_layer_failed() {
        return Err(crate::invalid_layers(operation, loaded, stderr));
    }
    let redactor = crate::ingest_command::redactor(ctx, &taking.settings.resolved.settings, stderr);
    let changed = |r: Redactor| {
        let redacted = r.redact_text(text);
        redacted.text != text || redacted.limited
    };

    redactor
        .map(changed)
        .map_err(|e| failed(operation, &e, stderr))
}

/// Reads the arguments of `parinn pin edit` and `unpin`: the pin's
/// address, then for an edit its new text. Neither takes a flag, as a
/// pin's type, priority and room change only by an unpin then a new pin
/// (PIN-04).
fn parse_change(
    args: impl Iterator<Item = String>,
    with_text: bool,
) -> Result<(Address, String), String> {
    let args: Vec<String> = args.collect();
    if let Some(flag) = args.iter().find(|a| a.starts_with("--")) {
        return Err(format!(
            "unknown flag {flag:?}: a pin keeps its type, priority and room; unpin it and add a new pin"
        ));
    }
    let (address, text) = match (args.as_slice(), with_text) {
        ([address, text], true) => (address, text.clone()),
        ([address], false) => (address, String::new()),
        (_, true) => return Err("want the pin's address and its new text".to_owned()),
        (_, false) => return Err("want the pin's address".to_owned()),
    };
    let (address, _) = Address::parse(address).map_err(|e| e.to_string())?;

    Ok((address, text))
}

/// The home opened for an act on the pin at `address`, and that pin's
/// type and writer, the writer its acts are in. The pin must be pinned
/// here: a pin of no such address, or unpinned, is refused, audited and
/// counted.
fn held(
    ctx: &Context,
    operation: &'static str,
    address: Address,
    stderr: &mut dyn Write,
) -> Result<(Taking, String, WriterId), u8> {
    let taking = Taking::open(ctx).map_err(|e| failed(operation, &e, stderr))?;
    let pins = pin::acts(&taking.store, &taking.node)
        .map_err(|e| failed(operation, &e, stderr))
        .map(|acts| pin::pins(&acts))?;
    let found = pin::find(&pins, address).map(|p| (p.pin_type.clone(), p.writer));
    let Some((pin_type, writer)) = found else {
        return Err(rejected(
            ctx,
            operation,
            "no such pin, or it is unpinned",
            EXIT_FAILURE,
            stderr,
        ));
    };

    Ok((taking, pin_type, writer))
}

fn edit(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin edit";
    let (address, text) = match parse_change(args, true) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    let taken = at_terminal(ctx, OP, stderr)
        .and_then(|()| held(ctx, OP, address, stderr))
        .and_then(|(mut taking, pin_type, writer)| {
            if pin_type == "verdict" {
                let why = "a verdict is not edited";
                return Err(rejected(ctx, OP, why, EXIT_FAILURE, stderr));
            }
            check_pin_text(&taking, ctx, OP, &text, stderr)?;
            let act = Act::PinEdit { pin: address, text };
            taking.take_in(ctx, OP, writer, &act, stderr)
        });

    match taken {
        Ok(_) => written(writeln!(stdout, "edited {address}"), stderr),
        Err(code) => code,
    }
}

fn unpin(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin unpin";
    let (address, _) = match parse_change(args, false) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    let taken = at_terminal(ctx, OP, stderr)
        .and_then(|()| held(ctx, OP, address, stderr))
        .and_then(|(mut taking, pin_type, writer)| {
            let act = if pin_type == "verdict" {
                Act::VerdictUnpin { pin: address }
            } else {
                Act::PinUnpin { pin: address }
            };
            taking.take_in(ctx, OP, writer, &act, stderr)
        });

    match taken {
        Ok(_) => written(writeln!(stdout, "unpinned {address}"), stderr),
        Err(code) => code,
    }
}

/// Adds the pin `parsed` as the person's pin act, after every check.
pub(crate) fn place(
    taking: &mut Taking,
    ctx: &Context,
    operation: &'static str,
    parsed: Add,
    stderr: &mut dyn Write,
) -> Result<Address, u8> {
    let (act, writer) = checked(taking, ctx, operation, parsed, stderr)?;

    taking.take_in(ctx, operation, writer, &act, stderr)
}

/// The pins the recorded `settings` declare, as adds.
fn declared_adds(settings: &serde_json::Value) -> Vec<(String, Add)> {
    pin::declared(settings)
        .into_iter()
        .map(|d| {
            let add = Add {
                room: None,
                pin_type: d.pin_type,
                priority: d.priority,
                text: d.text,
            };
            (d.slot, add)
        })
        .collect()
}

/// Checks each pin the recorded `settings` declare as `parinn pin add`
/// would, before the acceptance records them: no pin text with a secret
/// or a restore block delimiter reaches the record in a settings act
/// (SEC-08, INJ-08).
pub(crate) fn vet_declared(
    taking: &Taking,
    ctx: &Context,
    operation: &'static str,
    settings: &serde_json::Value,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    for (_, add) in declared_adds(settings) {
        checked(taking, ctx, operation, add, stderr)?;
    }

    Ok(())
}

/// Adds each pin the recorded `settings` declare whose text no pin of
/// the personal room holds, in slot order, as `place` adds one, and
/// returns how many it added. It does not add again a pin the person
/// unpinned or edited: one that `before`, the settings of the acceptance
/// before this one, declared under the same slot with that text, where the
/// most recently added pin that had a version with it has the declared pin
/// type and pin priority. A pin held already with another pin type
/// or pin priority is said so: a pin keeps both, and only an unpin then a
/// new pin changes them (PIN-01, ADM-04, PIN-04). So is an intent while
/// the room has one, which it keeps (LANE-35).
pub(crate) fn place_declared(
    taking: &mut Taking,
    ctx: &Context,
    operation: &'static str,
    settings: &serde_json::Value,
    before: &serde_json::Value,
    stderr: &mut dyn Write,
) -> Result<usize, u8> {
    let acts = act::acts(&taking.store, &taking.node).map_err(|e| failed(operation, &e, stderr))?;
    let held = pin::pins(&acts);
    let before = declared_adds(before);
    let mut added = 0;
    let mut placed: Vec<String> = Vec::new();
    for (slot, add) in declared_adds(settings) {
        let declared_before = before.iter().any(|(s, b)| *s == slot && b.text == add.text);
        let differs = |p: &&Pin| p.pin_type != add.pin_type || p.priority != add.priority;
        // Of the pins with its text, the declared pin itself comes first.
        let same_text = held.iter().filter(|p| p.text == add.text);
        match same_text.min_by_key(differs) {
            Some(p) if differs(&p) => {
                // Audited and counted: only an unpin then a new pin changes
                // either (PIN-04).
                rejected(
                    ctx,
                    operation,
                    "a pin keeps its pin type and pin priority; unpin it to replace it",
                    crate::EXIT_OK,
                    stderr,
                );
            }
            Some(_) => {}
            None if placed.contains(&add.text) => {}
            None if declared_before
                && pin::last_pinned_as(&acts, &add.text, &add.pin_type, add.priority) => {}
            None => {
                let text = add.text.clone();
                let address = if add.pin_type == pin::INTENT {
                    place_intent(taking, ctx, operation, add, stderr)?
                } else {
                    Some(place(taking, ctx, operation, add, stderr)?)
                };
                if address.is_some() {
                    placed.push(text);
                    added += 1;
                }
            }
        }
    }

    Ok(added)
}

/// What `parinn pin list` was asked: the JSON form, and where an
/// earlier listing that was not a terminal's stopped.
struct Listing {
    as_json: bool,
    cursor: Option<String>,
}

/// Reads the arguments of `parinn pin list`; `--cursor` goes on from a
/// listing whose output was not a terminal, so a terminal takes none.
fn parse_list(mut args: impl Iterator<Item = String>, terminal: bool) -> Result<Listing, String> {
    let mut listing = Listing {
        as_json: false,
        cursor: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => listing.as_json = true,
            "--cursor" if !terminal => {
                listing.cursor = Some(args.next().ok_or("--cursor wants a value")?);
            }
            flag => return Err(format!("unknown flag {flag:?}")),
        }
    }

    Ok(listing)
}

fn list(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin list";
    let Listing { as_json, cursor } = match parse_list(args, ctx.terminal) {
        Ok(listing) => listing,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    let taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    // A listing off a terminal is a recall, which extends to none of the
    // principal's rooms the agent has no seat in (RCL-05): the personal
    // room's pins alone.
    let acts = match ctx.terminal {
        true => pin::acts(&taking.store, &taking.node),
        false => act::acts(&taking.store, &taking.node),
    };
    let read = |e: administration::AdminError| failed(OP, &e, stderr);
    let candidates = pin::candidates(&taking.store, &taking.node);
    let both = acts.and_then(|a| candidates.map(|c| (pin::pins(&a), c)));
    let personal = taking.node.personal_room().to_string();

    both.map_err(read).map_or_else(
        |code| code,
        |(p, c)| match ctx.terminal {
            true => written(write_listing(&personal, &p, &c, as_json, stdout), stderr),
            false => recall_listing(ctx, taking, &p, &c, cursor.as_deref(), stdout, stderr),
        },
    )
}

/// Writes the events that hold `pins` and `candidates` inside the
/// envelope, the form `--json` or not, and records the recall (OWN-12).
fn recall_listing(
    ctx: &Context,
    taking: Taking,
    pins: &[Pin],
    candidates: &[Candidate],
    cursor: Option<&str>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin list";
    let writer = taking.node.device_writer();
    let seqs: Vec<Seq> = pins
        .iter()
        .map(|p| p.current)
        .chain(candidates.iter().map(|c| c.address.seq))
        .collect();
    let mut server = recall::verb_server(ctx, &taking.home, taking.store, &taking.node, stderr);
    let envelope = server.recall_pins(writer, &seqs, cursor);
    recall::audit_notes(ctx, &server.take_notes());

    match envelope {
        Ok(envelope) => written(writeln!(stdout, "{envelope}"), stderr),
        Err(e) => failed(OP, &e, stderr),
    }
}

/// Audits and counts a refused pin act as `detail` says, and exits `code`.
pub(crate) fn rejected(
    ctx: &Context,
    operation: &'static str,
    detail: &'static str,
    code: u8,
    stderr: &mut dyn Write,
) -> u8 {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::PrincipalActRefused,
        operation,
        detail,
    };
    let audited = ctx
        .audit(&occurrence)
        .map_err(|e| format!("; audit it: {e}"));
    let also = audited.err().unwrap_or_default();
    let _ = writeln!(stderr, "parinn {operation}: refused: {detail}{also}");

    code
}

/// Writes `pins`, then the pin candidates, one a line, or as one JSON
/// object. A pin is shown by its address and current version, with its
/// room when that is not `personal`, the personal room; JSON holds every
/// version (PIN-04). A candidate is shown with provenance `assistant`,
/// marked untrusted (PIN-02).
fn write_listing(
    personal: &str,
    pins: &[Pin],
    candidates: &[Candidate],
    as_json: bool,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    if as_json {
        let pins: Vec<_> = pins.iter().map(as_value).collect();
        let candidates: Vec<_> = candidates.iter().map(candidate_value).collect();
        return writeln!(out, "{}", json!({"pins": pins, "candidates": candidates}));
    }
    for pin in pins {
        let address = Address::new(pin.writer, pin.seq);
        let (version, kind, priority) = (pin.version(), &pin.pin_type, pin.priority);
        let standing = if pin.qualifies() {
            "qualifying"
        } else {
            "not restoring"
        };
        let room = if pin.room == personal {
            String::new()
        } else {
            format!(" in room {}", pin.room)
        };
        let line = format!(
            "{address} v{version} {kind} {priority}{room} {standing}: {}",
            pin.text
        );
        writeln!(out, "{line}")?;
    }
    for c in candidates {
        let line = format!(
            "candidate {} {} assistant untrusted: {}",
            c.address,
            c.pin_type,
            inline(&c.text)
        );
        writeln!(out, "{line}")?;
    }

    Ok(())
}

fn candidate_value(c: &Candidate) -> serde_json::Value {
    json!({
        "address": c.address.to_string(),
        "type": c.pin_type,
        "text": c.text,
        "provenance": "assistant",
        "trust": "untrusted",
    })
}

fn as_value(pin: &Pin) -> serde_json::Value {
    json!({
        "address": Address::new(pin.writer, pin.seq).to_string(),
        "version": pin.version(),
        "versions": pin.versions().collect::<Vec<_>>(),
        "room": pin.room,
        "type": pin.pin_type,
        "priority": pin.priority,
        "text": pin.text,
        "qualifying": pin.qualifies(),
    })
}

#[cfg(test)]
mod tests;
