//! The restore block (INJ-01, INJ-03, INJ-08), built from [`TrustedText`]
//! alone: the text of qualifying pins and fixed text ParleyInn ships, so no
//! stored event's text reaches it (I2). This crate is the only one that
//! builds [`TrustedText`] (SEC-07, ENG-16).

use administration::pin::{self, Pin};

/// The block's opening delimiter (INJ-08).
const OPEN: &str = "<parinn-restore v=\"1\">";
/// The block's closing delimiter (INJ-08).
const CLOSE: &str = "</parinn-restore>";
/// Fixed text ahead of the pins.
const PINS_HEADING: &str = "Pins your principal set, restored verbatim:";
/// The recall hint (INJ-01), ahead of the closing delimiter.
const RECALL_HINT: &str = "The event_search recall tool reaches the full history.";
/// The line break between the block's lines.
const LINE_BREAK: &str = "\n";

/// Text that may reach a restore block. Nothing changes it once built.
///
/// Another crate takes and passes it:
///
/// ```
/// use restore_block::{TrustedText, block, pin_lines};
///
/// let built: TrustedText = block(&pin_lines(&[]).lines);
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

    /// A pin's line: none unless the pin qualifies and its text passes
    /// the pin bounds again as it is read, so no restore delimiter is in
    /// it. The text is verbatim (I3).
    #[must_use]
    fn pin(pin: &Pin) -> Option<Self> {
        (pin.qualifies() && pin::check_text(&pin.text).is_ok())
            .then(|| Self(format!("- [{}] {}", pin.pin_type, pin.text)))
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

/// The restore block's lines for pins, and how many restoring pins
/// have none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinLines {
    /// One line for each pin that restores.
    pub lines: Vec<TrustedText>,
    /// The pins that restore but whose text fails the pin bounds as
    /// they are read; each is counted by the caller (I3, I6).
    pub refused: usize,
}

/// The lines of the qualifying pins of `pins`, in their order.
#[must_use]
pub fn pin_lines(pins: &[Pin]) -> PinLines {
    let lines: Vec<TrustedText> = pins.iter().filter_map(TrustedText::pin).collect();
    let refused = pins.iter().filter(|p| p.qualifies()).count() - lines.len();

    PinLines { lines, refused }
}

/// The restore block that holds `pin_lines` under their heading, when
/// there are any, and ends with the recall hint. It takes trusted text
/// alone (INJ-03).
#[must_use]
pub fn block(pin_lines: &[TrustedText]) -> TrustedText {
    delimited(pin_lines, &[TrustedText::fixed(RECALL_HINT)])
}

/// [`block`] without the recall hint: what a run whose rooms hold no
/// history gets (INJ-02).
#[must_use]
pub fn pins_block(pin_lines: &[TrustedText]) -> TrustedText {
    delimited(pin_lines, &[])
}

/// The block's delimiters around the pin lines, under their heading,
/// and `tail`.
fn delimited(pin_lines: &[TrustedText], tail: &[TrustedText]) -> TrustedText {
    let mut parts = vec![TrustedText::fixed(OPEN)];
    if !pin_lines.is_empty() {
        parts.push(TrustedText::fixed(PINS_HEADING));
        parts.extend_from_slice(pin_lines);
    }
    parts.extend_from_slice(tail);
    parts.push(TrustedText::fixed(CLOSE));

    TrustedText::join(&parts, &TrustedText::fixed(LINE_BREAK))
}

#[cfg(test)]
mod tests;
