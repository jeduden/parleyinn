use administration::home::Home;
use key::random::OsEntropy;
use record::commitment::CommitmentKey;
use record::event::Provenance;
use record::id::Seq;
use serde_json::json;
use store::NewEvent;
use testkit::TempDir;

use super::*;
use crate::observed::Observed;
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
        position: Position::start(),
        new_generation: false,
    };

    (resume, Survey::of(&path, 2, u64::MAX, &|| false).unwrap())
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

    appending.keep(&mut plan, &landed);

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

#[test]
fn only_a_repeat_reference_that_landed_keeps_the_owner_the_plan_chose() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let (resume, survey) = begun(&mut store, &dir, None);
    let mut appending = Appending::new(&resume, &survey);
    let repeating = writer(9);
    let repeat = |kind, owner| NewEvent {
        kind,
        provenance: Provenance::HarnessText,
        content: json!({"repeats": Address::new(writer(owner), Seq::FIRST).to_string()}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let mut plan = Plan {
        events: vec![
            repeat(EventKind::RepeatReference, 1),
            // A fork observation chose this one's owner.
            repeat(EventKind::RepeatReference, 2),
            // No repeat reference, whatever it holds.
            repeat(EventKind::TranscriptLine, 3),
            // This one did not land.
            repeat(EventKind::RepeatReference, 4),
        ],
        ends: vec![(repeating, false, 0); 4],
        chosen: [1, 3, 4].map(|n| (writer(n), repeating)).into(),
        ..Plan::default()
    };

    appending.keep(&mut plan, &landed(3));

    assert_eq!(appending.chosen, BTreeSet::from([(writer(1), repeating)]));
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

        let (hold_started, ..) = appending
            .say(&mut store, &node, &seen, &plan, &inputs, &mut OsEntropy)
            .unwrap();

        let source = store.source(&resume.source.path).unwrap().unwrap();
        assert_eq!(
            (hold_started, source.held_since),
            (began, after),
            "{before:?} {holds} {whole}"
        );
    }
}
