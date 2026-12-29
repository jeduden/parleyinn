use super::*;
use crate::tests::Process;

/// The report of an ingest of a one-line transcript that read it again
/// `times` times.
fn read_again(p: &Process, times: usize) -> ingest::Ingested {
    let home = administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None);
    let read = ingest::ingest_path(
        &home.unwrap(),
        std::path::Path::new(&p.transcript("{\"n\":1}\n")),
        &redaction::Redactor::new(&[]).unwrap().0,
        &mut key::random::OsEntropy,
    );

    ingest::Ingested {
        read_again: times,
        ..read.unwrap()
    }
}

/// I6: a read another ingest or a purge overtook lost nothing, and the
/// person reads that it happened.
#[test]
fn a_transcript_read_again_is_said_so_and_one_read_once_is_not() {
    let p = Process::new();
    let once = read_again(&p, 0);
    let again = ingest::Ingested {
        read_again: 2,
        ..once.clone()
    };
    let target = crate::IngestTarget::All;

    let text = ingest_report(&target, &[once.clone(), again.clone()], 0, false);
    let json = ingest_report(&target, &[once, again], 0, true);

    let lines: Vec<&str> = text.lines().collect();
    assert!(!lines[0].contains("again"), "{text}");
    let said = ", read again 2 times as another ingest or a purge went first";
    assert!(lines[1].ends_with(said), "{text}");
    let json: Value = serde_json::from_str(&json).unwrap();
    let times = |n: usize| json["transcripts"][n]["read_again"].clone();
    assert_eq!((times(0), times(1)), (0.into(), 2.into()));
}
