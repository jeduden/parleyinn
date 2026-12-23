//! Keeps the passes of checks and decides whether an earlier one
//! answers a check as a reused pass (ENG-48). It is repository tooling:
//! it starts no program, the watch program hands it input lists, and it
//! never links into a shipped executable.
//!
//! Safety comes before usefulness: whatever is in doubt is answered by
//! running the check watched.

mod digest;

pub use digest::Digest;
