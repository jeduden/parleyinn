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

    (resume, Survey::of(&path, 2, u64::MAX).unwrap())
}

#[test]
fn a_line_that_did_not_land_says_nothing_and_the_rest_by_their_address() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let (resume, survey) = begun(&mut store, &dir, None);
    let mut appending = Appending::new(&resume, &survey);
    let landed = landed(3);
    let prompt = |i: usize| (i, format!("p{i}"), Outcome::Matched);
    let end = |i: usize| (i, format!("toolu_{i}"));
    // The events 0 to 2 landed, 3 and 4 did not.
    let mut plan = Plan {
        prompts: vec![prompt(1), prompt(3)],
        completions: vec![end(2), end(4)],
        ..Plan::default()
    };

    appending.keep(&mut plan, &landed, false);

    assert_eq!(
        appending.prompts,
        [(landed[1], "p1".to_owned(), Outcome::Matched)]
    );
    assert_eq!(appending.completions, [(landed[2], "toolu_2".to_owned())]);
    assert!(
        plan.prompts.is_empty() && plan.completions.is_empty(),
        "the next window says none of them again"
    );
}

/// I6: a window cut short counts what it found of the lines that landed,
/// and the read that goes on from there the rest: each once.
#[test]
fn a_window_cut_short_counts_what_was_found_of_the_lines_that_landed() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let (resume, survey) = begun(&mut store, &dir, None);
    let mut appending = Appending::new(&resume, &survey);
    let landed = landed(2);
    // A copy and a repeat of each owner's line, then a line refused.
    let window = || {
        let mut plan = Plan::default();
        for before in 0..3 {
            plan.found.add(before, Found::PossibleCopy);
            let owner = writer(u8::try_from(before).unwrap());
            plan.found.add(before, Found::Chosen(owner, writer(9)));
        }
        plan.found.add(3, Found::Refused);
        plan
    };

    appending.keep(&mut window(), &landed, false);

    let chosen = |n: u8| (writer(n), writer(9));
    assert_eq!(appending.possible_copies, landed);
    assert_eq!(appending.tally.chosen, [chosen(0), chosen(1)].into());
    assert_eq!(appending.tally.refused, 0, "the next read refuses it");

    let all = super::tests::landed(3);
    let mut whole = window();
    appending.keep(&mut whole, &all, true);

    assert_eq!(appending.possible_copies, [landed, all].concat());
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

        let mut followed = Followed::default();
        let entropy = &mut OsEntropy;
        appending
            .say(
                &mut store,
                &node,
                &seen,
                &plan,
                &inputs,
                &mut followed,
                entropy,
            )
            .unwrap();

        let source = store.source(&resume.source.path).unwrap().unwrap();
        assert_eq!(
            (followed.hold_started, source.held_since),
            (began, after),
            "{before:?} {holds} {whole}"
        );
    }
}
