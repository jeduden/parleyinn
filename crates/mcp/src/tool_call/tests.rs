use std::cell::RefCell;

use serde_json::json;

use super::*;

/// Runs that answer each tool-use id from a table, recording each wait.
struct Table {
    serving: bool,
    runs: Vec<(&'static str, &'static str)>,
    unread: bool,
    asked: RefCell<Vec<(String, Duration)>>,
}

impl Table {
    fn new(runs: &[(&'static str, &'static str)]) -> Self {
        Self {
            serving: true,
            runs: runs.to_vec(),
            unread: false,
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Runs for Table {
    fn serving(&self) -> bool {
        self.serving
    }

    fn find(&self, tool_use_id: &str, wait: Duration) -> Looked {
        self.asked.borrow_mut().push((tool_use_id.to_owned(), wait));
        let found: Vec<String> = self
            .runs
            .iter()
            .filter(|(id, _)| *id == tool_use_id)
            .map(|(_, run)| (*run).to_owned())
            .collect();
        let waited = if found.is_empty() {
            wait
        } else {
            Duration::ZERO
        };
        Looked {
            runs: found,
            unread: self.unread,
            waited,
        }
    }
}

fn params(tool_use_id: Option<&str>) -> Value {
    let mut params = json!({"name": "event_search", "arguments": {"run": "s/other"}});
    if let Some(id) = tool_use_id {
        params["_meta"] = json!({"claudecode/toolUseId": id, "progressToken": 2});
    }
    params
}

#[test]
fn the_run_is_the_one_whose_line_carries_the_tool_use_id_never_the_arguments() {
    let runs = Table::new(&[("toolu_1", "s/main"), ("toolu_1", "s/main")]);

    let found = find(Some(&runs), &params(Some("toolu_1")));

    assert_eq!(
        found,
        Found {
            tool_use_id: Some("toolu_1".to_owned()),
            run: Ok(Some("s/main".to_owned())),
            waited: Duration::ZERO,
        }
    );
    assert_eq!(*runs.asked.borrow(), [("toolu_1".to_owned(), WAIT)]);
}

#[test]
fn a_call_with_no_tool_use_id_is_refused_without_waiting() {
    let runs = Table::new(&[]);

    for params in [params(None), params(Some(""))] {
        let found = find(Some(&runs), &params);
        assert_eq!(found.tool_use_id, None);
        assert_eq!(found.run, Err(Cause::NoToolUseId));
        assert_eq!(found.waited, Duration::ZERO);
    }
    assert!(runs.asked.borrow().is_empty());
}

#[test]
fn no_line_in_time_or_lines_of_two_runs_are_refused_naming_the_cause() {
    let runs = Table::new(&[("toolu_2", "s/main"), ("toolu_2", "s/agent")]);

    let missing = find(Some(&runs), &params(Some("toolu_9")));
    let ambiguous = find(Some(&runs), &params(Some("toolu_2")));

    assert_eq!((missing.run, missing.waited), (Err(Cause::NotFound), WAIT));
    assert_eq!(ambiguous.run, Err(Cause::Ambiguous));
}

#[test]
fn a_call_is_refused_while_an_unread_line_may_be_another_run_s() {
    let mut runs = Table::new(&[("toolu_1", "s/main")]);
    runs.unread = true;

    let one = find(Some(&runs), &params(Some("toolu_1")));
    let none = find(Some(&runs), &params(Some("toolu_9")));

    assert_eq!(one.run, Err(Cause::Ambiguous));
    assert_eq!(none.run, Err(Cause::NotFound));
}

#[test]
fn each_cause_has_its_own_name_and_fixed_refusal() {
    let causes = [Cause::NoToolUseId, Cause::NotFound, Cause::Ambiguous];
    let names: std::collections::BTreeSet<&str> = causes.iter().map(|c| c.as_str()).collect();
    let refusals: std::collections::BTreeSet<&str> = causes.iter().map(|c| c.refusal()).collect();

    assert_eq!((names.len(), refusals.len()), (3, 3));
    assert!(refusals.iter().all(|r| r.contains("tool-use id")));
    assert_eq!(
        Cause::Ambiguous.refusal(),
        "transcript lines of two runs carry the call's tool-use id, or may, as some were \
         still unread after 2 s, so the run that made it cannot be told"
    );
}

/// Before a session binding is held, and while capture is off (ADM-02),
/// ingest reads no line to find: no call is refused for it, or waits.
#[test]
fn while_no_run_is_served_a_call_has_none_and_no_line_is_looked_for() {
    let runs = Table {
        serving: false,
        ..Table::new(&[("toolu_1", "s/main")])
    };

    for id in [Some("toolu_1"), None] {
        for runs in [Some(&runs as &dyn Runs), None] {
            let under_none = Found {
                tool_use_id: id.map(str::to_owned),
                run: Ok(None),
                waited: Duration::ZERO,
            };
            assert_eq!(find(runs, &params(id)), under_none);
        }
    }
    assert!(runs.asked.borrow().is_empty());
}
