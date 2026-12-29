use std::path::Path;

use administration::home::Home;
use key::random::OsEntropy;
use testkit::TempDir;

use super::*;
use crate::Inputs;
use crate::observed::Observed;
use crate::reading::found::Found;
use crate::reading::started;
use crate::run::Defaults;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// A plan of five events: prompts at 1 and 3, background ends at 2 and 4,
/// and a repeat of the writer 1's line at 2 and at 4.
fn plan() -> Plan {
    let mut plan = Plan {
        prompts: vec![
            (1, "p1".to_owned(), Outcome::Matched),
            (3, "p3".to_owned(), Outcome::Conflict),
        ],
        completions: vec![(2, "toolu_2".to_owned()), (4, "toolu_4".to_owned())],
        ..Plan::default()
    };
    for before in [2, 4] {
        plan.found.add(before, Found::Chosen(writer(1), writer(9)));
    }

    plan
}

/// PRV-08, REC-28, REC-04: a transaction takes what follows from its own
/// lines, each by its index in it, and an owner is chosen once.
#[test]
fn a_transaction_takes_only_what_follows_from_its_own_lines() {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    let inputs = Inputs {
        interactive: true,
        ..Inputs::default()
    };
    let (_, node) = started(&home, &inputs, &mut OsEntropy).unwrap();
    let (observed, defaults) = (Observed::default(), Defaults::of(Path::new("t.jsonl")));
    let seen = Seen::of(&observed, &defaults, "t", None, (&inputs, false));
    let plan = plan();
    let mut said = Said::default();
    let mut take = |range: Range<usize>| {
        let (follows, more) =
            follows(&plan, &range, (&seen, &node), &said, &mut OsEntropy).unwrap();
        said.add(more);
        follows.map(|f| {
            assert_eq!(f.writer, node.device_writer());
            let events: Vec<_> = f.events.iter().map(|e| (e.line, e.event.kind)).collect();
            (events, f.used)
        })
    };
    let used = |id: &str| vec![("t".to_owned(), id.to_owned())];

    assert_eq!(take(0..1), None, "nothing follows from the first line");
    assert_eq!(
        take(1..3),
        Some((
            vec![
                (Some(0), EventKind::PromptMatch),
                (Some(1), EventKind::CompletionEvent),
                (None, EventKind::RepeatOwner),
            ],
            used("p1")
        ))
    );
    assert_eq!(
        take(3..5),
        Some((
            vec![
                (Some(0), EventKind::PromptMatch),
                (Some(1), EventKind::CompletionEvent),
            ],
            used("p3")
        )),
        "the owner was chosen before"
    );
    assert_eq!(
        said,
        Said {
            matched: 1,
            conflicts: 1,
            not_attended: 1,
            owners: [(writer(1), writer(9))].into(),
        }
    );
}
