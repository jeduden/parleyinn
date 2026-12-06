//! The restore block (INJ-01, INJ-08), built from [`TrustedText`] alone:
//! the text of qualifying pins and fixed text ParleyInn ships, so no
//! stored event's text reaches it (I2). This crate is the only one that
//! builds [`TrustedText`] (SEC-07, ENG-16).

use administration::pin::{self, Pin};

/// The block's opening delimiter (INJ-08).
const OPEN: &str = "<parinn-restore v=\"1\">";
/// The block's closing delimiter (INJ-08).
const CLOSE: &str = "</parinn-restore>";
/// Fixed text ahead of the pins.
const PINS_HEADING: &str = "Pins your principal set, restored verbatim:";
/// The line break between the block's lines.
const LINE_BREAK: &str = "\n";

/// Text that may reach a restore block. Nothing changes it once built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedText(String);

impl TrustedText {
    /// Fixed text ParleyInn ships.
    #[must_use]
    pub fn fixed(text: &'static str) -> Self {
        Self(text.to_owned())
    }

    /// A pin's line: none unless the pin qualifies and its text passes
    /// the pin bounds again as it is read, so no restore delimiter is in
    /// it. The text is verbatim (I3).
    #[must_use]
    pub fn pin(pin: &Pin) -> Option<Self> {
        (pin.qualifies() && pin::check_text(&pin.text).is_ok())
            .then(|| Self(format!("- [{}] {}", pin.pin_type, pin.text)))
    }

    /// Trusted text already built, one after another with `between`.
    #[must_use]
    pub fn join(parts: &[Self], between: &Self) -> Self {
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

/// A restore block, and how many restoring pins it left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The block, none when no pin qualifies.
    pub text: Option<TrustedText>,
    /// The pins that restore but whose text fails the pin bounds as
    /// they are read; each is counted by the caller (I3, I6).
    pub refused: usize,
}

/// The restore block that holds the qualifying pins of `pins`.
#[must_use]
pub fn block(pins: &[Pin]) -> Block {
    let lines: Vec<TrustedText> = pins.iter().filter_map(TrustedText::pin).collect();
    let refused = pins.iter().filter(|p| p.qualifies()).count() - lines.len();
    if lines.is_empty() {
        return Block {
            text: None,
            refused,
        };
    }
    let line_break = TrustedText::fixed(LINE_BREAK);
    let parts = [
        TrustedText::fixed(OPEN),
        TrustedText::fixed(PINS_HEADING),
        TrustedText::join(&lines, &line_break),
        TrustedText::fixed(CLOSE),
    ];

    Block {
        text: Some(TrustedText::join(&parts, &line_break)),
        refused,
    }
}

#[cfg(test)]
mod tests;
