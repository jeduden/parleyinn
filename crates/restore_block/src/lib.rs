//! The restore block (INJ-01, INJ-03, INJ-08), built from [`TrustedText`]
//! alone: the text of qualifying pins and fixed text ParleyInn ships, so no
//! stored event's text reaches it (I2). This crate is the only one that
//! builds [`TrustedText`] (SEC-07, ENG-16).

use std::collections::BTreeSet;

use administration::pin::{self, Pin, QualifyingPins};
use envelope::tokens::estimate;
use record::id::{Address, RoomId};

/// The block's opening delimiter (INJ-08).
const OPEN: &str = "<parinn-restore v=\"1\">";
/// The block's closing delimiter (INJ-08).
const CLOSE: &str = "</parinn-restore>";
/// Fixed text ahead of the pins a block holds.
const PINS_HEADING: &str = "Pins your principal set, restored verbatim:";
/// Fixed text ahead of the count of the pins the pin budget omits
/// (PIN-08), which are named under it.
const OMITTED_HEADING: &str = "Pins omitted over the pin budget, by id and room id: ";
/// Fixed text ahead of the count of the pins that qualify for only some
/// candidate runs (INJ-05), which are named under it.
const AMBIGUOUS_HEADING: &str = "Pins omitted as they qualify for only some of the runs this block may be for, by id and room id: ";
/// Fixed text ahead of the count of the pins whose room id does not read,
/// which are named under it (I3).
const UNPLACED_HEADING: &str = "Pins omitted as their room id does not read, by id: ";
/// Fixed text after the id of a room that has no pin in the block.
const NO_PINS: &str = ": no pins restored";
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

/// Trusted text already built, one after another.
fn concat(parts: &[TrustedText]) -> TrustedText {
    TrustedText::join(parts, &TrustedText::fixed(""))
}

/// The rooms a restore block is about, by what the run it restores for
/// has had to do with each (PIN-08, PIN-10). A pin of any other room is
/// no part of the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRooms {
    /// The personal room, where every run has a seat.
    pub personal: RoomId,
    /// The other rooms the run has had a seat in; where it may be any of
    /// several candidate runs, the ones each of them has (INJ-05).
    pub seated: BTreeSet<RoomId>,
    /// The rooms only its agent's earlier runs had a seat in (REC-02).
    pub earlier: BTreeSet<RoomId>,
    /// The rooms some candidate run has had a seat in and another has
    /// not, whose pins are named and never restore (INJ-05).
    pub of_some_runs: BTreeSet<RoomId>,
}

/// The order rooms' pins go in, by what each room is to the run
/// (PIN-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RoomOrder {
    Seated,
    Earlier,
    OfSomeRuns,
}

impl RunRooms {
    /// The rooms of a run that has had a seat in its personal room,
    /// `personal`, alone.
    #[must_use]
    pub fn personal_alone(personal: RoomId) -> Self {
        Self {
            personal,
            seated: BTreeSet::new(),
            earlier: BTreeSet::new(),
            of_some_runs: BTreeSet::new(),
        }
    }

    /// The rooms besides the personal one whose pins a block holds or
    /// names.
    #[must_use]
    pub fn others(&self) -> BTreeSet<RoomId> {
        let rooms = [&self.seated, &self.earlier, &self.of_some_runs];

        rooms.into_iter().flatten().copied().collect()
    }

    /// Where the pins of `room` go: none for a room the block is not
    /// about.
    fn order(&self, room: RoomId) -> Option<RoomOrder> {
        if room == self.personal || self.seated.contains(&room) {
            Some(RoomOrder::Seated)
        } else if self.earlier.contains(&room) {
            Some(RoomOrder::Earlier)
        } else {
            let of_some_runs = self.of_some_runs.contains(&room);
            of_some_runs.then_some(RoomOrder::OfSomeRuns)
        }
    }

    /// Every room the block is about, each once: the personal room first,
    /// then the ones the run has had a seat in, the earlier runs', and
    /// those of only some candidate runs.
    fn all(&self) -> impl Iterator<Item = RoomId> {
        let rooms = [&self.seated, &self.earlier, &self.of_some_runs];
        let mut named = BTreeSet::new();

        std::iter::once(self.personal)
            .chain(rooms.into_iter().flatten().copied())
            .filter(move |room| named.insert(*room))
    }

    /// The line that names `room`, ended by `end`. LANE-30 wants the run's
    /// seat id on it too, while that seat is a member, which waits for OQ-62: a block that may be for one
    /// of several runs has no one seat to name. `@LANE-30` stays `@pending`.
    fn line(&self, room: RoomId, end: TrustedText) -> TrustedText {
        let personal = if room == self.personal {
            TrustedText::fixed(" (personal)")
        } else {
            TrustedText::fixed("")
        };

        concat(&[
            TrustedText::fixed("Room "),
            TrustedText::field(Field::Room(room)),
            personal,
            end,
        ])
    }
}

/// A qualifying pin of a room the block is about.
struct Placed<'a> {
    order: RoomOrder,
    room: RoomId,
    pin: &'a Pin,
}

impl Placed<'_> {
    /// The line that names it as omitted, by its id and its room id.
    fn omitted_line(&self) -> TrustedText {
        concat(&[
            id_line(self.pin),
            TrustedText::fixed(" in room "),
            TrustedText::field(Field::Room(self.room)),
        ])
    }
}

/// The line that names `pin` by its id.
fn id_line(pin: &Pin) -> TrustedText {
    concat(&[
        TrustedText::fixed("- "),
        TrustedText::field(Field::Pin(Address::new(pin.writer, pin.seq))),
    ])
}

/// The qualifying pins of `pins` whose room is one of `rooms`, in
/// PIN-08's order: by what the room is to the run, then intents, then
/// lower pin priority numbers, then creating addresses. Then a line for
/// each that names a room that is no room id, by creating address: none can
/// say whether it is one of `rooms`, and what it names is never repeated
/// (I2).
fn in_order<'a>(pins: &'a [Pin], rooms: &RunRooms) -> (Vec<Placed<'a>>, Vec<TrustedText>) {
    let (mut placed, mut unplaced) = (Vec::new(), Vec::new());
    for pin in pins.iter().filter(|p| pin::restores(&p.pin_type)) {
        let Ok(room) = RoomId::parse(&pin.room) else {
            unplaced.push(pin);
            continue;
        };
        let order = rooms.order(room);
        placed.extend(order.map(|order| Placed { order, room, pin }));
    }
    placed.sort_by_key(|p| {
        (
            p.order,
            p.pin.pin_type != pin::INTENT,
            p.pin.priority,
            p.pin.writer,
            p.pin.seq,
        )
    });

    unplaced.sort_by_key(|p| (p.writer, p.seq));

    (placed, unplaced.into_iter().map(id_line).collect())
}

/// The restore block's lines for pins, and which restoring pins have
/// none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinLines {
    /// One line for each pin the block holds, under their heading and
    /// its room's id, then one for each room that has none in it
    /// (PIN-10).
    pub lines: Vec<TrustedText>,
    /// How many pins `lines` holds.
    pub held: usize,
    /// The lines that count and name the pins the block omits; none when
    /// it omits none.
    pub omitted: Vec<TrustedText>,
    /// How many pins the pin budget omits (PIN-08).
    pub omitted_count: usize,
    /// How many pins it omits as they qualify for only some candidate
    /// runs (INJ-05).
    pub ambiguous_count: usize,
    /// How many pins it omits as their room id does not read (I3).
    pub unplaced_count: usize,
    /// The pins that restore but whose text fails the pin bounds as
    /// they are read; each is counted by the caller (I3, I6).
    pub refused: usize,
}

/// The lines of `pins`, qualifying pins, in `rooms`, within
/// `max_model_tokens`, the pin budget (PIN-08). A pin whose estimate
/// does not fit what is left of the budget is omitted whole and named,
/// and later smaller ones are still taken. One that qualifies for only
/// some candidate runs takes none of it and is named too (INJ-05).
///
/// ```
/// use administration::pin::QualifyingPins;
/// use record::id::RoomId;
/// use restore_block::{RunRooms, pin_lines};
///
/// let rooms = RunRooms::personal_alone(RoomId::derive(&[0; 32], &[0; 16]));
/// assert_eq!(pin_lines(&QualifyingPins::default(), &rooms, 1).held, 0);
/// ```
///
/// It takes no other pins, so a pin list, which may hold a quarantined
/// version, is refused as the caller compiles (INJ-03):
///
/// ```compile_fail,E0308
/// use administration::pin::Pin;
/// use record::id::RoomId;
/// use restore_block::{RunRooms, pin_lines};
///
/// let rooms = RunRooms::personal_alone(RoomId::derive(&[0; 32], &[0; 16]));
/// let listed: Vec<Pin> = Vec::new();
/// pin_lines(&listed, &rooms, 1);
/// ```
#[must_use]
pub fn pin_lines(pins: &QualifyingPins, rooms: &RunRooms, max_model_tokens: u64) -> PinLines {
    lines_within(pins, rooms, max_model_tokens)
}

/// [`pin_lines`] of `pins`, which its one caller takes from qualifying
/// pins. A pin that does not qualify is not among them, so it never
/// restores; PIN-10's statement of those pins is not built yet, and its
/// scenario stays `@pending` for it.
fn lines_within(pins: &[Pin], rooms: &RunRooms, max_model_tokens: u64) -> PinLines {
    let mut left = max_model_tokens;
    let (mut held, mut over_budget) = (Vec::new(), Vec::new());
    let mut ambiguous = Vec::new();
    let mut refused = 0;
    let (placed, unplaced) = in_order(pins, rooms);
    for placed in placed {
        let Some(line) = TrustedText::pin(placed.pin) else {
            refused += 1;
            continue;
        };
        if placed.order == RoomOrder::OfSomeRuns {
            ambiguous.push(placed.omitted_line());
            continue;
        }
        match left.checked_sub(estimate(&placed.pin.text)) {
            Some(rest) => {
                left = rest;
                held.push((placed.room, line));
            }
            None => over_budget.push(placed.omitted_line()),
        }
    }

    PinLines {
        held: held.len(),
        omitted_count: over_budget.len(),
        ambiguous_count: ambiguous.len(),
        unplaced_count: unplaced.len(),
        refused,
        lines: under_rooms(held, rooms),
        omitted: [
            counted(TrustedText::fixed(OMITTED_HEADING), over_budget),
            counted(TrustedText::fixed(AMBIGUOUS_HEADING), ambiguous),
            counted(TrustedText::fixed(UNPLACED_HEADING), unplaced),
        ]
        .concat(),
    }
}

/// The lines of the `held` pins under their heading, a room's id ahead
/// of them each time the room changes, then a line for each room of
/// `rooms` that has none among them, so every one is named (PIN-10,
/// LANE-27).
fn under_rooms(held: Vec<(RoomId, TrustedText)>, rooms: &RunRooms) -> Vec<TrustedText> {
    let (mut lines, mut last) = (Vec::new(), None);
    let mut with_pins = BTreeSet::new();
    if !held.is_empty() {
        lines.push(TrustedText::fixed(PINS_HEADING));
    }
    for (room, line) in held {
        if last != Some(room) {
            lines.push(rooms.line(room, TrustedText::fixed(":")));
        }
        with_pins.insert(room);
        last = Some(room);
        lines.push(line);
    }
    let without = rooms.all().filter(|room| !with_pins.contains(room));
    lines.extend(without.map(|room| rooms.line(room, TrustedText::fixed(NO_PINS))));

    lines
}

/// `lines` under `heading` and their count; none without a line.
fn counted(heading: TrustedText, lines: Vec<TrustedText>) -> Vec<TrustedText> {
    if lines.is_empty() {
        return lines;
    }
    let count = TrustedText::field(Field::Count(lines.len()));

    [vec![concat(&[heading, count])], lines].concat()
}

/// The restore block that holds `pin_lines`, then the `omitted` lines,
/// and ends with the recall hint. It takes trusted text alone (INJ-03).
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

/// The block's delimiters around the pin lines, the `omitted` lines and
/// `tail`.
fn delimited(
    pin_lines: &[TrustedText],
    omitted: &[TrustedText],
    tail: &[TrustedText],
) -> TrustedText {
    let (open, close) = (TrustedText::fixed(OPEN), TrustedText::fixed(CLOSE));
    let parts = [&[open], pin_lines, omitted, tail, &[close]].concat();

    TrustedText::join(&parts, &TrustedText::fixed(LINE_BREAK))
}

#[cfg(test)]
mod tests;
