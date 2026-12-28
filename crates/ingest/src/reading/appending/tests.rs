use administration::home::Home;
use key::random::OsEntropy;
use record::id::Seq;
use testkit::TempDir;

use super::*;
use crate::observed::Observed;
use crate::reading::found::Found;
use crate::reading::started;
use crate::run::Defaults;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// The addresses of the first `n` events of a writer.
fn landed(n: u64) -> Vec<Address> {
    let seq = |n| Seq::new(n).unwrap();
    (1..=n).map(|n| Address::new(writer(9), seq(n))).collect()
}

/// Where an ingest of a new source begins, the source held since
/// `held`, and its survey.
fn begun(store: &mut Store, dir: &TempDir, held: Option<u64>) -> (Resume, Survey) {
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "x\n").unwrap();
    let mut source = store
        .start_generation(&path.to_string_lossy(), &dir.path().to_string_lossy())
        .unwrap();
    store.hold(source.id, held).unwrap();
    source.held_since = held;
    let resume = Resume {
        source,
        new_generation: false,
    };

    (resume, Survey::of(&path, 2, u64::MAX, &|| false).unwrap())
}

/// I6: a window cut short counts what it found of the lines that landed,
/// and the read that goes on from there the rest: each once.
#[test]
fn a_window_cut_short_counts_what_was_found_of_the_lines_that_landed() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let (resume, survey) = begun(&mut store, &dir, None);
    let mut appending = Appending::new(&resume, &survey);
    let (two, three) = (landed(2), landed(3));
    // Three possible copies, then a line refused.
    let window = || {
        let mut plan = Plan::default();
        for before in 0..3 {
            plan.found.add(before, Found::PossibleCopy);
        }
        plan.found.add(3, Found::Refused);
        plan
    };

    appending.keep(&mut window(), &two, false);

    assert_eq!(appending.possible_copies, two);
    assert_eq!(appending.tally.refused, 0, "the next read refuses it");

    let mut whole = window();
    appending.keep(&mut whole, &three, true);

    assert_eq!(appending.possible_copies, [two, three].concat());
    assert_eq!(appending.tally.refused, 1);
    appending.keep(&mut whole, &[], true);
    assert_eq!(appending.tally.refused, 1, "a window is counted once");
}

#[test]
fn a_hold_begins_or_ends_only_once_every_window_was_appended() {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    let inputs = Inputs {
        now_ms: 9,
        ..Inputs::default()
    };
    let (mut store, node) = started(&home, &inputs, &mut OsEntropy).unwrap();
    let (observed, defaults) = (Observed::default(), Defaults::of(Path::new("t.jsonl")));
    let seen = Seen::of(&observed, &defaults, "t", None, (&inputs, false));
    // Held since, the plan holds a line, every window was appended; then
    // whether a hold began, and since when the source is held.
    for (before, holds, whole, began, after) in [
        (None, true, true, true, Some(9)),
        (Some(5), false, true, false, None),
        (None, true, false, false, None),
        (Some(5), false, false, false, Some(5)),
    ] {
        let (resume, survey) = begun(&mut store, &dir, before);
        let mut appending = Appending::new(&resume, &survey);
        appending.whole = whole;
        let plan = Plan {
            hold: holds,
            ..Plan::default()
        };

        let (mut followed, with) = (Followed::default(), (&seen, &inputs));
        let ended = appending.end(
            &mut store,
            &node,
            with,
            &plan,
            &mut followed,
            &mut OsEntropy,
        );
        ended.unwrap();

        let source = store.source(&resume.source.path).unwrap().unwrap();
        assert_eq!(
            (followed.hold_started, source.held_since),
            (began, after),
            "{before:?} {holds} {whole}"
        );
    }
}
