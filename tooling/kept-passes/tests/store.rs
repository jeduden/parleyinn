//! The store's public API against files in a temporary directory, with
//! a finder that reads real files.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::thread;

use kept_passes::{
    ABSENT, Answer, Check, Digest, Event, Execution, Fact, Finder, InputList, Keeping, Kind,
    Lookup, Refusal, Stop, Store,
};
use testkit::TempDir;

/// The files under a directory, valued by the digest of their contents.
struct Files(PathBuf);

impl Finder for Files {
    fn found(&self, _: Kind, name: &str) -> io::Result<String> {
        match fs::read(self.0.join(name)) {
            Ok(bytes) => Ok(Digest::of(&bytes).to_string()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ABSENT.to_owned()),
            Err(error) => Err(error),
        }
    }
}

fn execution(files: &Files, answer: Answer) -> io::Result<Execution> {
    let fact = Fact {
        kind: Kind::File,
        name: "lib.rs".to_owned(),
        value: files.found(Kind::File, "lib.rs")?,
    };
    Ok(Execution {
        list: InputList::from_iter([fact]),
        answer,
        reasons: Vec::new(),
        restricted_passed: true,
        run: "run-1".to_owned(),
        tree: "tree-1".to_owned(),
    })
}

fn check() -> Check {
    Check {
        entry: Digest::of(b"tests cargo test"),
        declares_reuse: true,
    }
}

#[test]
fn a_pass_answers_across_processes_until_the_check_stops() {
    let dir = TempDir::new().unwrap();
    let files = Files(dir.path().to_owned());
    let root = dir.path().join("kept");
    let source = dir.path().join("lib.rs");
    fs::write(&source, "one").unwrap();

    let first = Store::new(root.clone());
    let passed = execution(&files, Answer::Passed).unwrap();
    let keeping = first.keep(&check(), &passed, &files).unwrap();
    assert_eq!(keeping, Keeping::Kept);

    let second = Store::new(root);
    let lookup = second.lookup(&check(), &files).unwrap();
    assert!(matches!(lookup, Lookup::Reused(pass) if pass.facts == passed.list));

    fs::write(&source, "two").unwrap();
    let lookup = second.lookup(&check(), &files).unwrap();
    assert_eq!(lookup, Lookup::Restricted(passed.list.clone()));

    fs::write(&source, "one").unwrap();
    let failed = execution(&files, Answer::Failed).unwrap();
    let keeping = second.keep(&check(), &failed, &files).unwrap();
    assert_eq!(keeping, Keeping::Stopped(Stop::FailureAfterPass));
    let lookup = first.lookup(&check(), &files).unwrap();
    assert_eq!(lookup, Lookup::Watched(Refusal::Stopped));

    let counted: Vec<_> = first.counts().unwrap().into_iter().flatten().collect();
    let events: Vec<_> = counted.iter().map(|c| c.event.clone()).collect();
    let want = [
        Event::Refused(Refusal::ContentsDiffer),
        Event::Stopped(Stop::FailureAfterPass),
        Event::Refused(Refusal::Stopped),
    ];
    assert_eq!(events, want);
}

#[test]
fn writers_sharing_a_store_leave_whole_entries() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("kept");
    fs::write(dir.path().join("lib.rs"), "one").unwrap();
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let files = Files(dir.path().to_owned());
                let store = Store::new(root.clone());
                let passed = execution(&files, Answer::Passed).unwrap();
                for _ in 0..10 {
                    let keeping = store.keep(&check(), &passed, &files).unwrap();
                    assert_eq!(keeping, Keeping::Kept);
                    let lookup = store.lookup(&check(), &files).unwrap();
                    assert!(matches!(lookup, Lookup::Reused(_)));
                }
            });
        }
    });
    assert!(Store::new(root).counts().unwrap().is_empty());
}
