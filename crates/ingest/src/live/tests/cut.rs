//! A live ingest its caller's deadline stops part way (ENG-03).

use std::cell::Cell;

use super::*;

/// A deadline that has passed once asked more than `checks` times.
fn passing_after(checks: usize) -> impl Fn() -> bool {
    let left = Cell::new(checks);
    move || left.replace(left.get().saturating_sub(1)) == 0
}

/// One read of the transcript at `path`, each line a window of its own,
/// until `passed`.
fn read(
    home: &Home,
    path: &Path,
    seats: &mut RunSeats,
    inputs: &Inputs,
    passed: &dyn Fn() -> bool,
) -> Result<Option<Ingested>, IngestError> {
    let inputs = Inputs {
        window_bytes: Some(1 << 10),
        ..inputs.clone()
    };
    ingest_live(
        home,
        path,
        &redactor(),
        &inputs,
        seats,
        None,
        &mut OsEntropy,
        passed,
    )
}

/// Line `n` of the main run, or of the subagent `a`, long enough that no
/// window holds two, naming the account that the last line gives.
fn wide(n: u64, agent: Option<&str>) -> String {
    let text = format!("mail a@b.example {}", "x".repeat(600));
    let line = json!({"type": "mode", "uuid": format!("u{n}"), "agentId": agent, "text": text});
    format!("{line}\n")
}

/// The transcript every read here reads: `first`, then lines of two runs.
fn text(first: &str) -> String {
    let account = json!({"attachment": {"type": "session_context",
        "context": {"userEmail": "a@b.example"}}});
    [
        first.to_owned(),
        wide(3, Some("a")),
        wide(4, None),
        wide(5, Some("a")),
        format!("{account}\n"),
    ]
    .concat()
}

/// Has the hook handler hold an observation that a hook fired once the
/// main run's transcript at `path` held `offset` bytes.
fn observe(home: &Home, path: &Path, offset: usize) {
    let observation = store::Observation {
        hook: "SessionStart".to_owned(),
        harness_session: SESSION.to_owned(),
        transcript_path: path.to_string_lossy().into_owned(),
        cwd: "/w".to_owned(),
        offset: Some(offset as u64),
        source: Some("startup".to_owned()),
        prompt_id: None,
        attended: false,
        ancestry: Some((1, false)),
        harness: Some(7),
        at: 1,
        hook_order: None,
        worktree_digest: None,
        worktree_match: None,
    };
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    store.hold_observation(&observation, None).unwrap();
}

/// What each run's log holds, in order: a line's place and text, or an
/// observation's hook.
fn held(home: &Home) -> BTreeMap<String, Vec<(Value, Value, Value)>> {
    let store = Store::open(&home.store()).unwrap();
    let said = |c: Value| {
        let kept = if c["hook"].is_null() { "text" } else { "hook" };
        (c["generation"].clone(), c["line"].clone(), c[kept].clone())
    };
    let runs = store.ingested_runs().unwrap().into_iter();
    runs.map(|run| {
        let events = contents(home, run.writer);
        (run.run_name(), events.into_iter().map(said).collect())
    })
    .collect()
}

/// A home that ingested the transcript `before`, when one is given, and
/// has yet to read what it was rewritten to, with an observation between
/// two of its later lines.
fn waiting(dir: &TempDir, before: Option<&str>) -> (Home, PathBuf, RunSeats) {
    let home = home(dir);
    let mut seats = RunSeats::default();
    if let Some(before) = before {
        let path = main_transcript(dir, before);
        let inputs = Inputs::default();
        read(&home, &path, &mut seats, &inputs, &|| false).unwrap();
    }
    let first = [wide(1, None), wide(2, None)].concat();
    let path = main_transcript(dir, &text(&first));
    observe(&home, &path, first.len() + wide(3, Some("a")).len());

    (home, path, seats)
}

#[test]
fn a_transcript_cut_short_anywhere_is_read_on_with_no_line_lost_or_doubled() {
    let inputs = Inputs::default();
    // Rewritten from its third line on, so the read skips two lines.
    let rewritten = [wide(1, None), wide(2, None), wide(9, None)].concat();
    for before in [None, Some(rewritten.as_str())] {
        let dir = TempDir::new().unwrap();
        let (home, path, mut seats) = waiting(&dir, before);
        let whole = read(&home, &path, &mut seats, &inputs, &|| false);
        let whole = whole.unwrap().unwrap();
        let want = held(&home);
        assert!(!whole.cut && whole.new_generation == before.is_some());

        let (mut failed, mut cut) = (0, 0);
        for checks in 0..100 {
            let dir = TempDir::new().unwrap();
            let (home, path, mut seats) = waiting(&dir, before);
            let mut landed = (0, 0, 0);
            let mut count = |i: &Ingested| {
                landed.0 += i.events;
                landed.1 += i.redactions.len();
                landed.2 += i.observations;
            };
            match read(&home, &path, &mut seats, &inputs, &passing_after(checks)) {
                Ok(done) => {
                    let done = done.unwrap();
                    count(&done);
                    if !done.cut {
                        break;
                    }
                    cut += 1;
                }
                Err(e) => {
                    assert!(matches!(e, IngestError::DeadlinePassed), "{checks}: {e}");
                    failed += 1;
                }
            }

            let rest = read(&home, &path, &mut seats, &inputs, &|| false).unwrap();
            let rest = rest.unwrap();

            count(&rest);
            assert_eq!(held(&home), want, "{checks}");
            assert_eq!(rest.generation, whole.generation, "{checks}");
            assert_eq!(
                landed,
                (whole.events, whole.redactions.len(), whole.observations),
                "{checks}: each counted once"
            );
        }
        // It fails while it surveys and seeks where to go on, and is cut
        // after each window but the last.
        assert!(cut >= 4 && failed >= 5, "{before:?}: {cut} {failed}");
        assert!(cut + failed < 100, "every read was cut");
    }
}

#[test]
fn a_hold_a_cut_read_released_lines_of_goes_on_until_a_read_ends() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, [wide(1, None), wide(2, None)].concat()).unwrap();
    let lines = [3, 1, 2, 4].map(|n| wide(n, None)).concat();
    let path = main_transcript(&dir, &lines);
    let mut seats = RunSeats::default();
    let mut read_at = |now_ms, passed: &dyn Fn() -> bool| {
        let inputs = held_for(&[parent.as_path()], now_ms);
        let ingested = read(&home, &path, &mut seats, &inputs, passed);
        let store = Store::open(&home.store()).unwrap();
        let source = store.source(&path.to_string_lossy()).unwrap().unwrap();
        (ingested.unwrap().unwrap(), source.held_since)
    };
    let (first, since) = read_at(1_000, &|| false);
    assert_eq!((first.events, first.held, since), (1, true, Some(1_000)));

    // The next look comes after the window with the line read before, the
    // one after it after the first window with a new line.
    let (again, since) = read_at(31_000, &passing_after(SOUGHT));
    assert_eq!((again.events, again.cut, since), (0, true, Some(1_000)));
    let (released, since) = read_at(31_000, &passing_after(SOUGHT + 1));
    assert_eq!(
        (released.events, released.cut, since),
        (1, true, Some(1_000)),
        "or the next line would be held anew"
    );
    let (rest, since) = read_at(31_000, &|| false);
    assert_eq!((rest.events, rest.held, since), (2, false, None));
}

/// How many looks a read takes at the deadline before its first window:
/// one for each of four lines surveyed, two for a prefix of one.
const SOUGHT: usize = 6;

#[test]
fn a_transcript_read_to_its_end_is_not_hashed_again_past_the_deadline() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &wide(1, None));
    let mut seats = RunSeats::default();
    let inputs = Inputs::default();
    read(&home, &path, &mut seats, &inputs, &|| false).unwrap();

    let cut = read(&home, &path, &mut seats, &inputs, &|| true);

    assert!(matches!(cut, Err(IngestError::DeadlinePassed)), "{cut:?}");
    assert_eq!(
        read(&home, &path, &mut seats, &inputs, &|| false).unwrap(),
        None
    );
}
