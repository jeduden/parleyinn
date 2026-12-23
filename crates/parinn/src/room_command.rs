//! `parinn room create` (§9.5): a room act that creates a room the
//! principal owns, through a new device seat of the node, whose writer
//! begins with the create room act (LANE-35). It refuses unless its
//! standard input and output are a terminal (OWN-12). ParleyInn creates
//! no room on its own.

use std::io::Write;

use administration::pin::{self, TextRefusal};
use audit::entry::{Counter, Kind, Occurrence};
use key::random::OsEntropy;
use record::id::{Address, Seq};
use serde_json::json;

use crate::act::Taking;
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, written};

const OP: &str = "room create";

/// What `parinn room create` was asked.
#[derive(Debug, PartialEq, Eq)]
struct Create {
    title: String,
    as_json: bool,
}

/// Reads the arguments of `parinn room create`: `--json`, and the title.
fn parse_create(args: impl Iterator<Item = String>) -> Result<Create, String> {
    let mut title = None;
    let mut as_json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag:?}")),
            _ if title.is_some() => return Err("want one title".to_owned()),
            _ => title = Some(arg),
        }
    }
    let title = title.ok_or("want the room's title")?;

    Ok(Create { title, as_json })
}

/// Why `title` is refused, if it is: a room title is stored, so it takes
/// a pin's text bounds and is one line that says something.
fn title_refusal(title: &str) -> Option<&'static str> {
    if title.trim().is_empty() {
        return Some("a room title is empty");
    }
    if title.chars().any(char::is_control) {
        return Some("a room title holds a control character");
    }

    pin::check_text(title).err().map(|refusal| match refusal {
        TextRefusal::TooLong => "room title too long",
        TextRefusal::Delimiter => "room title holds a restore block delimiter",
    })
}

/// `parinn room create`.
pub(crate) fn room(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    if args.next().as_deref() != Some("create") {
        let _ = writeln!(stderr, "parinn room: want create");
        return EXIT_USAGE;
    }
    let parsed = match parse_create(args) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    if !ctx.terminal {
        let why = "a room act needs a terminal on standard input and output (OWN-12)";
        return rejected(ctx, why, EXIT_FAILURE, stderr);
    }
    if let Some(why) = title_refusal(&parsed.title) {
        return rejected(ctx, why, EXIT_USAGE, stderr);
    }

    create(ctx, &parsed, stdout, stderr)
}

/// Creates the room, once the title is checked against the redaction
/// patterns in force, and prints its id.
fn create(ctx: &Context, parsed: &Create, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    match crate::pin::holds_secret(&taking, ctx, OP, &parsed.title, stderr) {
        Ok(false) => {}
        Ok(true) => return rejected(ctx, "room title holds a secret", EXIT_USAGE, stderr),
        Err(code) => return code,
    }
    let seat = match taking.node.create_room(
        &taking.home,
        &mut taking.store,
        &parsed.title,
        &mut OsEntropy,
    ) {
        Ok(seat) => seat,
        Err(e) => return failed(OP, &e, stderr),
    };
    let line = if parsed.as_json {
        let act = Address::new(seat.writer, Seq::FIRST);
        json!({"room": seat.room.to_string(), "act": act.to_string()}).to_string()
    } else {
        seat.room.to_string()
    };

    written(writeln!(stdout, "{line}"), stderr)
}

/// Audits and counts a refused room act as `detail` says, and exits
/// `code`.
fn rejected(ctx: &Context, detail: &'static str, code: u8, stderr: &mut dyn Write) -> u8 {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::RoomActRefused,
        operation: OP,
        detail,
    };
    let audited = ctx
        .audit(&occurrence)
        .map_err(|e| format!("; audit it: {e}"));
    let also = audited.err().unwrap_or_default();
    let _ = writeln!(stderr, "parinn {OP}: refused: {detail}{also}");

    code
}

#[cfg(test)]
mod tests;
