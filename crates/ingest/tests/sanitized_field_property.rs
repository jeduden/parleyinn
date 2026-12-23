//! ENG-08's sanitizer property, over randomly generated values:
//! sanitized fields never contain restore delimiters (LMK-03, INJ-08),
//! alone or joined to one another. The test sits in this crate because
//! it sees both the field sanitizer and the pins' delimiter list. Every
//! case is seeded, so a failure names a seed that reproduces it;
//! `PARINN_PROPERTY_CASES` runs more.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use administration::pin::DELIMITERS;
use provenance::structural_field::{DEFAULT_LIMIT, sanitize};

/// How many values the property is checked over by default.
const CASES: u64 = 4_096;

/// What a value is put together from: the delimiters, whole and cut up,
/// the sanitizer's own replacement, and allow-listed and hostile text.
const PIECES: [&str; 14] = [
    "<parinn-restore",
    "</parinn-restore",
    "<",
    "</",
    "parinn",
    "-restore",
    ">",
    "<field:",
    "src/lib.rs",
    "a@b:c+d",
    " ",
    "\n",
    "\u{0}",
    "ü",
];

/// A small seeded generator (xorshift64*): no clock, no OS randomness.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}

fn cases() -> u64 {
    std::env::var("PARINN_PROPERTY_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(CASES)
}

/// Up to twelve pieces or arbitrary characters.
fn value(rng: &mut Rng) -> String {
    let mut out = String::new();
    for _ in 0..rng.below(13) {
        if rng.below(4) == 0 {
            out.extend(char::from_u32(rng.below(0x11_0000) as u32));
        } else {
            out.push_str(PIECES[rng.below(PIECES.len() as u64) as usize]);
        }
    }

    out
}

#[test]
fn sanitized_fields_never_contain_restore_delimiters() {
    let mut joined = String::new();
    let (mut kept, mut replaced) = (0_u64, 0_u64);
    for seed in 0..cases() {
        let mut rng = Rng::new(seed);
        let value = value(&mut rng);
        let limit = if rng.below(2) == 0 {
            DEFAULT_LIMIT
        } else {
            rng.below(200) as usize
        };
        let field = sanitize(&value, limit);
        if field.is_replaced() {
            replaced += 1;
        } else {
            kept += 1;
        }
        joined.push_str(field.as_str());
        for delimiter in DELIMITERS {
            assert!(
                !field.as_str().contains(delimiter),
                "seed {seed}: {value:?} at {limit} gave {:?}",
                field.as_str()
            );
        }
    }
    for delimiter in DELIMITERS {
        assert!(!joined.contains(delimiter), "joined fields: {delimiter}");
    }
    assert!(kept > 0 && replaced > 0, "both outcomes are generated");
}
