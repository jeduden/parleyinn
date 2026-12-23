//! ENG-07: the record's strict MessagePack decoder on hostile bytes. It
//! must never panic, and what it accepts must be the one spelling of its
//! value.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/record/tests/support/message_pack_harness.rs"]
mod message_pack_harness;

fuzz_target!(|data: &[u8]| {
    message_pack_harness::decode(data);
});
