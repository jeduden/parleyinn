use std::fs;

use testkit::TempDir;

use super::*;
use crate::testing::{FakeFinder, list};
use crate::{ABSENT, Kind};

/// A source file, a probed name and the environment.
fn facts(file: &str, probed: &str, env: &str) -> [(Kind, &'static str, String); 3] {
    [
        (Kind::File, "src/a.rs", file.to_owned()),
        (Kind::Name, "build.rs", probed.to_owned()),
        (Kind::Environment, "LANG", env.to_owned()),
    ]
}

fn borrowed<'a>(facts: &'a [(Kind, &'static str, String)]) -> Vec<(Kind, &'a str, &'a str)> {
    facts.iter().map(|(k, n, v)| (*k, *n, v.as_str())).collect()
}

fn input(file: &str) -> InputList {
    list(&borrowed(&facts(file, ABSENT, "C")))
}

fn finder(file: &str) -> FakeFinder {
    FakeFinder::new(&borrowed(&facts(file, ABSENT, "C")))
}

fn check() -> Check {
    Check {
        entry: Digest::of(b"tests cargo test"),
        declares_reuse: true,
    }
}

fn passed(list: InputList) -> Execution {
    Execution {
        list,
        answer: Answer::Passed,
        reasons: Vec::new(),
        restricted_passed: true,
        run: "run-1".to_owned(),
        tree: "tree-1".to_owned(),
    }
}

fn failed(list: InputList) -> Execution {
    Execution {
        answer: Answer::Failed,
        restricted_passed: false,
        ..passed(list)
    }
}

struct World {
    dir: TempDir,
    store: Store,
}

impl World {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let store = Store::new(dir.path().join("passes-store"));
        Self { dir, store }
    }

    fn keep(&self, file: &str) -> Keeping {
        let execution = passed(input(file));
        self.store
            .keep(&check(), &execution, &finder(file))
            .unwrap()
    }

    fn fail(&self, file: &str) -> Keeping {
        let execution = failed(input(file));
        self.store
            .keep(&check(), &execution, &finder(file))
            .unwrap()
    }

    fn lookup(&self, file: &str) -> Lookup {
        self.store.lookup(&check(), &finder(file)).unwrap()
    }

    fn events(&self) -> Vec<Event> {
        let counts = self.store.counts().unwrap();
        counts.into_iter().map(|c| c.unwrap().event).collect()
    }

    fn folder(&self, name: &str) -> std::path::PathBuf {
        let root = self.dir.path().join("passes-store");
        root.join(check().entry.to_string()).join(name)
    }
}

fn reused(lookup: &Lookup) -> Option<&Pass> {
    match lookup {
        Lookup::Reused(pass) => Some(pass),
        _ => None,
    }
}

#[test]
fn a_kept_pass_answers_a_tree_that_holds_its_facts() {
    let world = World::new();
    assert_eq!(world.keep("1"), Keeping::Kept);
    let lookup = world.lookup("1");
    let pass = reused(&lookup).unwrap();
    assert_eq!((pass.run.as_str(), pass.tree.as_str()), ("run-1", "tree-1"));
    assert_eq!(pass.input_list, input("1").digest());
    assert!(world.events().is_empty());
}

#[test]
fn every_pass_answers_again_when_its_files_return() {
    let world = World::new();
    for file in ["1", "2", "3"] {
        assert_eq!(world.keep(file), Keeping::Kept);
    }
    for file in ["1", "2", "3"] {
        assert!(reused(&world.lookup(file)).is_some(), "{file}");
    }
}

#[test]
fn a_changed_file_is_run_restricted() {
    let world = World::new();
    world.keep("1");
    assert_eq!(world.lookup("2"), Lookup::Restricted(input("1")));
    assert_eq!(world.events(), [Event::Refused(Refusal::ContentsDiffer)]);
}

#[test]
fn anything_else_that_differs_is_run_watched() {
    let world = World::new();
    world.keep("1");
    for now in [
        facts(ABSENT, ABSENT, "C"),
        facts("2", "file", "C"),
        facts("1", ABSENT, "en"),
    ] {
        let lookup = world
            .store
            .lookup(&check(), &FakeFinder::new(&borrowed(&now)));
        assert_eq!(lookup.unwrap(), Lookup::Watched(Refusal::FactsDiffer));
    }
    assert_eq!(
        world.events(),
        vec![Event::Refused(Refusal::FactsDiffer); 3]
    );
}

#[test]
fn an_empty_store_is_run_watched() {
    let world = World::new();
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::NothingKept));
    assert_eq!(world.events(), [Event::Refused(Refusal::NothingKept)]);
}

#[test]
fn a_check_that_declares_no_reuse_keeps_and_reuses_nothing() {
    let world = World::new();
    let check = Check {
        declares_reuse: false,
        ..check()
    };
    for execution in [passed(input("1")), failed(input("1"))] {
        let keeping = world.store.keep(&check, &execution, &finder("1")).unwrap();
        assert_eq!(keeping, Keeping::NotKept(vec![NotKept::Undeclared]));
    }
    let lookup = world.store.lookup(&check, &finder("1")).unwrap();
    assert_eq!(lookup, Lookup::Watched(Refusal::Undeclared));
    assert!(!world.folder("").exists());
    assert_eq!(world.events().len(), 3);
}

#[test]
fn a_pass_with_a_reason_or_no_restricted_pass_is_not_kept() {
    let world = World::new();
    let execution = Execution {
        reasons: vec!["process-left-behind".to_owned(), "ran-no-test".to_owned()],
        restricted_passed: false,
        ..passed(input("1"))
    };
    let why = vec![
        watched("process-left-behind"),
        watched("ran-no-test"),
        NotKept::NoRestrictedPass,
    ];
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    assert_eq!(keeping, Keeping::NotKept(why.clone()));
    let counted: Vec<_> = why.into_iter().map(Event::NotKept).collect();
    assert_eq!(world.events(), counted);
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::NothingKept));
}

#[test]
fn a_failed_check_is_not_kept() {
    let world = World::new();
    let execution = Execution {
        reasons: vec!["killed".to_owned()],
        ..failed(input("1"))
    };
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    let why = vec![NotKept::Failed, watched("killed")];
    assert_eq!(keeping, Keeping::NotKept(why));
}

fn watched(name: &str) -> NotKept {
    NotKept::Watch(name.to_owned())
}

#[test]
fn a_check_with_no_answer_is_counted_and_neither_kept_nor_remembered() {
    let world = World::new();
    world.keep("1");
    let execution = Execution {
        answer: Answer::NoAnswer,
        reasons: vec!["timed-out".to_owned()],
        ..passed(input("1"))
    };
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    let why = vec![NotKept::NoAnswer, watched("timed-out")];
    assert_eq!(keeping, Keeping::NotKept(why.clone()));
    let counted: Vec<_> = why.into_iter().map(Event::NotKept).collect();
    assert_eq!(world.events(), counted);
    assert!(!world.folder("failures").exists());
    assert!(reused(&world.lookup("1")).is_some(), "nothing is stopped");
    assert_eq!(world.keep("1"), Keeping::Kept);
}

#[test]
fn a_pass_with_no_answer_is_not_written() {
    let world = World::new();
    let execution = Execution {
        answer: Answer::NoAnswer,
        ..passed(input("1"))
    };
    world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::NothingKept));
}

#[test]
fn a_failure_with_an_empty_input_list_is_not_remembered() {
    let world = World::new();
    let execution = failed(InputList::default());
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    assert_eq!(keeping, Keeping::NotKept(vec![NotKept::Failed]));
    assert_eq!(world.keep("1"), Keeping::Kept);
    assert!(reused(&world.lookup("1")).is_some());
}

#[test]
fn a_failure_with_an_empty_input_list_still_stops_beside_a_kept_pass() {
    let world = World::new();
    world.keep("1");
    let execution = failed(InputList::default());
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    assert_eq!(keeping, Keeping::Stopped(Stop::FailureAfterPass));
}

fn assert_stopped(world: &World) {
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::Stopped));
    assert_eq!(world.keep("2"), Keeping::NotKept(vec![NotKept::Stopped]));
    assert_eq!(world.fail("2"), Keeping::NotKept(vec![NotKept::Stopped]));
}

#[test]
fn a_pass_after_a_failure_on_the_same_facts_stops_the_check() {
    let world = World::new();
    assert_eq!(world.fail("1"), Keeping::NotKept(vec![NotKept::Failed]));
    assert_eq!(world.keep("1"), Keeping::Stopped(Stop::PassAfterFailure));
    assert!(
        world
            .events()
            .contains(&Event::Stopped(Stop::PassAfterFailure))
    );
    assert_stopped(&world);
}

#[test]
fn a_pass_that_would_not_be_kept_still_stops_the_check() {
    let world = World::new();
    world.fail("1");
    let execution = Execution {
        reasons: vec!["needed-retry".to_owned()],
        ..passed(input("1"))
    };
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("1"))
        .unwrap();
    assert_eq!(keeping, Keeping::Stopped(Stop::PassAfterFailure));
}

#[test]
fn a_failure_after_a_pass_on_the_same_facts_stops_the_check() {
    let world = World::new();
    world.keep("1");
    world.keep("2");
    assert_eq!(world.fail("1"), Keeping::Stopped(Stop::FailureAfterPass));
    assert_stopped(&world);
}

#[test]
fn failures_take_no_place_and_an_unrelated_one_stops_nothing() {
    let world = World::new();
    world.keep("1");
    for n in 2..12 {
        world.fail(&n.to_string());
    }
    assert!(reused(&world.lookup("1")).is_some());
}

#[test]
fn a_tree_that_holds_a_kept_pass_and_a_failure_stops_the_check() {
    let world = World::new();
    world.keep("1");
    let other = list(&[(Kind::Folder, "tests", "a b")]);
    let elsewhere = FakeFinder::new(&[(Kind::Folder, "tests", "a b")]);
    world
        .store
        .keep(&check(), &failed(other), &elsewhere)
        .unwrap();
    let source = facts("1", ABSENT, "C");
    let mut both = borrowed(&source);
    both.push((Kind::Folder, "tests", "a b"));
    let lookup = world
        .store
        .lookup(&check(), &FakeFinder::new(&both))
        .unwrap();
    assert_eq!(lookup, Lookup::Watched(Refusal::Stopped));
    assert!(world.events().contains(&Event::Stopped(Stop::BothHold)));
    assert_stopped(&world);
}

#[test]
fn a_dropped_set_of_names_keeps_its_passes_for_its_return() {
    let world = World::new();
    let named = |n: usize| list(&[(Kind::File, &format!("f{n}"), "1")]);
    let all: Vec<_> = (0..9).map(|n| (Kind::File, format!("f{n}"), "1")).collect();
    let all: Vec<_> = all.iter().map(|(k, n, v)| (*k, n.as_str(), *v)).collect();
    let here = FakeFinder::new(&all);
    for n in 0..9 {
        world
            .store
            .keep(&check(), &passed(named(n)), &here)
            .unwrap();
    }
    let only_first = FakeFinder::new(&[(Kind::File, "f0", "1")]);
    let lookup = |finder: &FakeFinder| world.store.lookup(&check(), finder).unwrap();
    assert_eq!(lookup(&only_first), Lookup::Watched(Refusal::FactsDiffer));
    let again = Execution {
        list: list(&[(Kind::File, "f0", "2")]),
        ..passed(named(0))
    };
    let changed = FakeFinder::new(&[(Kind::File, "f0", "2")]);
    world.store.keep(&check(), &again, &changed).unwrap();
    assert!(reused(&lookup(&only_first)).is_some());
}

#[test]
fn a_corrupt_pass_answers_nothing_and_is_counted() {
    let world = World::new();
    world.keep("1");
    let pass = world.folder("passes").join(input("1").digest().to_string());
    fs::write(pass, "{").unwrap();
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::Corrupt));
    assert_eq!(
        world.events(),
        [Event::Corrupt, Event::Refused(Refusal::Corrupt)]
    );
}

#[test]
fn a_corrupt_input_list_answers_nothing_and_is_counted() {
    let world = World::new();
    world.keep("1");
    let slot = world
        .folder("lists")
        .join(input("1").names().digest().to_string());
    fs::write(slot, "{").unwrap();
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::Corrupt));
    assert_eq!(world.events()[0], Event::Corrupt);
}

#[test]
fn a_failure_that_cannot_be_read_lets_nothing_be_reused_or_kept() {
    let world = World::new();
    world.keep("1");
    world.fail("3");
    let failure = world
        .folder("failures")
        .join(input("3").digest().to_string());
    fs::write(failure, "{").unwrap();
    assert_eq!(world.lookup("1"), Lookup::Watched(Refusal::Corrupt));
    assert_eq!(world.keep("2"), Keeping::NotKept(vec![NotKept::Corrupt]));
    let unkept = world.folder("passes").join(input("2").digest().to_string());
    assert!(
        !unkept.exists(),
        "a pass reported as not kept stays off disk"
    );
    let execution = Execution {
        reasons: vec!["killed".to_owned()],
        ..passed(input("2"))
    };
    let keeping = world
        .store
        .keep(&check(), &execution, &finder("2"))
        .unwrap();
    let why = vec![watched("killed"), NotKept::Corrupt];
    assert_eq!(keeping, Keeping::NotKept(why));
}

#[test]
fn a_corrupt_pass_is_counted_when_a_failure_looks_through_the_passes() {
    let world = World::new();
    world.keep("1");
    let pass = world.folder("passes").join(input("1").digest().to_string());
    fs::write(pass, "{").unwrap();
    assert_eq!(world.fail("1"), Keeping::NotKept(vec![NotKept::Failed]));
    assert!(world.events().contains(&Event::Corrupt));
}

#[test]
fn a_tree_or_a_store_that_cannot_be_used_is_an_error() {
    let world = World::new();
    world.keep("1");
    let broken = FakeFinder::broken();
    let looked = world.store.lookup(&check(), &broken);
    assert!(matches!(looked, Err(Error::Find(_))));
    let kept = world.store.keep(&check(), &failed(input("1")), &broken);
    assert!(matches!(kept, Err(Error::Find(_))));

    let plain = world.dir.path().join("plain");
    fs::write(&plain, "").unwrap();
    let store = Store::new(plain);
    assert!(store.lookup(&check(), &finder("1")).is_err());
    assert!(
        store
            .keep(&check(), &passed(input("1")), &finder("1"))
            .is_err()
    );
    assert!(store.counts().is_err());
}
