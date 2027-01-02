//! Live ingest reads its caller stops part way (ENG-03).

use super::*;

/// How many events hold a transcript line, and how many lines those are.
fn lines(f: &Fixture) -> (u32, u32) {
    let store = rusqlite::Connection::open(f.home.store()).unwrap();
    let count = "SELECT count(*), count(DISTINCT content) FROM events
        WHERE kind = 'transcript_line'";
    store
        .query_row(count, [], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
}

/// Live ingest of a bound harness session whose main run's transcript
/// holds four lines, each a window of its own.
fn four_windows(f: &Fixture) -> Running {
    for _ in 0..4 {
        append(&f.main(), &reply(None));
    }
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.capture.inputs.window_bytes = Some(1);

    running
}

/// Deadlines that have each passed once asked more than `checks` times.
fn ends_passing_after(checks: usize) -> RunEnds {
    let mut ends = RunEnds::default();
    ends.deadline = passing_after(checks);
    ends
}

#[test]
fn a_start_cut_short_leaves_the_rest_to_the_first_poll_and_audits_nothing() {
    let mut cut_inside = false;
    for checks in 0..64 {
        let f = Fixture::new();
        let capture = four_windows(&f).capture;

        let mut running = capture.start_with(ends_passing_after(checks));

        let started = lines(&f);
        running.ends = ends_without_deadline();
        running.poll();
        assert_eq!(lines(&f), (4, 4), "{checks}");
        let audited = |counter| details(&f, counter).len();
        let failed = audited("live_ingest_failed") + audited("ingest_remainder_left");
        assert_eq!(failed, 0, "{checks}");
        cut_inside |= (1..4).contains(&started.0);
        if started.0 == 4 {
            assert!(checks > 0 && cut_inside);
            return;
        }
    }
    panic!("64 checks were too few to read four lines");
}

#[test]
fn a_transcript_a_stop_cuts_short_is_audited_as_left_and_as_no_failed_read() {
    let mut cut_inside = false;
    for checks in 0..64 {
        let f = Fixture::new();
        let mut running = four_windows(&f);
        running.ends = ends_passing_after(checks);

        running.stop();

        let read = lines(&f);
        assert_eq!(read.0, read.1, "{checks}: no line twice");
        let left = details(&f, "ingest_remainder_left").len();
        assert_eq!(left, usize::from(read.0 < 4), "{checks}: {read:?}");
        cut_inside |= (1..4).contains(&read.0);
        let failed = details(&f, "live_ingest_failed");
        if failed.is_empty() {
            assert!(left == 0 && cut_inside);
            return;
        }
        assert_eq!(failed, [AT_STOP], "{checks}");
    }
    panic!("64 checks were too few to stop in time");
}

#[test]
fn a_poll_ends_its_read_once_the_server_is_stopping_and_records_no_run_end() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    // The main run's line that does not parse is audited, which asks the
    // clock for the time: the server's input closes then.
    let mut file = fs::OpenOptions::new().append(true).open(f.main()).unwrap();
    writeln!(file, "x").unwrap();
    append(&f.subagent("a"), &reply(Some("a")));
    let (shared, home) = (f.shared.clone(), f.home.clone());
    let source = f.main().canonicalize().unwrap();
    let before = fs::metadata(&source).unwrap().len();
    running.capture.clock = Box::new(move || {
        let store = Store::open(&home.store()).unwrap();
        let read = store.source(&source.to_string_lossy()).unwrap().unwrap();
        if read.position.offset == before {
            shared.stop();
        }
        1_760_000_000
    });

    running.poll();

    assert_eq!(lines(&f).0, 3, "the subagent's new line is not read");
    assert_eq!(held(&f).ends, []);
    assert_eq!(details(&f, "live_ingest_failed"), Vec::<String>::new());

    running.stop();
    assert_eq!(lines(&f).0, 4);
    assert_eq!(held(&f).ends.len(), 1);
}

#[test]
fn a_pass_cut_short_anywhere_does_not_count_as_read() {
    let mut cut_in_scan = false;
    for checks in 0..64 {
        let f = Fixture::new();
        let mut running = four_windows(&f);
        running.bind();

        let passed = passing_after(checks)(std::time::Duration::ZERO);
        let read = running.read_transcripts(&passed);

        let ingested = lines(&f).0 == 4;
        let scanned = running.transcripts.values().sum::<u64>();
        let whole = fs::metadata(f.main()).unwrap().len();
        assert_eq!(read, ingested && scanned == whole, "{checks}");
        cut_in_scan |= ingested && !read;
        if read {
            assert!(cut_in_scan);
            return;
        }
    }
    panic!("64 checks were too few to read four lines");
}

/// A line of the subagent `b` making the tool call `id`, its `cwd`
/// outside every allowed root.
fn outside(id: &str) -> Value {
    json!({"type": "assistant", "sessionId": SESSION, "agentId": "b", "cwd": format!("/out/{id}"),
        "message": {"content": [{"type": "tool_use", "id": id, "name": "Read"}]}})
}

#[test]
fn a_scan_cut_after_each_line_takes_every_line_once_and_goes_on_in_the_next_pass() {
    let f = Fixture::new();
    let ids = ["t1", "t2", "t3", "t4"];
    ids.iter().for_each(|id| append(&f.main(), &outside(id)));
    let redactor = Redactor::new(&[]).unwrap().0;
    ingest::ingest_path(&f.home, &f.main(), &redactor, &mut OsEntropy).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.transcripts.insert(f.main(), 0);

    for (at, id) in ids.iter().enumerate() {
        let cut = running.read_line_fields(&f.main(), &|| true);

        assert_eq!(cut, at < 3, "{id}: the last line leaves none");
        // Forgotten after each pass, so a line taken twice shows.
        let taken = std::mem::take(&mut *f.shared.tool_uses.lock().unwrap());
        assert_eq!(taken.keys().collect::<Vec<_>>(), [id]);
        running.refused.clear();
        assert_eq!(f.counted(), vec!["path_outside_allowed_roots"; at + 1]);
    }

    assert!(!running.read_line_fields(&f.main(), &|| true));
    assert!(f.shared.tool_uses.lock().unwrap().is_empty());
}

#[test]
fn a_poll_whose_scan_is_cut_records_no_run_end_and_the_next_finds_the_call() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    // The last transcript of the pass. Its first `cwd` is refused and
    // audited, which asks the clock for the time: the input closes then.
    for id in ["t1", "t2"] {
        append(&f.subagent("b"), &outside(id));
    }
    let (shared, home) = (f.shared.clone(), f.home.clone());
    running.capture.clock = Box::new(move || {
        let store = Store::open(&home.store()).unwrap();
        if store.ingested_runs().unwrap().len() == 3 {
            shared.stop();
        }
        1_760_000_000
    });
    let found = |id| Finder(f.shared.clone()).find(id, Duration::ZERO).runs;

    running.poll();

    assert_eq!(lines(&f).0, 5, "every line is ingested");
    assert_eq!(held(&f).ends, []);
    let run = format!("{SESSION}/b");
    assert_eq!((found("t1"), found("t2")), (vec![run.clone()], vec![]));
    running.poll();
    assert_eq!(found("t2"), Vec::<String>::new(), "the server is stopping");

    running.read_transcripts(&|| false);
    assert_eq!(found("t2"), [run]);
    running.stop();
    assert_eq!(held(&f).ends.len(), 1);
    assert_eq!(details(&f, "live_ingest_failed"), Vec::<String>::new());
}
