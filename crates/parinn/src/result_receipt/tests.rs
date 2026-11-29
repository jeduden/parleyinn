use std::fs;

use serde_json::Value;

use super::*;
use crate::tests::{DEV, Process};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";
const SCRIPT: &str = "scripts/check.sh";
const RUN: &str = "scripts/ci-gate.sh";

fn exe() -> io::Result<Digest> {
    Ok(Digest::of(&[b"parinn"]))
}

/// A process whose node has started, a directory of files beside it.
struct World {
    p: Process,
}

impl World {
    fn new() -> Self {
        let p = Process::new();
        let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
        assert_eq!(code, EXIT_OK, "{err}");
        Self { p }
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.p.dir.path().join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    fn run(&self, args: &[&str]) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = self.p.with_context(&DEV, |ctx| {
            dispatch(
                args.iter().map(|a| (*a).to_owned()),
                ctx,
                &exe,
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
        self.file("checks.txt", "# gates\nfmt|cargo fmt\nlint|cargo clippy\n")
    }

    fn make(&self, extra: &[&str]) -> (u8, String, String) {
        let checks = self.checks();
        let results = self.file("results.txt", "fmt 0\nlint 0\n");
        let mut args = vec![
            "make",
            "--checks",
            &checks,
            "--commit",
            COMMIT,
            "--tree",
            TREE,
            "--results",
            &results,
        ];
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

fn json(out: &str) -> Value {
    serde_json::from_str(out).unwrap()
}

#[test]
fn plan_prints_each_check_with_its_planned_command_and_changes_nothing() {
    let w = World::new();
    let checks = w.checks();

    let (code, out, err) = w.run(&[
        "plan", "--checks", &checks, "--script", SCRIPT, "--run", RUN,
    ]);

    assert_eq!(code, EXIT_OK, "{err}");
    let plan = json(&out);
    assert_eq!(plan["checks"].as_array().unwrap().len(), 2);
    assert_eq!(plan["checks"][1]["name"], "lint");
    let command = plan["checks"][1]["command"].as_str().unwrap();
    assert!(
        command.starts_with(&format!("{SCRIPT} --checks {checks} --entry ")),
        "{command}"
    );
    assert!(
        command.ends_with(&format!(" --run {RUN} lint")),
        "{command}"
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
        "--run",
        "make test",
    ]);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("--run holds white space"), "{err}");

    let odd = w.file("odd.txt", "a;b|x\n");
    let (code, _, err) = w.run(&["plan", "--checks", &odd, "--script", SCRIPT, "--run", RUN]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("check \"a;b\" holds white space"), "{err}");
}

#[test]
fn make_signs_and_check_accepts_with_every_check_a_gap() {
    let w = World::new();
    let (code, receipt, err) = w.make(&[]);
    assert_eq!(code, EXIT_OK, "{err}");
    let body = &json(&receipt)["body"];
    assert_eq!(body["results"][0]["evidence_class"], "claim");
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
fn a_changed_receipt_is_refused_with_exit_1() {
    let w = World::new();
    let (_, receipt, _) = w.make(&[]);
    let file = w.file(
        "r.json",
        &receipt.replace("\"exit_status\":0", "\"exit_status\":1"),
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
fn a_result_for_a_check_not_listed_fails_make() {
    let w = World::new();
    let results = w.file("r.txt", "other 0\n");

    let (code, out, err) = w.run(&[
        "make",
        "--checks",
        &w.checks(),
        "--commit",
        COMMIT,
        "--tree",
        TREE,
        "--results",
        &results,
    ]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(out.is_empty());
    assert!(err.contains("result other is not a check"), "{err}");
}

#[test]
fn make_without_a_started_node_names_the_missing_key() {
    let p = Process::new();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let dir = p.dir.path();
    let checks = dir.join("c.txt");
    let results = dir.join("r.txt");
    fs::write(&checks, "fmt|x\n").unwrap();
    fs::write(&results, "fmt 0\n").unwrap();
    let args = [
        "make",
        "--checks",
        checks.to_str().unwrap(),
        "--commit",
        COMMIT,
        "--tree",
        TREE,
        "--results",
        results.to_str().unwrap(),
    ];

    let code = p.with_context(&DEV, |ctx| {
        dispatch(
            args.iter().map(|a| (*a).to_owned()),
            ctx,
            &exe,
            &mut out,
            &mut err,
        )
    });

    assert_eq!(code, EXIT_FAILURE);
    assert!(String::from_utf8(err).unwrap().contains("device key"));
}

#[test]
fn a_failing_executable_read_fails_make() {
    let w = World::new();
    let results = w.file("r.txt", "fmt 0\n");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let failing = || Err(io::Error::other("no exe"));
    let args = [
        "make",
        "--checks",
        &w.checks(),
        "--commit",
        COMMIT,
        "--tree",
        TREE,
        "--results",
        &results,
    ];

    let code = w.p.with_context(&DEV, |ctx| {
        dispatch(
            args.iter().map(|a| (*a).to_owned()),
            ctx,
            &failing,
            &mut out,
            &mut err,
        )
    });

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        String::from_utf8(err)
            .unwrap()
            .contains("running executable: no exe")
    );
}

#[test]
fn a_bad_command_line_exits_2() {
    let w = World::new();
    let checks = w.checks();
    for args in [
        vec![],
        vec!["nope"],
        vec!["plan"],
        vec!["plan", "--checks", &checks, "--extra", "x"],
        vec!["plan", "--checks"],
        vec!["check", "--checks", &checks],
        vec![
            "make",
            "--checks",
            &checks,
            "--commit",
            "xyz",
            "--tree",
            TREE,
            "--results",
            &checks,
        ],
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
        "plan", "--checks", &missing, "--script", SCRIPT, "--run", RUN,
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(&format!("read {missing}")), "{err}");

    let bad_list = w.file("bad.txt", "a|x\na|y\n");
    let (code, _, err) = w.run(&[
        "plan", "--checks", &bad_list, "--script", SCRIPT, "--run", RUN,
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
                "plan", "--checks", &checks, "--script", SCRIPT, "--run", RUN,
            ]
            .iter()
            .map(|a| (*a).to_owned()),
            ctx,
            &exe,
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
            Failure::Plan(NotPlain {
                what: "--run".into(),
            }),
            "--run holds",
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
