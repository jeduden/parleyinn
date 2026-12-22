//! ENG-07: the `message_pack_decoder` fuzz target's checks over its
//! committed seed corpus, so they run where cargo-fuzz and its nightly
//! do not.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

#[path = "support/message_pack_harness.rs"]
mod message_pack_harness;

#[test]
fn every_seed_of_the_corpus_passes() {
    let dir = format!(
        "{}/../../fuzz/corpus/message_pack_decoder",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut seeds = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        // Shown when the harness fails, so the failure names its seed.
        println!("seed {}", path.display());
        message_pack_harness::decode(&std::fs::read(path).unwrap());
        seeds += 1;
    }

    assert!(seeds >= 8, "{seeds} seeds");
}
