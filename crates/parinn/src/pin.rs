//! `parinn pin add|edit|unpin|list` (§9.5): a pin is text a principal adds
//! in a widening act at a terminal (PIN-01, OWN-12), recorded as an
//! `operator` event in this node's device seat in the pin's room, the
//! personal room or one the principal created; an edit adds a version and
//! keeps every earlier one (PIN-04). No other verb, tool or file makes or
//! changes a pin but `parinn intent set`, for a room's intent, and an
//! accepted configuration (I2). `pin list` names the version each pin
//! restores by (PIN-10) and shows no quarantined text (VIEW-11). Where its
//! output is not a terminal it is a recall tool: it writes the events
//! holding each pin's newest version and the pin candidates inside the
//! envelope and records the recall (OWN-12, RCL-07).

use std::collections::BTreeSet;
use std::io::Write;

use administration::AdminError;
use administration::act::{self, Act, Recorded};
use administration::pin::{self, Candidate, Pin, PinWriters};
use administration::quarantine::Quarantine;
use audit::entry::{Counter, Kind, Occurrence};
use record::id::{Address, RoomId, Seq, WriterId};
use redaction::Redactor;
use serde_json::json;

use crate::act::{Taking, at_terminal};
use crate::event::inline;
use crate::intent::place_intent;
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, recall, written};

/// A node's pins, as the acts recorded so far leave them.
pub(crate) struct Pins {
    /// The pin list, each pin at its newest version.
    pub(crate) listed: Vec<Pin>,
    /// The pins that qualify, each at the version it restores by.
    pub(crate) qualifying: Vec<Pin>,
    /// The writers of their acts.
    pub(crate) writers: PinWriters,
}

impl Pins {
    /// The pins in the personal room of the node `taking` holds open.
    pub(crate) fn of(taking: &Taking) -> Result<Self, AdminError> {
        Self::by(taking, &act::acts(&taking.store, &taking.node)?)
    }

    /// Those, then the pins in each other room this node has a device seat
    /// in, which restore to each run that has had a seat there (PIN-10).
    pub(crate) fn of_every_room(taking: &Taking) -> Result<Self, AdminError> {
        Self::by(taking, &pin::acts(&taking.store, &taking.node)?)
    }

    /// The pins `acts` leave.
    fn by(taking: &Taking, acts: &[Recorded]) -> Result<Self, AdminError> {
        Ok(Self {
            listed: pin::pins(acts),
            qualifying: pin::qualifying(&taking.store, &taking.node, acts)?.to_vec(),
            writers: PinWriters::of(&taking.store, acts)?,
        })
    }

    /// `listed`, a pin of the pin list, at the version it restores by;
    /// none when it does not restore.
    pub(crate) fn restoring(&self, listed: &Pin) -> Option<&Pin> {
        pin::find(&self.qualifying, Address::new(listed.writer, listed.seq))
    }
}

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
    let placed = place(&mut taking, ctx, OP, parsed, stderr);
    let address = match placed.and_then(|a| taking.all_noted().map(|()| a)) {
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
            let recorded = taking.take_in(ctx, OP, writer, &act, stderr)?;
            say_if_excluded(&taking, ctx, OP, recorded, stderr);
            taking.all_noted()?;

            Ok(recorded)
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
            taking.take_in(ctx, OP, writer, &act, stderr)?;

            taking.all_noted()
        });

    match taken {
        Ok(_) => written(writeln!(stdout, "unpinned {address}"), stderr),
        Err(code) => code,
    }
}

/// Adds the pin `parsed` as the person's pin act, after every check. The
/// verb asks `Taking::all_noted` once its last pin is placed (OPS-07).
pub(crate) fn place(
    taking: &mut Taking,
    ctx: &Context,
    operation: &'static str,
    parsed: Add,
    stderr: &mut dyn Write,
) -> Result<Address, u8> {
    let (act, writer) = checked(taking, ctx, operation, parsed, stderr)?;
    let address = taking.take_in(ctx, operation, writer, &act, stderr)?;
    say_if_excluded(taking, ctx, operation, address, stderr);

    Ok(address)
}

/// Says when a quarantine in force excludes the pin version just recorded
/// at `address` from a restore block (SEC-12); pins that cannot be read
/// are said so, audited and counted (I6). The act stands whatever is
/// said, so no exit code changes. A second intent is on no pin list, and
/// `place_intent` says so.
fn say_if_excluded(
    taking: &Taking,
    ctx: &Context,
    operation: &'static str,
    address: Address,
    stderr: &mut dyn Write,
) {
    let pins = match Pins::of_every_room(taking) {
        Ok(pins) => pins,
        Err(e) => {
            let also = also_unaudited(ctx.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::PinsUnread,
                operation,
                detail: "the pins cannot be read after the act was recorded",
            }));
            let why = format!("the act is recorded, but the pins cannot be read: {e}{also}");
            let _ = writeln!(stderr, "parinn {operation}: {why}");
            return;
        }
    };
    let stands_there = |p: &Pin| Address::new(p.writer, p.current) == address;
    let recorded = pins.listed.iter().find(|p| stands_there(p));
    let Some(pin) = recorded.filter(|p| pin::restores(&p.pin_type)) else {
        return;
    };
    if !pins.restoring(pin).is_some_and(stands_there) {
        let _ = writeln!(
            stderr,
            "parinn {operation}: pin {} does not restore by version {}: \
             a quarantine covers that version; see parinn pin list and parinn \
             quarantine list",
            Address::new(pin.writer, pin.seq),
            pin.version()
        );
    }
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
    let pins = match ctx.terminal {
        true => Pins::of_every_room(&taking),
        false => Pins::of(&taking),
    };
    let listed = pins
        .and_then(|pins| Listed::of(&taking, pins))
        .map_err(|e| failed(OP, &e, stderr));

    listed.map_or_else(
        |code| code,
        |listed| match ctx.terminal {
            true => written(listed.write(as_json, stdout), stderr),
            false => recall_listing(ctx, taking, &listed, cursor.as_deref(), stdout, stderr),
        },
    )
}

/// Writes the events that hold the pins and candidates `listed` inside
/// the envelope, the form `--json` or not, and records the recall
/// (OWN-12).
fn recall_listing(
    ctx: &Context,
    taking: Taking,
    listed: &Listed,
    cursor: Option<&str>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "pin list";
    let writer = taking.node.device_writer();
    let pins = listed.pins.listed.iter().map(|p| p.current);
    let candidates = listed.candidates.iter().map(|c| c.address.seq);
    let seqs: Vec<Seq> = pins.chain(candidates).collect();
    let mut server = recall::verb_server(ctx, &taking.home, taking.store, &taking.node, stderr);
    let envelope = server.recall_pins(writer, &seqs, cursor);
    recall::audit_notes(ctx, &server.take_notes());

    match envelope {
        Ok(envelope) => written(writeln!(stdout, "{envelope}"), stderr),
        Err(e) => failed(OP, &e, stderr),
    }
}

/// What a message on stderr adds when the audit log did not take the entry
/// of what it says; nothing when it did.
pub(crate) fn also_unaudited<T>(audited: Result<T, Box<dyn std::error::Error>>) -> String {
    let unaudited = audited.err().map(|e| format!("; audit it: {e}"));

    unaudited.unwrap_or_default()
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
    let also = also_unaudited(ctx.audit(&occurrence));
    let _ = writeln!(stderr, "parinn {operation}: refused: {detail}{also}");

    code
}

/// What `parinn pin list` lists: a node's pins and pin candidates, and the
/// addresses of those of their events that are quarantined.
struct Listed {
    /// The personal room: only the line of a pin elsewhere names its room.
    personal: RoomId,
    pins: Pins,
    candidates: Vec<Candidate>,
    quarantined: BTreeSet<Address>,
    /// How many pins were recorded under a device key a node identity
    /// change replaced, which are not among `pins`.
    under_replaced_keys: usize,
}

impl Listed {
    /// What the node `taking` holds open has to list, `pins` of its pins.
    fn of(taking: &Taking, pins: Pins) -> Result<Self, AdminError> {
        let candidates = pin::candidates(&taking.store, &taking.node)?;
        let quarantine = Quarantine::load(&taking.store, taking.node.personal_room())?;
        let versions = pins
            .listed
            .iter()
            .flat_map(|p| p.seqs().map(|seq| Address::new(p.writer, seq)));
        let mut quarantined = BTreeSet::new();
        for address in versions.chain(candidates.iter().map(|c| c.address)) {
            if quarantine.holds(address)? {
                quarantined.insert(address);
            }
        }

        Ok(Self {
            personal: taking.node.personal_room(),
            pins,
            candidates,
            quarantined,
            under_replaced_keys: pin::under_replaced_keys(&taking.store, &taking.node)?,
        })
    }

    /// `text`, which the event at `address` holds, unless that event is
    /// quarantined: only the forensic view shows its content (VIEW-11).
    fn text_at<'a>(&self, address: Address, text: &'a str) -> Option<&'a str> {
        (!self.quarantined.contains(&address)).then_some(text)
    }

    /// The text of the version `pin` stands at, unless it is quarantined.
    fn text_of<'a>(&self, pin: &'a Pin) -> Option<&'a str> {
        self.text_at(Address::new(pin.writer, pin.current), &pin.text)
    }

    /// Writes the pins, then the pin candidates, one a line, or as one
    /// JSON object. JSON holds every version of a pin (PIN-04). A
    /// candidate is shown with provenance `assistant`, marked untrusted
    /// (PIN-02). It then counts the pins it leaves out (I6).
    fn write(&self, as_json: bool, out: &mut dyn Write) -> std::io::Result<()> {
        let (pins, candidates) = (self.pins.listed.iter(), self.candidates.iter());
        if as_json {
            let pins: Vec<_> = pins.map(|p| self.pin_value(p)).collect();
            let candidates: Vec<_> = candidates.map(|c| self.candidate_value(c)).collect();
            let listed = json!({
                "pins": pins,
                "candidates": candidates,
                "pins_before_node_identity_change": self.under_replaced_keys,
            });

            return writeln!(out, "{listed}");
        }
        let lines = pins.map(|p| self.pin_line(p));
        for line in lines.chain(candidates.map(|c| self.candidate_line(c))) {
            writeln!(out, "{line}")?;
        }
        let left = self.under_replaced_keys;
        if left > 0 {
            let (pins, do_not) = match left {
                1 => ("pin", "does not"),
                _ => ("pins", "do not"),
            };
            writeln!(
                out,
                "not listed: {left} {pins} recorded under a device key a node identity change \
                 replaced, which {do_not} restore on this node"
            )?;
        }

        Ok(())
    }

    /// The line of `pin`: its address, its newest version, pin type and
    /// pin priority, its room when that is not the personal room, how it
    /// stands, and the text of the version it restores by, or of the newest
    /// when by none.
    fn pin_line(&self, pin: &Pin) -> String {
        let restoring = self.pins.restoring(pin);
        let text = self
            .text_of(restoring.unwrap_or(pin))
            .map_or_else(String::new, |text| format!(": {text}"));
        let (address, version) = (Address::new(pin.writer, pin.seq), pin.version());
        let (kind, priority) = (&pin.pin_type, pin.priority);
        let room = if pin.room == self.personal.to_string() {
            String::new()
        } else {
            format!(" in room {}", pin.room)
        };
        let standing = self.standing(pin, restoring);

        format!("{address} v{version} {kind} {priority}{room} {standing}{text}")
    }

    /// How `pin` stands: whether it qualifies, by which version when not by
    /// its newest, and which of the two is quarantined. The version it
    /// restores by, `restoring`, can be: a cut quarantine leaves it in the
    /// restore block (SEC-12).
    fn standing(&self, pin: &Pin, restoring: Option<&Pin>) -> String {
        let quarantined = |p: &Pin| self.text_of(p).is_none();
        let (newest, by) = (pin.version(), restoring.map(Pin::version));
        let whether = by.map_or("not restoring", |_| "qualifying");
        let mut said = vec![whether.to_owned()];
        if let Some(by) = by.filter(|by| *by < newest) {
            said.push(format!("restores by version {by}"));
        }
        if by != Some(newest) && quarantined(pin) {
            said.push(format!("version {newest} quarantined"));
        }
        if let Some(by) = restoring.filter(|by| quarantined(by)) {
            let version = by.version();
            said.push(format!("version {version} quarantined but still restores"));
        }

        said.join(", ")
    }

    fn pin_value(&self, pin: &Pin) -> serde_json::Value {
        let restoring = self.pins.restoring(pin).map(Pin::version);
        let versions: Vec<_> = pin
            .seqs()
            .zip(pin.versions())
            .map(|(seq, text)| self.text_at(Address::new(pin.writer, seq), text))
            .collect();

        json!({
            "address": Address::new(pin.writer, pin.seq).to_string(),
            "version": pin.version(),
            "versions": versions,
            "room": pin.room,
            "type": pin.pin_type,
            "priority": pin.priority,
            "text": self.text_of(pin),
            "qualifying": restoring.is_some(),
            "restoring_version": restoring,
        })
    }

    fn candidate_line(&self, c: &Candidate) -> String {
        let text = self.text_at(c.address, &c.text).map_or_else(
            || ", quarantined".to_owned(),
            |t| format!(": {}", inline(t)),
        );

        format!(
            "candidate {} {} assistant untrusted{text}",
            c.address, c.pin_type
        )
    }

    fn candidate_value(&self, c: &Candidate) -> serde_json::Value {
        json!({
            "address": c.address.to_string(),
            "type": c.pin_type,
            "text": self.text_at(c.address, &c.text),
            "provenance": "assistant",
            "trust": "untrusted",
        })
    }
}

#[cfg(test)]
mod tests;
