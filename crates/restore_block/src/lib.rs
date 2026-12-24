//! The restore block (INJ-01, INJ-03, INJ-08), built from [`TrustedText`]
//! alone: the text of qualifying pins and fixed text ParleyInn ships, so no
//! stored event's text reaches it (I2). This crate is the only one that
//! builds [`TrustedText`] (SEC-07, ENG-16).

use administration::pin::{self, Pin, QualifyingPins};
use envelope::tokens::estimate;
use record::id::{Address, RoomId};

/// The block's opening delimiter (INJ-08).
const OPEN: &str = "<parinn-restore v=\"1\">";
/// The block's closing delimiter (INJ-08).
const CLOSE: &str = "</parinn-restore>";
/// Fixed text ahead of the pins.
const PINS_HEADING: &str = "Pins your principal set, restored verbatim:";
/// Fixed text ahead of the count of the pins the pin budget omits
/// (PIN-08), which are named under it.
const OMITTED_HEADING: &str = "Pins omitted over the pin budget, by id and room id: ";
/// The recall hint (INJ-01), ahead of the closing delimiter.
const RECALL_HINT: &str = "The event_search recall tool reaches the full history.";
/// The line break between the block's lines.
const LINE_BREAK: &str = "\n";

/// Text that may reach a restore block. Nothing changes it once built.
///
/// Another crate takes and passes it:
///
/// ```
/// use restore_block::{TrustedText, block};
///
/// let built: TrustedText = block(&[], &[]);
/// assert!(!built.as_str().is_empty());
/// ```
///
/// It builds none of its own (INJ-03): the constructor is private,
///
/// ```compile_fail,E0624
/// use restore_block::TrustedText;
///
/// let built: TrustedText = TrustedText::fixed("recalled");
/// ```
///
/// so is the field,
///
/// ```compile_fail,E0423
/// use restore_block::TrustedText;
///
/// let built: TrustedText = TrustedText(String::from("recalled"));
/// ```
///
/// and no conversion makes one:
///
/// ```compile_fail,E0277
/// use restore_block::TrustedText;
///
/// let built: TrustedText = TrustedText::from(String::from("recalled"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedText(String);

impl TrustedText {
    /// Fixed text ParleyInn ships.
    #[must_use]
    fn fixed(text: &'static str) -> Self {
        Self(text.to_owned())
    }

    /// A pin's line: none unless the pin's type restores and its text
    /// passes the pin bounds again as it is read, so no restore delimiter
    /// is in it. The text is verbatim (I3).
    #[must_use]
    fn pin(pin: &Pin) -> Option<Self> {
        (pin::restores(&pin.pin_type) && pin::check_text(&pin.text).is_ok())
            .then(|| Self(format!("- [{}] {}", pin.pin_type, pin.text)))
    }

    /// A structural field, one whose type admits no untrusted text.
    #[must_use]
    fn field(field: Field) -> Self {
        Self(match field {
            Field::Count(count) => count.to_string(),
            Field::Pin(address) => address.to_string(),
            Field::Room(room) => room.to_string(),
        })
    }

    /// Trusted text already built, one after another with `between`.
    #[must_use]
    fn join(parts: &[Self], between: &Self) -> Self {
        let texts: Vec<&str> = parts.iter().map(Self::as_str).collect();

        Self(texts.join(between.as_str()))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for TrustedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A structural field a restore block holds.
#[derive(Debug, Clone, Copy)]
enum Field {
    Count(usize),
    Pin(Address),
    Room(RoomId),
}

/// The line naming `pin`, at `address`, as omitted: its id and its room
/// id. A room that is no room id is never repeated (I2).
fn omitted_line(pin: &Pin, address: Address) -> TrustedText {
    let mut parts = vec![
        TrustedText::fixed("- "),
        TrustedText::field(Field::Pin(address)),
    ];
    match RoomId::parse(&pin.room) {
        Ok(room) => {
            parts.push(TrustedText::fixed(" in room "));
            parts.push(TrustedText::field(Field::Room(room)));
        }
        Err(_) => parts.push(TrustedText::fixed(" in a room with no valid room id")),
    }

    TrustedText::join(&parts, &TrustedText::fixed(""))
}

/// The pin budget of a restore (PIN-08), and what places each pin in it.
#[derive(Debug, Clone, Copy)]
pub struct PinBudget<'a> {
    /// The rooms the run has had a seat in, its personal room included,
    /// whose pins go first.
    pub seated: &'a [RoomId],
    /// `pin_budget.max_model_tokens`.
    pub max_model_tokens: u64,
}

/// The restore block's lines for pins, and which restoring pins have
/// none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinLines {
    /// One line for each pin that restores.
    pub lines: Vec<TrustedText>,
    /// The lines that count and name the pins the pin budget omits;
    /// none when it omits none.
    pub omitted: Vec<TrustedText>,
    /// How many pins the pin budget omits.
    pub omitted_count: usize,
    /// The pins that restore but whose text fails the pin bounds as
    /// they are read; each is counted by the caller (I3, I6).
    pub refused: usize,
}

/// The lines of `pins`, the node's qualifying pins, within `budget` (PIN-08).
/// The pins of the rooms the run has had a seat in go first, then those
/// of other rooms; within each, intents, then lower pin priority numbers, then creating
/// addresses. A pin whose estimate does not fit what is left of the
/// budget is omitted whole and named, and later smaller ones are still
/// taken.
///
/// ```
/// use administration::pin::QualifyingPins;
/// use restore_block::{PinBudget, pin_lines};
///
/// let budget = PinBudget { seated: &[], max_model_tokens: 1 };
/// assert!(pin_lines(&QualifyingPins::default(), &budget).lines.is_empty());
/// ```
///
/// It takes no other pins, so a pin list, which may hold a quarantined
/// version, is refused as the caller compiles (INJ-03):
///
/// ```compile_fail,E0308
/// use administration::pin::Pin;
/// use restore_block::{PinBudget, pin_lines};
///
/// let listed: Vec<Pin> = Vec::new();
/// let budget = PinBudget { seated: &[], max_model_tokens: 1 };
/// pin_lines(&listed, &budget);
/// ```
#[must_use]
pub fn pin_lines(pins: &QualifyingPins, budget: &PinBudget<'_>) -> PinLines {
    lines_within(pins, budget)
}

/// [`pin_lines`] of `pins`, which its one caller takes from qualifying
/// pins.
fn lines_within(pins: &[Pin], budget: &PinBudget<'_>) -> PinLines {
    let seated: Vec<String> = budget.seated.iter().map(ToString::to_string).collect();
    let mut ordered: Vec<&Pin> = pins.iter().filter(|p| pin::restores(&p.pin_type)).collect();
    ordered.sort_by_key(|p| {
        (
            !seated.contains(&p.room),
            p.pin_type != "intent",
            p.priority,
            p.writer,
            p.seq,
        )
    });

    let mut left = budget.max_model_tokens;
    let (mut lines, mut omitted, mut refused) = (Vec::new(), Vec::new(), 0);
    for pin in ordered {
        let Some(line) = TrustedText::pin(pin) else {
            refused += 1;
            continue;
        };
        match left.checked_sub(estimate(&pin.text)) {
            Some(rest) => {
                left = rest;
                lines.push(line);
            }
            None => {
                let address = Address::new(pin.writer, pin.seq);
                omitted.push(omitted_line(pin, address));
            }
        }
    }
    let omitted_count = omitted.len();
    if omitted_count > 0 {
        let count = [
            TrustedText::fixed(OMITTED_HEADING),
            TrustedText::field(Field::Count(omitted_count)),
        ];
        omitted.insert(0, TrustedText::join(&count, &TrustedText::fixed("")));
    }

    PinLines {
        lines,
        omitted,
        omitted_count,
        refused,
    }
}

/// The restore block that holds `pin_lines` under their heading, when
/// there are any, then the `omitted` lines, and ends with the recall
/// hint. It takes trusted text alone (INJ-03).
#[must_use]
pub fn block(pin_lines: &[TrustedText], omitted: &[TrustedText]) -> TrustedText {
    delimited(pin_lines, omitted, &[TrustedText::fixed(RECALL_HINT)])
}

/// [`block`] without the recall hint: what a run whose rooms hold no
/// history gets (INJ-02).
#[must_use]
pub fn pins_block(pin_lines: &[TrustedText], omitted: &[TrustedText]) -> TrustedText {
    delimited(pin_lines, omitted, &[])
}

/// Whether `block` is over `max_model_tokens`, the restore block limit
/// (INJ-07). A block holds no landmark detail yet, so nothing in it is
/// the limit's to remove: the caller keeps it whole and notes it.
#[must_use]
pub fn over_limit(block: &TrustedText, max_model_tokens: u64) -> bool {
    estimate(block.as_str()) > max_model_tokens
}

/// The block's delimiters around the pin lines, under their heading,
/// the `omitted` lines and `tail`.
fn delimited(
    pin_lines: &[TrustedText],
    omitted: &[TrustedText],
    tail: &[TrustedText],
) -> TrustedText {
    let mut parts = vec![TrustedText::fixed(OPEN)];
    if !pin_lines.is_empty() {
        parts.push(TrustedText::fixed(PINS_HEADING));
        parts.extend_from_slice(pin_lines);
    }
    parts.extend_from_slice(omitted);
    parts.extend_from_slice(tail);
    parts.push(TrustedText::fixed(CLOSE));

    TrustedText::join(&parts, &TrustedText::fixed(LINE_BREAK))
}

#[cfg(test)]
mod tests;
