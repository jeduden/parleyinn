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
    // What a fork's lines repeat, which only a fork's ingest reads.
    let sibling = |name: &str, lines: String| std::fs::write(dir.path().join(name), lines);
    sibling("other.jsonl", [wide(3, None), wide(4, None)].concat()).unwrap();
    sibling("parent.jsonl", wide(5, None)).unwrap();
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
    read_on_after_every_cut(4, |_| Inputs::default());
}

#[test]
fn a_fork_cut_short_anywhere_in_it_or_its_siblings_is_read_on_with_each_line_once() {
    // Lines 3 and 4 repeat a transcript no server serves; line 5 is held.
    let fork = |dir: &TempDir| held_for(&[&dir.path().join("parent.jsonl")], 1_000);

    let whole = read_on_after_every_cut(9, fork);

    assert!(whole.held && whole.hold_started);
    assert_eq!(whole.witnessed_repeats, 2);
}

/// Cuts a read of the transcript at each of its looks at the deadline, at
/// least `cuts` of them once it records, and has another go on from there:
/// both record and count what one read does, which is given back.
fn read_on_after_every_cut(cuts: usize, inputs: impl Fn(&TempDir) -> Inputs) -> Ingested {
    let mut last = None;
    // Rewritten from its third line on, so the read skips two lines.
    let rewritten = [wide(1, None), wide(2, None), wide(9, None)].concat();
    for before in [None, Some(rewritten.as_str())] {
        let dir = TempDir::new().unwrap();
        let (home, path, mut seats) = waiting(&dir, before);
        let whole = read(&home, &path, &mut seats, &inputs(&dir), &|| false);
        let whole = whole.unwrap().unwrap();
        let want = held(&home);
        assert!(!whole.cut && whole.new_generation == before.is_some());

        let (mut failed, mut cut) = (0, 0);
        for checks in 0..100 {
            let dir = TempDir::new().unwrap();
            let (home, path, mut seats) = waiting(&dir, before);
            let inputs = inputs(&dir);
            let mut landed = [0; 5];
            let mut count = |i: &Ingested| {
                for (sum, n) in landed.iter_mut().zip(counts(i)) {
                    *sum += n;
                }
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
            assert_eq!(landed, counts(&whole), "{checks}: each counted once");
        }
        // It fails while it surveys and seeks where to go on, and is cut
        // after each window but the last, and in a fork's siblings.
        assert!(cut >= cuts && failed >= 5, "{before:?}: {cut} {failed}");
        assert!(cut + failed < 100, "every read was cut");
        last = Some(whole);
    }

    last.unwrap()
}

/// What `ingested` counts: events, redactions, observations, repeats and
/// holds begun.
fn counts(ingested: &Ingested) -> [usize; 5] {
    [
        ingested.events,
        ingested.redactions.len(),
        ingested.observations,
        ingested.witnessed_repeats,
        usize::from(ingested.hold_started),
    ]
}

#[test]
fn a_read_cut_in_a_fork_s_siblings_lands_the_lines_before_the_one_that_asked() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let line = |uuid: &str| format!("{}\n", json!({"type": "mode", "uuid": uuid}));
    std::fs::write(dir.path().join("parent.jsonl"), line("u1") + &line("u2")).unwrap();
    std::fs::create_dir(dir.path().join("unreadable.jsonl")).unwrap();
    let first = "{\"type\":\"mode\"}\n";
    // One window, so only the siblings can cut the read of it.
    let path = main_transcript(&dir, &format!("{first}{}{}", line("u3"), line("u1")));
    let inputs = held_for(&[&dir.path().join("parent.jsonl")], 1_000);
    let mut seats = RunSeats::default();
    let (mut events, mut cuts) = (0, 0);

    for checks in 0..100 {
        let read = read(&home, &path, &mut seats, &inputs, &passing_after(checks));
        let Ok(read) = read else { continue };
        let read = read.unwrap();
        events += read.events;
        let store = Store::open(&home.store()).unwrap();
        let source = store.source(&path.to_string_lossy()).unwrap().unwrap();
        if !read.cut {
            assert_eq!((events, read.held), (2, true));
            assert_eq!(read.unread_sources.len(), 1);
            assert_eq!(source.held_since, Some(1_000));
            assert!(cuts > 4, "{cuts}");
            return;
        }
        cuts += 1;
        assert_eq!((events, read.held), (1, false), "{checks}");
        assert_eq!(read.unread_sources, [], "{checks}");
        assert_eq!(source.held_since, None, "{checks}");
        assert_eq!(source.position.offset, first.len() as u64, "{checks}");
    }
    panic!("every read was cut");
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

    // The next look comes after the window with the line read before, three
    // in the parent the next line asks for, then one after that line.
    let (again, since) = read_at(31_000, &passing_after(SOUGHT));
    assert_eq!((again.events, again.cut, since), (0, true, Some(1_000)));
    let (released, since) = read_at(31_000, &passing_after(SOUGHT + 4));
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
