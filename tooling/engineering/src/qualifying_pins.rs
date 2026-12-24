//! INJ-03, PIN-10, I2: the pins a restore block holds are qualifying
//! pins. `administration::pin::QualifyingPins` holds them, only
//! `qualifying()` makes one from pins, and the `restore_block` crate takes
//! its pins as that type, so a pin list, which may hold a quarantined
//! version, never stands in for them.
//!
//! The compiler refuses a caller that passes another type. This check
//! keeps what it relies on, and fails, naming the file and line, on:
//!
//! - a public function of the `restore_block` crate that names `Pin` in
//!   its signature;
//! - `QualifyingPins` in any shape but a tuple struct of one private
//!   `Vec<Pin>`;
//! - a derive for it but those it has, whose `Default` holds no pin;
//! - a construction of it outside `qualifying()`, a trait implemented for
//!   it but `Deref`, or a method of its own.
//!
//! It is a text check, as [`trusted_text`](crate::trusted_text) is, and
//! reads product code alone, not the tests beside it.

use crate::Checkout;
use crate::trusted_text::blank;
use crate::trusted_text::impl_blocks::{impl_header, last_segment, matching, word_at};

/// The file that defines `QualifyingPins`; its privacy keeps every other
/// module from building one.
const DEFINITION: &str = "crates/administration/src/pin/qualifying.rs";
/// The `restore_block` crate's code, one file.
const BUILDER: &str = "crates/restore_block/src/lib.rs";
/// The type's name.
const NAME: &str = "QualifyingPins";
/// The one shape it may have.
const SHAPE: &str = "pub struct QualifyingPins(Vec<Pin>);";
/// The one attribute it may have: no other derive, `Deserialize` say, may
/// make one.
const DERIVES: &str = "#[derive(Debug, Clone, Default, PartialEq, Eq)]";
/// The start of the one function that builds it.
const MAKER: &str = "pub fn qualifying(";

/// Problems: each way pins that do not qualify could reach a restore
/// block.
#[must_use]
pub fn unguarded(c: &Checkout) -> Vec<String> {
    let mut problems = Vec::new();
    for (file, check) in [
        (BUILDER, builder as fn(&str) -> Vec<Found>),
        (DEFINITION, definition),
    ] {
        match c.read(file) {
            Ok(text) => {
                let code = blank(&text);
                problems.extend(check(&code).into_iter().map(|(at, why)| {
                    let line = code[..at].matches('\n').count() + 1;
                    format!("{file}:{line}: {why}")
                }));
            }
            Err(e) => problems.push(e),
        }
    }

    problems
}

/// A problem at its offset in the code.
type Found = (usize, String);

/// The offsets at which `word` stands alone in `code`.
fn words<'a>(code: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    code.match_indices(word)
        .map(|(at, _)| at)
        .filter(move |at| word_at(code, *at, word))
}

/// Each public function in `code`, the `restore_block` crate's, that
/// takes or returns a `Pin`.
fn builder(code: &str) -> Vec<Found> {
    code.match_indices("pub fn ")
        .filter_map(|(at, start)| {
            let signature = code[at + start.len()..].split('{').next()?;
            let name = signature.split(['(', '<']).next()?;

            words(signature, "Pin").next().map(|_| {
                (
                    at,
                    format!("{name} names Pin, which any pin is, qualifying or not: take the pins of a restore block as &{NAME}"),
                )
            })
        })
        .collect()
}

/// What `code`, which defines `QualifyingPins`, does that lets another
/// function make one from pins.
fn definition(code: &str) -> Vec<Found> {
    let mut found = Vec::new();
    if !code.contains(SHAPE) {
        found.push((0, format!("{NAME} is not defined as `{SHAPE}`, whose private field keeps other modules from making one")));
    } else if !code.contains(&format!("{DERIVES}\n{SHAPE}")) {
        found.push((
            code.find(SHAPE).unwrap_or_default(),
            format!("{NAME} has attributes other than `{DERIVES}`, and a derive could make one"),
        ));
    }
    let maker = code.find(MAKER).map_or(0..0, |at| {
        let open = code[at..].find('{').map_or(code.len(), |i| at + i);
        open..matching(code, open)
    });
    for at in words(code, NAME) {
        let built = code[at + NAME.len()..].trim_start().starts_with('(');
        let defined = code[..at].trim_end().ends_with("struct");
        if built && !defined && !maker.contains(&at) {
            found.push((
                at,
                format!("{NAME} is made outside qualifying(), so nothing says its pins qualify"),
            ));
        }
    }
    for at in words(code, "impl") {
        let header = code[at + "impl".len()..]
            .split('{')
            .next()
            .unwrap_or_default();
        let (implemented, target) = impl_header(header);
        if last_segment(target) == NAME && implemented.map(last_segment) != Some("Deref") {
            found.push((at, format!("{NAME} has an impl block other than Deref, which could make one or change its pins")));
        }
    }
    found.sort_by_key(|(at, _)| *at);

    found
}

#[cfg(test)]
mod tests;
