//! What the live ingest counts of the lines it refused, held, released
//! or could not check (REC-04, REC-07, SEC-31, I6).

use record::id::{Address, Seq};

use super::*;

/// What an ingest of a transcript of one line recorded.
fn ingested(f: &Fixture) -> Ingested {
    let other = f.projects().join("other.jsonl");
    std::fs::write(&other, line(1, None)).unwrap();
    let (redactor, _) = Redactor::new(&[]).unwrap();

    ingest::ingest_path(&f.home, &other, &redactor, &mut OsEntropy).unwrap()
}

#[test]
fn a_refusal_a_hold_and_a_release_of_repeated_lines_are_counted_by_the_live_ingest() {
    let f = Fixture::new();
    let mut ingested = ingested(&f);
    ingested.refused = 2;
    ingested.recall_results_refused = 1;
    ingested.possible_copies = vec![Address::new(ingested.writer, Seq::FIRST)];
    ingested.hold_started = true;
    ingested.released = 1;

    f.running(None, None).audit_ingested(&ingested);

    assert_eq!(
        f.counted(),
        [
            "repeat_of_purged_refused",
            "repeat_of_purged_refused",
            "recall_result_of_purged_refused",
            "possible_copy_of_purged_kept",
            "repeat_held",
            "repeat_released"
        ]
    );
}

#[test]
fn each_line_unchecked_against_purged_lines_is_counted_by_the_live_ingest() {
    let f = Fixture::new();
    let mut ingested = ingested(&f);
    ingested.unchecked = 1;

    f.running(None, None).audit_ingested(&ingested);

    assert_eq!(f.counted(), ["repeat_of_purged_unchecked"]);
}
