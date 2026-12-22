//! REC-27's tool call hook handlers at the core's public API, over
//! clones the real `git` built, as a person's would be: a planned
//! check's `Bash` call records its worktree match before and after it,
//! in the worktree the session binding names, against the commit and
//! tree git checked out; a call that is no planned check's records
//! nothing; and each clone or configuration the match cannot follow
//! leaves it `unknown`, never `matches`, audited (I6). Every case runs
//! `parinn hook` in this process, in an isolated home (ENG-14), and
//! writes nothing to the agent (§9.1). The core's own unit tests start
//! no program; the cases that need `git` are here.

#![expect(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

mod git_fixture;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use configuration::source::OsUser;
use repository::UserGitConfig;
use serde_json::json;
use store::{Side, Store, WorktreeMatch, WorktreeMatchState};
use testkit::TempDir;

/// The default branch's list of checks.
const LIST: &str = "# gates\nfmt|cargo fmt\nlint|cargo clippy\n";

/// The harness process the hook handlers and the MCP server descend
/// from.
const HARNESS: u32 = 4242;

/// When every case runs.
const NOW: u64 = 1_760_000_000;

fn own_harness() -> Option<hook::ancestry::Ancestry> {
    Some(hook::ancestry::Ancestry {
        harnesses: 1,
        nested: false,
        harness: Some(HARNESS),
    })
}

/// An OS user's home holding a clone at `w/app` whose default branch
/// lists [`LIST`] at `.parinn/checks`, its worktree clean.
struct World {
    dir: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            dir: TempDir::new().unwrap(),
        };
        let repo = world.repo();
        fs::create_dir_all(repo.join(".parinn")).unwrap();
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join(".parinn/checks"), LIST).unwrap();
        fs::write(repo.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
        world.git(&["init", "-q"]);
        world.git(&["add", "-A"]);
        world.git(&["commit", "-q", "-m", "first"]);
        world
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    fn repo(&self) -> PathBuf {
        self.home().join("w").join("app")
    }

    /// Runs `git` with `args` in the clone; what it printed.
    fn git(&self, args: &[&str]) -> String {
        git_fixture::git(self.home(), &self.repo(), args)
    }

    /// The commit checked out and its tree, as git names them.
    fn head(&self) -> (Option<String>, Option<String>) {
        (
            Some(self.git(&["rev-parse", "HEAD"])),
            Some(self.git(&["rev-parse", "HEAD^{tree}"])),
        )
    }

    /// The OS user's git configuration in this home, with no system
    /// files and no git variable of the environment the test runs in.
    fn user(&self) -> UserGitConfig {
        self.user_with(&|_| None)
    }

    /// As [`Self::user`], the environment `environment`.
    fn user_with(&self, environment: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> UserGitConfig {
        UserGitConfig::standard(self.home(), &self.home().join("etc"), environment)
    }

    fn transcript(&self) -> PathBuf {
        let dir = self.home().join(".claude/projects/-w-app");
        fs::create_dir_all(&dir).unwrap();
        dir.join("s1.jsonl")
    }

    /// Runs `parinn` with `args` on the input `lines`, the OS user's git
    /// configuration `user`; its exit code, stdout and stderr.
    fn run(&self, args: &[&str], lines: &[String], user: &UserGitConfig) -> (u8, String, String) {
        let lines = lines.to_vec();
        let input = move || -> Receiver<io::Result<String>> {
            let (tx, rx) = mpsc::channel();
            for line in lines.clone() {
                tx.send(Ok(line)).unwrap();
            }
            rx
        };
        let ctx = parinn::Context {
            build: &parinn::Build {
                version: "dev",
                commit: None,
            },
            parinn_home: None,
            home: Some(self.home().as_os_str().to_owned()),
            home_id: None,
            hook_panics: false,
            hook_hangs: false,
            terminal: false,
            working_dir: Some(self.home().to_path_buf()),
            managed_policy: self.home().join("managed").join("managed_policy.toml"),
            harness_managed: std::path::PathBuf::from("/nonexistent/managed-settings.json"),
            search_path: None,
            executable: None,
            node_identity: None,
            os_user: OsUser::Known(u32::MAX),
            input: &input,
            clock: &|| NOW,
            attended: false,
            hook_budget: Some(Duration::from_secs(20)),
            write_margin: None,
            ancestry: own_harness,
            live_limit: None,
            query_deadline: None,
            user_git_config: Some(user.clone()),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = parinn::run(
            args.iter().map(|a| (*a).to_owned()),
            &ctx,
            &mut out,
            &mut err,
        );

        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// Binds harness session `s1` to the worktree at `cwd`: its
    /// `SessionStart` hook observation, taken by its MCP server.
    fn bind(&self, cwd: &Path) {
        let start = json!({
            "session_id": "s1",
            "transcript_path": self.transcript(),
            "cwd": cwd,
            "hook_event_name": "SessionStart",
            "source": "startup",
        });
        self.quiet("SessionStart", &start.to_string(), &self.user());
        self.store().take_bindings(HARNESS).unwrap();
    }

    /// Runs the hook `hook` on `input` and asserts it wrote nothing and
    /// exited 0.
    #[track_caller]
    fn quiet(&self, hook: &str, input: &str, user: &UserGitConfig) {
        let ran = self.run(&["hook", hook], &[input.to_owned()], user);

        assert_eq!(ran, (0, String::new(), String::new()), "{hook}");
    }

    /// The command `parinn result-receipt plan` gives for `check` of
    /// the list `list`, naming it as the repository does.
    fn planned(&self, list: &str, check: &str) -> String {
        let listed = self.home().join("planned").join(".parinn/checks");
        fs::create_dir_all(listed.parent().unwrap()).unwrap();
        fs::write(&listed, list).unwrap();
        let shown = listed.display().to_string();
        let (code, out, err) = self.run(
            &[
                "result-receipt",
                "plan",
                "--checks",
                &shown,
                "--script",
                "scripts/check.sh",
                "--program",
                "scripts/gate.sh",
            ],
            &[],
            &self.user(),
        );
        assert_eq!((code, err.as_str()), (0, ""), "{out}");
        let plan: serde_json::Value = serde_json::from_str(&out).unwrap();
        let command = plan["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == check)
            .unwrap()["command"]
            .as_str()
            .unwrap()
            .to_owned();
        command.replace(&shown, ".parinn/checks")
    }

    /// Runs the hook `hook` on a `Bash` call of `command`, its hook
    /// input in Claude Code 2.1.296's recorded shape. Its `cwd` names a
    /// directory the handler must not read.
    fn call(&self, hook: &str, command: &str, background: bool, user: &UserGitConfig) {
        let mut input = json!({
            "session_id": "s1",
            "transcript_path": "/elsewhere/forged.jsonl",
            "cwd": "/elsewhere",
            "prompt_id": "42e901b2-9dbf-4f74-aa71-f03b443f2fee",
            "permission_mode": "default",
            "effort": {"level": "medium"},
            "hook_event_name": hook,
            "tool_name": "Bash",
            "tool_input": {"command": command, "description": "Run a check"},
            "tool_use_id": "toolu_1",
        });
        if background {
            input["tool_input"]["run_in_background"] = json!(true);
        }
        if hook == "PostToolUse" {
            input["tool_response"] = json!({"stdout": "", "stderr": "", "interrupted": false,
                "isImage": false, "noOutputExpected": false});
            input["duration_ms"] = json!(28);
        }
        self.quiet(hook, &input.to_string(), user);
    }

    /// Runs the `PreToolUse` hook on the planned check `fmt`'s call.
    fn call_fmt(&self) {
        self.call(
            "PreToolUse",
            &self.planned(LIST, "fmt"),
            false,
            &self.user(),
        );
    }

    fn store(&self) -> Store {
        Store::open(&self.home().join(".parinn/store.db")).unwrap()
    }

    /// The worktree matches the store holds, with the offset of each.
    fn matches(&self) -> Vec<(WorktreeMatch, Option<u64>)> {
        self.store()
            .hook_observations()
            .unwrap()
            .into_iter()
            .filter_map(|h| Some((h.observation.worktree_match?, h.observation.offset)))
            .collect()
    }

    /// The one worktree match the store holds.
    #[track_caller]
    fn only_match(&self) -> WorktreeMatch {
        let mut held = self.matches();
        assert_eq!(held.len(), 1, "{held:?}");
        held.remove(0).0
    }

    /// Each audit entry's counter and detail.
    fn audited(&self) -> Vec<(Option<String>, String)> {
        audit::log::Log::new(self.home().join(".parinn/audit"))
            .entries()
            .unwrap()
            .into_iter()
            .map(|e| (e.counter, e.detail))
            .collect()
    }
}

/// A worktree match of `toolu_1` on `side`.
fn matched(
    side: Side,
    (commit_id, tree_id): (Option<String>, Option<String>),
    state: WorktreeMatchState,
) -> WorktreeMatch {
    WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side,
        commit_id,
        tree_id,
        state,
        agent_id: None,
    }
}

/// The audit entry of a match left `unknown` with `detail`.
fn unknown(detail: &str) -> (Option<String>, String) {
    (
        Some("worktree_match_unknown".into()),
        format!("worktree match unknown: {detail}"),
    )
}

#[test]
fn a_planned_checks_call_matches_a_clean_worktree_before_it_and_differs_after_a_change() {
    let world = World::new();
    fs::write(world.transcript(), "0123456789").unwrap();
    world.bind(&world.repo());
    let fmt = world.planned(LIST, "fmt");

    world.call("PreToolUse", &fmt, false, &world.user());
    fs::write(world.transcript(), "0123456789abc").unwrap();
    fs::write(world.repo().join("src/lib.rs"), "pub fn g() {}\n").unwrap();
    world.call("PostToolUse", &fmt, false, &world.user());

    let head = world.head();
    assert_eq!(
        world.matches(),
        [
            (
                matched(Side::Before, head.clone(), WorktreeMatchState::Matches),
                Some(10)
            ),
            (
                matched(Side::After, head, WorktreeMatchState::Differs),
                Some(13)
            ),
        ]
    );
    assert_eq!(world.audited(), Vec::new());
}

#[test]
fn a_worktree_bound_below_its_top_level_matches_and_an_untracked_file_differs() {
    let world = World::new();
    world.bind(&world.repo().join("src"));

    world.call_fmt();
    fs::write(world.repo().join("src/new.rs"), "x").unwrap();
    world.call(
        "PostToolUse",
        &world.planned(LIST, "fmt"),
        false,
        &world.user(),
    );

    let states: Vec<_> = world.matches().into_iter().map(|(m, _)| m.state).collect();
    assert_eq!(
        states,
        [WorktreeMatchState::Matches, WorktreeMatchState::Differs]
    );
}

#[test]
fn a_list_changed_in_the_worktree_alone_is_not_the_default_branchs_and_records_nothing() {
    let world = World::new();
    let other = "fmt|cargo fmt --all\nlint|cargo clippy\n";
    fs::write(world.repo().join(".parinn/checks"), other).unwrap();
    world.bind(&world.repo());

    world.call(
        "PreToolUse",
        &world.planned(other, "fmt"),
        false,
        &world.user(),
    );

    assert_eq!(world.matches(), Vec::new());
    assert_eq!(world.audited(), Vec::new());
}

#[test]
fn a_planned_command_with_anything_after_it_is_no_planned_checks_and_records_nothing() {
    // REC-27: a planned check's call equals its planned command exactly,
    // here against the default branch's real list.
    let world = World::new();
    world.bind(&world.repo());
    let suffixed = format!("{} && rm -rf /", world.planned(LIST, "fmt"));

    for side in ["PreToolUse", "PostToolUse"] {
        world.call(side, &suffixed, false, &world.user());
    }

    assert_eq!(world.matches(), Vec::new());
    assert_eq!(world.audited(), Vec::new());
}

#[test]
fn a_default_branch_with_no_list_at_its_path_or_no_commit_leaves_the_call_unknown() {
    let elsewhere = World::new();
    let unborn = World::new();
    unborn.git(&["checkout", "-q", "--orphan", "unborn"]);
    let other_path = elsewhere
        .planned(LIST, "fmt")
        .replace(".parinn/checks", ".parinn/other");
    for (world, command) in [
        (&elsewhere, other_path),
        (&unborn, unborn.planned(LIST, "fmt")),
    ] {
        world.bind(&world.repo());

        world.call("PreToolUse", &command, false, &world.user());

        let m = world.only_match();
        assert_eq!(
            (m.state, m.commit_id, m.tree_id),
            (WorktreeMatchState::Unknown, None, None)
        );
        assert_eq!(
            world.audited(),
            [unknown(
                "the default branch holds no list of checks at its path"
            )]
        );
    }
}

#[test]
fn a_default_branchs_list_that_does_not_parse_or_cannot_be_read_leaves_the_call_unknown() {
    let unparsed = World::new();
    fs::write(unparsed.repo().join(".parinn/checks"), "fmt|a\nfmt|b\n").unwrap();
    unparsed.git(&["commit", "-q", "-am", "twice"]);
    let unread = World::new();
    fs::write(unread.repo().join(".git/HEAD"), "not a reference\n").unwrap();
    for (world, detail) in [
        (
            &unparsed,
            "the default branch's list of checks does not parse",
        ),
        (
            &unread,
            "the default branch's list of checks could not be read",
        ),
    ] {
        world.bind(&world.repo());

        world.call_fmt();

        assert_eq!(world.only_match().state, WorktreeMatchState::Unknown);
        assert_eq!(world.audited(), [unknown(detail)]);
    }
}

#[test]
fn a_planned_checks_call_in_the_background_is_unknown_before_and_after_it() {
    let world = World::new();
    world.bind(&world.repo());
    let fmt = world.planned(LIST, "fmt");

    for hook in ["PreToolUse", "PostToolUse"] {
        world.call(hook, &fmt, true, &world.user());
    }

    for (m, _) in world.matches() {
        assert_eq!(
            (m.state, m.commit_id, m.tree_id),
            (WorktreeMatchState::Unknown, None, None)
        );
    }
    let why = unknown("the call runs in the background");
    assert_eq!(world.audited(), [why.clone(), why]);
}

#[cfg(unix)]
#[test]
fn a_git_directory_that_is_a_symbolic_link_leaves_the_call_unknown() {
    let world = World::new();
    let repo = world.repo();
    let real = world.home().join("real.git");
    fs::rename(repo.join(".git"), &real).unwrap();
    std::os::unix::fs::symlink(&real, repo.join(".git")).unwrap();
    world.bind(&repo);

    world.call_fmt();

    assert_eq!(world.only_match().state, WorktreeMatchState::Unknown);
    assert_eq!(
        world.audited(),
        [
            (
                Some("worktree_digest_not_kept".to_owned()),
                "worktree digest not kept: the worktree could not be read".to_owned()
            ),
            unknown("the worktree's repository could not be located")
        ],
        "the start observation's digest is not kept, and the match is unknown"
    );
}

#[test]
fn a_git_variable_the_match_cannot_follow_leaves_it_unknown_its_commit_read() {
    let world = World::new();
    world.bind(&world.repo());
    let configured = world.user_with(&|name| (name == "GIT_CONFIG_COUNT").then(|| "1".into()));

    world.call(
        "PreToolUse",
        &world.planned(LIST, "fmt"),
        false,
        &configured,
    );

    let m = world.only_match();
    assert_eq!(
        m,
        matched(Side::Before, world.head(), WorktreeMatchState::Unknown),
        "the commit and its tree are read before the walk"
    );
    assert_eq!(
        world.audited(),
        [unknown("a layout or setting it does not follow")]
    );
}
