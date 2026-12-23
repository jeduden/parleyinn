//! Keeps the passes of checks and decides whether an earlier one
//! answers a check as a reused pass (ENG-48). It is repository tooling:
//! it starts no program, the watch program hands it input lists, and it
//! never links into a shipped executable.
//!
//! Safety comes before usefulness: whatever is in doubt is answered by
//! running the check watched.

mod digest;
mod error;
mod facts;
mod files;
mod kept;
mod log;
mod store;
#[cfg(test)]
mod testing;

pub use digest::Digest;
pub use error::Error;
pub use facts::{ABSENT, Fact, Finder, InputList, Kind, Names};
pub use kept::Pass;
pub use log::{Counted, Event, NotKept, Refusal, Stop};
pub use store::{Answer, Check, Execution, Keeping, Lookup, Store};
