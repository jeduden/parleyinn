//! A long line the scan cannot read the structure of (SEC-05, I6).

use super::*;

#[test]
fn a_long_line_with_no_skeleton_is_counted_as_it_gives_no_tool_uses() {
    let f = Fixture::new();
    // Past a window, and past the values a skeleton holds.
    let long = format!(
        "[{}1]\n",
        "1000000000000000000000000000000000,".repeat(270_000)
    );
    std::fs::write(f.main(), &long).unwrap();
    let mut running = f.running(Some(HARNESS), None);

    let read = running.scan(&f.main(), (0, long.len() as u64), &|| false);

    assert_eq!(read.unwrap(), None, "read to its end");
    assert_eq!(f.counted(), ["live_ingest_failed"]);
}
