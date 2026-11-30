use std::fs;

use serde_json::Value;

use super::*;
use crate::tests::{DEV, Process};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";
const SCRIPT: &str = "scripts/check.sh";
const PROGRAM: &str = "scripts/ci-gate.sh";

const LIST: &str = "# gates\nfmt|cargo fmt\nlint|cargo clippy\n";

fn exe() -> io::Result<Digest> {
    Ok(Digest::of(&[b"parinn"]))
}

/// A recorded Bash call of `command` and its result, numbered `n`, its
/// `is_error` as given.
pub(crate) fn bash(n: u64, command: &str, is_error: bool) -> Vec<Value> {
    let mut pair = testkit::transcript::pair(n, "output").unwrap();
    pair[0]["message"]["content"][0]["input"]["command"] = serde_json::json!(command);
    pair[1]["message"]["content"][0]["is_error"] = serde_json::json!(is_error);
    pair
}

/// A process whose node has started by ingesting run `t`, which ran
/// fmt's planned command, passing, and lint's, failing; and a directory
/// of files beside it.
struct World {
    p: Process,
}

/// Each worktree match before and after the call `id`, each saying
/// `matches` for the commit and `tree`.
pub(crate) fn both_sides(id: &str, tree: &str) -> Vec<store::WorktreeMatch> {
    [store::Side::Before, store::Side::After]
        .map(|side| store::WorktreeMatch {
            tool_use_id: id.to_owned(),
            side,
            commit_id: Some(COMMIT.to_owned()),
            tree_id: Some(tree.to_owned()),
            state: store::WorktreeMatchState::Matches,
        })
        .to_vec()
}

impl World {
    fn new() -> Self {
        Self::recording(None)
    }

    /// The world in which each check's call recorded REC-27's worktree
    /// matches, before and after it, saying `matches` for the commit
    /// and `tree`.
    fn bound(tree: &str) -> Self {
        Self::recording(Some(tree))
    }

    fn recording(tree: Option<&str>) -> Self {
        Self::matching(tree, 2)
    }

    /// The world whose worktree matches say `matches` for `tree` around
    /// each of the first `calls` calls of run `t`, when a tree is given.
    fn matching(tree: Option<&str>, calls: u64) -> Self {
        let p = Process::new();
        if let Some(tree) = tree {
            let matched: Vec<_> = (1..=calls)
                .flat_map(|n| both_sides(&format!("toolu_fixture{n}"), tree))
                .collect();
            worktree_matches::tests::hold(&p, "t", "/w/app", &matched);
        }
        let w = Self { p };
        let checks = w.checks();
        let list = ListOfChecks::parse(LIST.as_bytes()).unwrap();
        let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
        let command = |i: usize| planner.command(&list.checks[i]).unwrap();
        let lines: String = [bash(1, &command(0), false), bash(2, &command(1), true)]
            .concat()
            .iter()
            .map(|l| format!("{l}\n"))
            .collect();
        let path = w.p.transcript(&lines);
        let (code, _, err) = w.p.invoke(&["ingest", "--path", &path], &DEV);
        assert_eq!(code, EXIT_OK, "{err}");
        w
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.p.dir.path().join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    fn run(&self, args: &[&str]) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let seams = Seams { executable: &exe };
        let code = self.p.with_context(&DEV, |ctx| {
            dispatch(
                args.iter().map(|a| (*a).to_owned()),
                ctx,
                &seams,
                &mut out,
                &mut err,
            )
        });

        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn checks(&self) -> String {
        self.file("checks.txt", LIST)
    }

    fn make(&self, extra: &[&str]) -> (u8, String, String) {
        let checks = self.checks();
        let mut args = make_args(&checks);
        args.extend_from_slice(extra);
        self.run(&args)
    }

    /// The `check` arguments for the receipt file at `receipt`, naming
    /// this node's key and the stub executable.
    fn check(&self, receipt: &str, extra: &[&str]) -> (u8, String, String) {
        let key = {
            let home = self.p.with_context(&DEV, |ctx| ctx.home().unwrap());
            DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
                .unwrap()
                .public()
        };
        let checks = self.checks();
        let keys = self.file("keys.txt", &format!("# keys\n{key}\n"));
        let exes = self.file("exes.txt", &format!("{}\n", Digest::of(&[b"parinn"])));
        let mut args = vec![
            "check",
            receipt,
            "--checks",
            &checks,
            "--keys",
            &keys,
            "--executables",
            &exes,
            "--commit",
            COMMIT,
            "--tree",
            TREE,
        ];
        args.extend_from_slice(extra);
        self.run(&args)
    }
}

/// `make`'s arguments for the list at `checks`.
fn make_args(checks: &str) -> Vec<&str> {
    vec![
        "make",
        "--checks",
        checks,
        "--commit",
        COMMIT,
        "--tree",
        TREE,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
    ]
}

/// `args` with the value after `flag` replaced by `value`.
#[track_caller]
fn with_value<'a>(mut args: Vec<&'a str>, flag: &str, value: &'a str) -> Vec<&'a str> {
    let at = args.iter().position(|a| *a == flag).unwrap() + 1;
    args[at] = value;
    args
}

fn json(out: &str) -> Value {
    serde_json::from_str(out).unwrap()
}

#[test]
fn plan_prints_each_check_with_its_planned_command_and_changes_nothing() {
    let w = World::new();
    let checks = w.checks();

    let (code, out, err) = w.run(&[
        "plan",
        "--checks",
        &checks,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
    ]);

    assert_eq!(code, EXIT_OK, "{err}");
    let plan = json(&out);
    assert_eq!(plan["checks"].as_array().unwrap().len(), 2);
    assert_eq!(plan["checks"][1]["name"], "lint");
    let digest = ListOfChecks::parse(LIST.as_bytes()).unwrap().checks[1].entry_digest;
    assert_eq!(
        plan["checks"][1]["command"],
        format!("{SCRIPT} --checks {checks} --entry-digest {digest} --program {PROGRAM} lint")
    );
}

#[test]
fn plan_refuses_a_flag_that_is_not_plain_and_a_check_it_cannot_name() {
    let w = World::new();
    let checks = w.checks();
    let (code, _, err) = w.run(&[
        "plan",
        "--checks",
        &checks,
        "--script",
        SCRIPT,
        "--program",
        "make test",
    ]);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("--program holds white space"), "{err}");

    let odd = w.file("odd.txt", "a;b|x\n");
    let (code, _, err) = w.run(&[
        "plan",
        "--checks",
        &odd,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("check \"a;b\" holds white space"), "{err}");
}

/// `results` are fresh unbound claims, passing as `passed` says, and
/// name no event of the record.
#[track_caller]
fn assert_fresh_unbound_claims(results: &Value, passed: &[bool]) {
    let results = results.as_array().unwrap();
    assert_eq!(results.len(), passed.len());
    for (result, passed) in results.iter().zip(passed) {
        assert_eq!(result["evidence_class"], "claim");
        assert_eq!(result["tree"], "unbound");
        assert_eq!(result["reused"], false);
        assert_eq!(result["passed"], *passed);
    }
    assert!(results.iter().all(|r| r.get("address").is_none()));
}

#[test]
fn make_signs_each_result_unbound_as_a_claim_and_check_finds_every_check_a_gap() {
    let w = World::new();
    let (code, receipt, err) = w.make(&[]);
    assert_eq!(code, EXIT_OK, "{err}");
    let body = &json(&receipt)["body"];
    assert_fresh_unbound_claims(&body["results"], &[true, false]);
    assert_eq!(body["executable"], Digest::of(&[b"parinn"]).to_hex());
    let file = w.file("receipt.json", &receipt);

    let (code, out, err) = w.check(&file, &[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let report = json(&out);
    assert_eq!(report["accepted"], true);
    assert_eq!(report["answered"], serde_json::json!([]));
    assert_eq!(report["gaps"].as_array().unwrap().len(), 3);
    assert_eq!(report["gaps"][2]["name"], "review");
    assert!(err.contains("gap fmt: its evidence class claim is below own check"));
    assert!(err.contains("gap lint: its result failed"), "{err}");
}

#[test]
fn a_result_bound_to_the_head_s_tree_is_an_own_check_that_answers_its_check() {
    let w = World::bound(TREE);
    let (code, receipt, err) = w.make(&[]);
    assert_eq!(code, EXIT_OK, "{err}");
    let results = &json(&receipt)["body"]["results"];
    assert_eq!(results[0]["evidence_class"], "own check");
    assert_eq!(results[0]["tree"], TREE);
    let file = w.file("receipt.json", &receipt);

    let (code, out, err) = w.check(&file, &[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let report = json(&out);
    assert_eq!(report["answered"], serde_json::json!(["fmt"]));
    assert_eq!(report["gaps"][0]["name"], "lint");
    assert_eq!(report["gaps"][0]["reason"], "its result failed");
}

#[test]
fn worktree_matches_for_another_tree_leave_each_result_unbound_a_claim() {
    let w = World::bound(&TREE.replace('2', "3"));

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_fresh_unbound_claims(&json(&receipt)["body"]["results"], &[true, false]);
}

#[test]
fn a_named_os_user_enters_each_planned_command_and_make_looks_for_it() {
    let w = World::new();
    let checks = w.checks();
    let (code, out, err) = w.run(&[
        "plan",
        "--checks",
        &checks,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
        "--os-user",
        "checker",
    ]);
    assert_eq!(code, EXIT_OK, "{err}");
    let command = json(&out)["checks"][0]["command"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        command.contains(" --os-user checker --program "),
        "{command}"
    );

    // The run ran the commands without --os-user, so none is this plan's.
    let (code, receipt, err) = w.make(&["--os-user", "checker"]);
    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
    let lines: String = bash(3, &command, false)
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = crate::tests::transcript_in(&w.p, "p", "u.jsonl", lines.as_bytes());
    let (code, _, err) =
        w.p.invoke(&["ingest", "--path", &path.display().to_string()], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let (code, receipt, err) = w.make(&["--os-user", "checker"]);
    assert_eq!(code, EXIT_OK, "{err}");
    let results = &json(&receipt)["body"]["results"];
    assert_fresh_unbound_claims(results, &[true]);
    assert_eq!(
        results[0]["name"], "fmt",
        "the result run under its command is kept"
    );
    let (code, _, err) = w.make(&["--os-user", "a b"]);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("--os-user holds white space"), "{err}");
}

/// The details of the audit entries of `p`'s home that `counter` counts.
fn counted(p: &Process, counter: &str) -> Vec<String> {
    audit::log::Log::new(p.parinn_home().join("audit"))
        .entries()
        .unwrap()
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| e.detail)
        .collect()
}

#[test]
fn each_gap_and_each_refusal_is_audited_and_counted() {
    let w = World::new();
    let (_, receipt, _) = w.make(&[]);
    let file = w.file("receipt.json", &receipt);

    assert_eq!(w.check(&file, &[]).0, EXIT_OK);
    assert_eq!(
        counted(&w.p, "result_receipt_gap"),
        [
            "a gap, a claim, for check fmt",
            "a gap, a failed result, for check lint",
            "a gap, the author's own word, for review",
        ]
    );

    let tampered = w.file(
        "t.json",
        &receipt.replace("\"passed\":true", "\"passed\":false"),
    );
    let (code, _, err) = w.check(&tampered, &[]);
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        counted(&w.p, "result_receipt_refused"),
        ["the signature does not verify under the result receipt's domain tag"]
    );
    assert_eq!(
        counted(&w.p, "result_receipt_gap")[3..],
        [
            "a gap, the receipt refused, for check fmt",
            "a gap, the receipt refused, for check lint",
            "a gap, the author's own word, for review",
        ]
    );
    for gap in ["fmt", "lint"] {
        let said = format!("gap {gap}: the receipt is refused");
        assert!(err.contains(&said), "{err}");
    }
}

#[test]
fn an_audit_that_fails_is_logged_and_changes_no_exit_status() {
    let w = World::new();
    let (_, receipt, _) = w.make(&[]);
    let file = w.file("receipt.json", &receipt);
    // The audit log is a directory: a file in its place takes no entry.
    let log = w.p.parinn_home().join("audit");
    let _ = fs::remove_dir_all(&log);
    fs::write(&log, "").unwrap();
    crate::tests::set_mode(&log, 0o600);

    let mut got = (0, String::new(), String::new());
    crate::tests::log_with(&w.p, None, || got = w.check(&file, &[]));

    let (code, out, _) = got;
    assert_eq!(code, EXIT_OK);
    assert_eq!(json(&out)["accepted"], true);
    assert!(log.is_file());
    let warned: Vec<Value> = crate::tests::logged_lines(&w.p)
        .into_iter()
        .filter(|l| l["fields"]["what"] == "audit a result receipt's gap")
        .collect();
    assert_eq!(warned.len(), 3, "each gap's failed audit is logged");
    assert_eq!(warned[0]["fields"]["message"], "failed");
    assert_eq!(warned[0]["level"], "warn");
}

#[test]
fn make_carries_the_review_outcome_and_the_earlier_receipt() {
    let w = World::new();
    let (_, first, _) = w.make(&[]);
    let first = w.file("first.json", &first);
    let review = w.file("review.txt", "no blocking findings\n");

    let (code, second, err) = w.make(&["--follows", &first, "--review-outcome", &review]);

    assert_eq!(code, EXIT_OK, "{err}");
    let body = &json(&second)["body"];
    assert_eq!(body["review"]["content"], "no blocking findings\n");
    assert_eq!(
        body["follows"],
        Digest::of(&[fs::read(&first).unwrap().as_slice()]).to_hex()
    );
    let second = w.file("second.json", &second);
    assert_eq!(w.check(&second, &["--follows", &first]).0, EXIT_OK);
    let (code, out, _) = w.check(&second, &[]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(out.contains("not given"));
}

#[test]
fn an_earlier_receipt_that_does_not_read_stops_no_receipt_and_is_counted() {
    let w = World::new();
    let earlier = w.file("earlier.json", "not a receipt");

    let (code, receipt, err) = w.make(&["--follows", &earlier]);

    assert_eq!(code, EXIT_OK, "{err}");
    let body = &json(&receipt)["body"];
    assert_eq!(body["follows"], Digest::of(&[b"not a receipt"]).to_hex());
    assert_eq!(
        counted(&w.p, "result_receipt_not_reused"),
        ["nothing reused: the earlier receipt does not read"]
    );
}

#[test]
fn a_changed_receipt_is_refused_with_exit_1() {
    let w = World::new();
    let (_, receipt, _) = w.make(&[]);
    let file = w.file(
        "r.json",
        &receipt.replace("\"passed\":true", "\"passed\":false"),
    );

    let (code, out, err) = w.check(&file, &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(json(&out)["accepted"], false);
    assert!(err.contains("refused: the signature does not verify"));
}

#[test]
fn an_oversize_receipt_is_refused_unread() {
    let w = World::new();
    let big = w.file("big.json", &" ".repeat(receipt::MAX_SIZE + 10));

    let (code, out, _) = w.check(&big, &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(out.contains("byte cap"));
}

#[test]
fn make_refuses_a_check_it_cannot_name() {
    let w = World::new();
    let odd = w.file("odd.txt", "a;b|x\n");

    let (code, out, err) = w.run(&make_args(&odd));

    assert_eq!(code, EXIT_FAILURE);
    assert!(out.is_empty());
    assert!(err.contains("check \"a;b\" holds white space"), "{err}");
}

#[test]
fn a_check_no_run_ran_has_no_result() {
    let w = World::new();
    let checks = w.file("checks.txt", &format!("{LIST}test|cargo test\n"));

    let (code, receipt, err) = w.run(&make_args(&checks));

    assert_eq!(code, EXIT_OK, "{err}");
    let results = json(&receipt)["body"]["results"].clone();
    let names: Vec<&str> = results
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["fmt", "lint"], "{results}");
}

#[test]
fn every_run_this_node_recorded_counts_and_a_recorded_failure_stands_before_a_pass() {
    let w = World::new();
    // Run t passed fmt and failed lint; run u fails fmt, passes lint, and
    // alone runs doc, so each run gives a result only it holds.
    let all = format!("{LIST}doc|cargo doc\n");
    let checks = w.file("checks.txt", &all);
    let list = ListOfChecks::parse(all.as_bytes()).unwrap();
    let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
    let command = |i: usize| planner.command(&list.checks[i]).unwrap();
    let lines: String = [
        bash(3, &command(0), true),
        bash(4, &command(1), false),
        bash(5, &command(2), false),
    ]
    .concat()
    .iter()
    .map(|l| format!("{l}\n"))
    .collect();
    let path = crate::tests::transcript_in(&w.p, "p", "u.jsonl", lines.as_bytes());
    let path = path.display().to_string();
    let (code, _, err) = w.p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, receipt, err) = w.run(&make_args(&checks));

    assert_eq!(code, EXIT_OK, "{err}");
    let results = json(&receipt)["body"]["results"].clone();
    let got: Vec<(&str, bool)> = results
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["passed"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        got,
        [("fmt", false), ("lint", false), ("doc", true)],
        "u's fmt failure, t's lint failure and u's doc pass stand"
    );
    assert_fresh_unbound_claims(&results, &[false, false, true]);
}

#[test]
fn a_node_with_a_key_and_no_record_signs_a_receipt_with_no_result() {
    let w = World::new();
    let store = w.p.parinn_home().join("store.db");
    for suffix in ["", "-wal", "-shm"] {
        let path = PathBuf::from(format!("{}{suffix}", store.display()));
        if let Err(e) = fs::remove_file(&path) {
            assert_eq!(e.kind(), io::ErrorKind::NotFound, "{}: {e}", path.display());
        }
        assert!(!path.exists(), "{}", path.display());
    }
    fs::write(&store, "").unwrap();
    crate::tests::set_mode(&store, 0o600);

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
}

/// Runs `make` in `p` with `seams`, its list `fmt|x`.
fn make_in(p: &Process, seams: &Seams) -> (u8, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let checks = p.dir.path().join("c.txt");
    fs::write(&checks, "fmt|x\n").unwrap();
    let checks = checks.display().to_string();
    let args = make_args(&checks);

    let code = p.with_context(&DEV, |ctx| {
        dispatch(
            args.iter().map(|a| (*a).to_owned()),
            ctx,
            seams,
            &mut out,
            &mut err,
        )
    });

    (code, String::from_utf8(err).unwrap())
}

#[test]
fn make_without_a_started_node_names_the_missing_key() {
    let seams = Seams { executable: &exe };

    let (code, err) = make_in(&Process::new(), &seams);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("device key"), "{err}");
}

#[test]
fn a_failing_executable_read_fails_make() {
    let w = World::new();
    let failing = || Err(io::Error::other("no exe"));
    let seams = Seams {
        executable: &failing,
    };

    let (code, err) = make_in(&w.p, &seams);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("running executable: no exe"), "{err}");
}

#[test]
fn a_bad_command_line_exits_2() {
    let w = World::new();
    let checks = w.checks();
    let bad_commit = with_value(make_args(&checks), "--commit", "xyz");
    let mut with_run = make_args(&checks);
    with_run.extend(["--run", "t"]);
    let bad_script = with_value(make_args(&checks), "--script", "a;b");
    for args in [
        vec![],
        vec!["nope"],
        vec!["plan"],
        vec!["plan", "--checks", &checks, "--extra", "x"],
        vec!["plan", "--checks"],
        vec!["check", "--checks", &checks],
        vec!["make", "--checks", &checks, "--results", &checks],
        bad_commit,
        with_run,
        bad_script,
    ] {
        let (code, _, err) = w.run(&args);
        assert_eq!(code, EXIT_USAGE, "{args:?}: {err}");
        assert!(
            err.contains("usage") || err.contains("parinn result-receipt"),
            "{err}"
        );
    }
}

#[test]
fn files_that_do_not_read_fail_with_their_path_and_line() {
    let w = World::new();
    let missing = w.p.dir.path().join("missing").display().to_string();
    let (code, _, err) = w.run(&[
        "plan",
        "--checks",
        &missing,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(&format!("read {missing}")), "{err}");

    let bad_list = w.file("bad.txt", "a|x\na|y\n");
    let (code, _, err) = w.run(&[
        "plan",
        "--checks",
        &bad_list,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("names a twice"), "{err}");

    let (_, receipt, _) = w.make(&[]);
    let receipt = w.file("r.json", &receipt);
    let bad_keys = w.file("k.txt", "# ok\nnot a key\n");
    let exes = w.file("e.txt", "");
    let (code, _, err) = w.run(&[
        "check",
        &receipt,
        "--checks",
        &w.checks(),
        "--keys",
        &bad_keys,
        "--executables",
        &exes,
        "--commit",
        COMMIT,
        "--tree",
        TREE,
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("k.txt line 2"), "{err}");
}

#[test]
fn a_closed_output_is_a_failure() {
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("closed"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let w = World::new();
    let mut err = Vec::new();
    let checks = w.checks();

    let code = w.p.with_context(&DEV, |ctx| {
        dispatch(
            [
                "plan",
                "--checks",
                &checks,
                "--script",
                SCRIPT,
                "--program",
                PROGRAM,
            ]
            .iter()
            .map(|a| (*a).to_owned()),
            ctx,
            &Seams { executable: &exe },
            &mut Closed,
            &mut err,
        )
    });

    assert_eq!(code, EXIT_FAILURE);
    assert!(String::from_utf8(err).unwrap().contains("write the output"));
}

#[test]
fn every_failure_has_its_message_and_cause() {
    use std::error::Error as _;

    let io_error = || io::Error::other("x");
    for (e, want, has_source) in [
        (Failure::Usage("u".into()), "u", false),
        (
            Failure::Entry {
                path: "p".into(),
                line: 3,
                source: Box::new(io_error()),
            },
            "p line 3: x",
            true,
        ),
        (
            Failure::Key(KeyError::Malformed("k".into())),
            "device key",
            true,
        ),
        (Failure::Make(MakeError::ReviewNotText), "not text", true),
        (
            Failure::Store(StoreError::Corrupt {
                address: None,
                what: "x".into(),
            }),
            "read the record: ",
            true,
        ),
        (
            Failure::Plan(NotPlain {
                what: "--program".into(),
            }),
            "--program holds",
            true,
        ),
        (
            Failure::List(ListError::Duplicate { name: "a".into() }),
            "a twice",
            true,
        ),
        (Failure::Executable(io_error()), "executable", true),
        (Failure::Write(io_error()), "output", true),
    ] {
        assert!(e.to_string().contains(want), "{e}");
        assert_eq!(e.source().is_some(), has_source, "{e}");
    }
}

#[test]
fn the_running_executable_digests_as_the_file_it_is() {
    let digest = own_executable_digest().unwrap();

    let exe = std::env::current_exe().unwrap();
    assert_eq!(digest, Digest::of(&[fs::read(&exe).unwrap().as_slice()]));
    assert!(digest_file(Path::new("/no/such/file")).is_err());
}

#[test]
fn help_for_the_verb_is_the_usage() {
    let (code, _, err) = World::new().run(&[]);

    assert_eq!(code, EXIT_USAGE);
    assert!(err.starts_with("usage: parinn result-receipt"));
}

#[test]
fn the_entry_point_reads_its_own_executable_and_refuses_a_bad_command_line() {
    let w = World::new();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = w.p.with_context(&DEV, |ctx| {
        result_receipt(["sign".to_owned()].into_iter(), ctx, &mut out, &mut err)
    });
    assert_eq!(code, EXIT_USAGE);
    assert!(own_executable_digest().is_ok());
}

#[test]
fn every_failure_says_what_failed_and_keeps_its_cause() {
    use std::error::Error as _;
    let io = || io::Error::other("gone");
    let cases: Vec<(Failure, &str, bool)> = vec![
        (
            Failure::Entry {
                path: PathBuf::from("keys"),
                line: 3,
                source: Box::new(io()),
            },
            "keys line 3: gone",
            true,
        ),
        (
            Failure::Executable(io()),
            "read the running executable: gone",
            true,
        ),
        (Failure::Write(io()), "write the output: gone", true),
        (
            Failure::Read {
                path: PathBuf::from("checks"),
                source: io(),
            },
            "read checks: gone",
            true,
        ),
        (Failure::Home(AdminError::NoHome), "", true),
        (
            Failure::Key(KeyError::Missing {
                entry: "device".to_owned(),
            }),
            "read the device key: ",
            true,
        ),
        (Failure::Usage("no verb".to_owned()), "no verb", false),
    ];
    for (failure, text, has_source) in cases {
        assert!(failure.to_string().starts_with(text), "{failure}");
        assert_eq!(failure.source().is_some(), has_source, "{text}");
    }
}

#[test]
fn reviewer_definitions_are_signed_by_digest_and_checked_against_the_given_file() {
    let w = World::new();
    let definitions = w.file("definitions.txt", "reviewers v1\n");
    let other = w.file("other.txt", "reviewers v2\n");

    let (code, receipt, err) = w.make(&["--reviewer-definitions", &definitions]);
    assert_eq!(code, EXIT_OK, "{err}");
    let body = &json(&receipt)["body"];
    assert_eq!(
        body["reviewer_definitions"],
        Digest::of(&[b"reviewers v1\n"]).to_hex()
    );
    let file = w.file("receipt.json", &receipt);

    assert_eq!(
        w.check(&file, &["--reviewer-definitions", &definitions]).0,
        EXIT_OK
    );
    assert_eq!(
        w.check(&file, &["--reviewer-definitions", &other]).0,
        EXIT_FAILURE
    );
    assert_eq!(w.check(&file, &[]).0, EXIT_FAILURE);
}

#[test]
fn run_dispatches_the_result_receipt_command() {
    let (code, _, err) = Process::new().invoke(&["result-receipt", "nope"], &DEV);

    assert_eq!(code, EXIT_USAGE);
    assert!(err.starts_with("usage: parinn result-receipt"));
}

#[test]
fn a_bound_result_that_answers_an_earlier_receipt_s_input_differently_is_refused() {
    let w = World::matching(Some(TREE), 3);
    let (_, first, _) = w.make(&[]);
    assert_eq!(json(&first)["body"]["results"][0]["tree"], TREE);
    let first = w.file("first.json", &first);
    // Run t fails fmt on the same tree later, its worktree matching
    // before and after the call: a bound failure stands before its
    // earlier bound pass. A call of another run would leave both
    // unbound.
    let checks = w.checks();
    let list = ListOfChecks::parse(LIST.as_bytes()).unwrap();
    let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
    let later = bash(3, &planner.command(&list.checks[0]).unwrap(), true);
    let t = w.p.dir.path().join(".claude/projects/p/t.jsonl");
    let mut lines = fs::read_to_string(t).unwrap();
    lines.extend(later.iter().map(|l| format!("{l}\n")));
    let path = w.p.transcript(&lines);
    let (code, _, err) = w.p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, second, err) = w.make(&["--follows", &first]);
    assert_eq!(code, EXIT_OK, "{err}");
    let fmt = &json(&second)["body"]["results"][0];
    assert_eq!(
        (&fmt["tree"], &fmt["passed"]),
        (&serde_json::json!(TREE), &serde_json::json!(false))
    );
    let second = w.file("second.json", &second);
    let (code, _, err) = w.check(&second, &["--follows", &first]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains(
            "refused: it gives another answer for fmt, which the earlier receipt answered on the same tree"
        ),
        "{err}"
    );
}

#[test]
fn make_names_each_unbound_result_with_why_and_its_command_to_run_again_and_counts_it() {
    let w = World::new();

    let (code, _, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let checks = w.checks();
    let list = ListOfChecks::parse(LIST.as_bytes()).unwrap();
    let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
    let why = worktree_matches::Unbound::NoMatch.detail();
    for (i, name) in ["fmt", "lint"].into_iter().enumerate() {
        let command = planner.command(&list.checks[i]).unwrap();
        let line =
            format!("parinn result-receipt make: unbound {name}: {why}; run it again: {command}\n");
        assert!(err.contains(&line), "{err}");
    }
    assert!(!err.contains("unbound test"), "no run ran test: {err}");
    assert_eq!(
        counted(&w.p, "result_receipt_unbound"),
        [format!("{why} fmt"), format!("{why} lint")],
        "each keyed by its check"
    );
}

#[test]
fn a_tool_call_of_another_run_leaves_every_result_unbound_and_names_that_run() {
    let w = World::bound(TREE);
    let (_, _, err) = w.make(&[]);
    assert!(!err.contains("unbound"), "{err}");
    let lines: String = bash(7, "ls", false)
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = crate::tests::transcript_in(&w.p, "p", "u.jsonl", lines.as_bytes());
    let (code, _, err) =
        w.p.invoke(&["ingest", "--path", &path.display().to_string()], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_fresh_unbound_claims(&json(&receipt)["body"]["results"], &[true, false]);
    let why = "a tool call of another run cannot be ordered against it (run ";
    assert!(err.contains(&format!("unbound fmt: {why}")), "{err}");
    assert!(err.contains(&format!("unbound lint: {why}")), "{err}");
    let detail = worktree_matches::Unbound::AnotherRun {
        run: record::id::WriterId::parse(&"0".repeat(64)).unwrap(),
    }
    .detail();
    assert_eq!(
        counted(&w.p, "result_receipt_unbound"),
        [format!("{detail} fmt"), format!("{detail} lint")]
    );
}
