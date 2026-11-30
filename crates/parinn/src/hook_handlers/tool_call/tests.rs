use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use testkit::TempDir;

use super::*;

/// The list of checks the tests' default branch holds.
pub(crate) const LIST: &str = "# gates\nfmt|cargo fmt\nlint|cargo clippy\n";

/// Runs `git` with `args` in `dir`, isolated to `home` with no system
/// configuration, waiting for it up to a deadline (ENG-03); its output.
#[expect(
    clippy::disallowed_types,
    reason = "a test builds its repository with the real git; the core starts no program"
)]
pub(crate) fn git(home: &Path, dir: &Path, args: &[&str]) -> String {
    let mut command = std::process::Command::new("git");
    testkit::isolate(&mut command, home)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "gc.auto=0"])
        .args([
            "-c",
            "maintenance.auto=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn().unwrap();
    for _ in 0..2_000 {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "git {args:?}");
            let mut out = String::new();
            std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut out).unwrap();
            return out.trim().to_owned();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    panic!("git {args:?} did not finish");
}

/// A home holding a clone at `w/app` whose default branch lists
/// [`LIST`] at `.parinn/checks`, its worktree clean.
pub(crate) struct World {
    pub(crate) dir: TempDir,
}

/// Makes, in the OS user's home `home`, a clone at `w/app` whose default
/// branch lists [`LIST`] at `.parinn/checks`, its worktree clean, and
/// returns where it is.
pub(crate) fn clone_in(home: &Path) -> PathBuf {
    let repo = home.join("w").join("app");
    fs::create_dir_all(repo.join(".parinn")).unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join(".parinn/checks"), LIST).unwrap();
    fs::write(repo.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    git(home, &repo, &["init", "-q"]);
    git(home, &repo, &["add", "-A"]);
    git(home, &repo, &["commit", "-q", "-m", "first"]);
    repo
}

impl World {
    pub(crate) fn new() -> Self {
        let world = Self {
            dir: TempDir::new().unwrap(),
        };
        clone_in(world.home());
        world
    }

    pub(crate) fn home(&self) -> &Path {
        self.dir.path()
    }

    pub(crate) fn repo(&self) -> PathBuf {
        self.home().join("w").join("app")
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        let repo = self.repo();
        fs::create_dir_all(&repo).unwrap();
        git(self.home(), &repo, args)
    }

    /// The OS user's git configuration in this home, with no system
    /// files and no git variable set.
    pub(crate) fn user(&self) -> UserGitConfig {
        UserGitConfig::standard(self.home(), &self.home().join("etc"), &|_| None)
    }

    /// The command `plan` gives for `check` of `list`, as the tests'
    /// planner names it.
    pub(crate) fn command(list: &str, check: &str, os_user: Option<&str>) -> String {
        let list = ListOfChecks::parse(list.as_bytes()).unwrap();
        let check = list.checks.iter().find(|c| c.name == check).unwrap();
        Planner::new(
            "scripts/check.sh",
            ".parinn/checks",
            "scripts/gate.sh",
            os_user,
        )
        .unwrap()
        .command(check)
        .unwrap()
    }
}

/// A tool call's hook input of `command` on `hook`, in the background
/// when `background`.
fn input(command: &str, background: bool) -> HookInput {
    HookInput {
        session_id: Some("s1".into()),
        tool_name: Some("Bash".into()),
        tool_use_id: Some("toolu_1".into()),
        command: Some(command.into()),
        run_in_background: Some(background),
        ..HookInput::default()
    }
}

fn never() -> bool {
    false
}

/// Decides the call `input` names with the world's worktree at `cwd`.
fn decided(world: &World, input: &HookInput, cwd: Option<&Path>) -> Decided {
    let user = world.user();
    let call = Call::planned(Hook::PreToolUse, input).unwrap();
    decide(
        &call,
        &Reading {
            worktree: cwd,
            ceiling: Some(world.home()),
            git_config: Some(&user),
            deadline: &never,
        },
    )
}

/// The worktree match `decided` recorded, and why it is unknown.
fn recorded(decided: Decided) -> (WorktreeMatch, Option<String>) {
    match decided {
        Decided::Match(m, why) => (m, why.map(|w| w.detail().to_owned())),
        other => panic!("{other:?}"),
    }
}

/// Why `decided` recorded an `unknown` with no commit or tree read.
fn undecided(decided: Decided) -> String {
    let (m, why) = recorded(decided);
    assert_eq!(
        (m.state, m.commit_id, m.tree_id),
        (WorktreeMatchState::Unknown, None, None)
    );
    why.unwrap()
}

#[test]
fn only_a_bash_call_on_a_planned_checks_grammar_is_a_call_to_decide() {
    let command = World::command(LIST, "fmt", None);
    let call = input(&command, false);
    let found = Call::planned(Hook::PreToolUse, &call).unwrap();
    assert_eq!(
        (
            found.harness_session,
            found.tool_use_id,
            found.side,
            found.background
        ),
        ("s1", "toolu_1", Side::Before, false)
    );
    assert_eq!(found.planned.name, "fmt");
    assert_eq!(
        Call::planned(Hook::PostToolUse, &input(&command, true)).map(|c| (c.side, c.background)),
        Some((Side::After, true))
    );
    let mut not_bash = call.clone();
    not_bash.tool_name = Some("Write".into());
    let mut no_session = call.clone();
    no_session.session_id = None;
    let mut no_id = call.clone();
    no_id.tool_use_id = None;
    let mut no_command = call.clone();
    no_command.command = None;
    for (hook, input) in [
        (Hook::SessionStart, &call),
        (Hook::PreToolUse, &not_bash),
        (Hook::PreToolUse, &no_session),
        (Hook::PreToolUse, &no_id),
        (Hook::PreToolUse, &no_command),
        (Hook::PreToolUse, &input("cargo fmt", false)),
        (Hook::PreToolUse, &input(&format!("{command};true"), false)),
    ] {
        assert_eq!(Call::planned(hook, input), None, "{input:?}");
    }
}

#[test]
fn a_calls_debug_shows_no_command() {
    let command = World::command(LIST, "fmt", None);
    let call = input(&command, false);

    let shown = format!("{:?}", Call::planned(Hook::PreToolUse, &call).unwrap());

    assert_eq!(
        shown,
        r#"Call { harness_session: "s1", tool_use_id: "toolu_1", side: Before, background: false, .. }"#
    );
}

#[test]
fn a_planned_checks_call_on_a_clean_worktree_matches_its_commit_and_tree() {
    let world = World::new();
    let commit = world.git(&["rev-parse", "HEAD"]);
    let tree = world.git(&["rev-parse", "HEAD^{tree}"]);
    for check in ["fmt", "lint"] {
        let call = input(&World::command(LIST, check, None), false);

        let (m, why) = recorded(decided(&world, &call, Some(&world.repo())));

        assert_eq!(
            m,
            WorktreeMatch {
                tool_use_id: "toolu_1".into(),
                side: Side::Before,
                commit_id: Some(commit.clone()),
                tree_id: Some(tree.clone()),
                state: WorktreeMatchState::Matches,
            }
        );
        assert_eq!(why, None);
    }
    let call = input(&World::command(LIST, "fmt", Some("checker")), false);
    let below = world.repo().join("src");
    let (m, _) = recorded(decided(&world, &call, Some(&below)));
    assert_eq!(
        m.state,
        WorktreeMatchState::Matches,
        "from below the top level"
    );
}

#[test]
fn a_changed_or_untracked_file_makes_the_worktree_differ() {
    let commit_and_tree = |world: &World| {
        (
            Some(world.git(&["rev-parse", "HEAD"])),
            Some(world.git(&["rev-parse", "HEAD^{tree}"])),
        )
    };
    let changed = World::new();
    fs::write(changed.repo().join("src/lib.rs"), "pub fn g() {}\n").unwrap();
    let untracked = World::new();
    fs::write(untracked.repo().join("src/new.rs"), "x").unwrap();
    for world in [changed, untracked] {
        let call = input(&World::command(LIST, "fmt", None), false);

        let (m, why) = recorded(decided(&world, &call, Some(&world.repo())));

        assert_eq!((m.state, why), (WorktreeMatchState::Differs, None));
        assert_eq!((m.commit_id, m.tree_id), commit_and_tree(&world));
    }
}

#[test]
fn a_command_plan_does_not_give_for_the_default_branchs_list_records_nothing() {
    let world = World::new();
    let other = "fmt|cargo fmt --all\nlint|cargo clippy\n";
    // The list changed in the worktree alone is not the branch's.
    fs::write(world.repo().join(".parinn/checks"), other).unwrap();
    let digest = PlannedCheck::from_command(&World::command(LIST, "fmt", None))
        .unwrap()
        .entry_digest
        .to_owned();
    let fmt = World::command(LIST, "fmt", None);
    let commands = [
        World::command(other, "fmt", None),
        World::command("test|cargo test\n", "test", None),
        fmt.replace("scripts/check.sh", "scripts/forged.sh")
            .replace(&digest, &"0".repeat(64)),
        fmt.replace(" fmt", " lint"),
    ];
    for command in commands {
        let call = input(&command, false);

        let found = decided(&world, &call, Some(&world.repo()));

        assert!(
            matches!(found, Decided::NotPlanned { refused: false }),
            "{command}: {found:?}"
        );
    }
}

#[test]
fn a_list_path_that_leaves_the_repository_is_refused() {
    let world = World::new();
    let fmt = World::command(LIST, "fmt", None);
    for path in [
        "/etc/passwd",
        "../app/.parinn/checks",
        ".parinn/../.parinn/checks",
        "./.parinn/checks",
        ".parinn//checks",
    ] {
        let call = input(&fmt.replace(".parinn/checks", path), false);

        let found = decided(&world, &call, Some(&world.repo()));

        assert!(
            matches!(found, Decided::NotPlanned { refused: true }),
            "{path}: {found:?}"
        );
    }
}

#[test]
fn a_list_the_default_branch_does_not_hold_leaves_the_call_unknown() {
    let world = World::new();
    let other = World::command(LIST, "fmt", None).replace(".parinn/checks", ".parinn/other");
    let empty = World::new();
    empty.git(&["checkout", "-q", "--orphan", "unborn"]);
    for (world, command) in [(&world, other), (&empty, World::command(LIST, "fmt", None))] {
        let call = input(&command, false);

        let why = undecided(decided(world, &call, Some(&world.repo())));

        assert_eq!(
            why, "worktree match unknown: the default branch holds no list of checks at its path",
            "{command}"
        );
    }
}

#[test]
fn a_list_that_does_not_parse_on_the_default_branch_leaves_the_call_unknown() {
    let world = World::new();
    fs::write(world.repo().join(".parinn/checks"), "fmt|a\nfmt|b\n").unwrap();
    world.git(&["commit", "-q", "-am", "twice"]);
    let call = input(&World::command(LIST, "fmt", None), false);

    let why = undecided(decided(&world, &call, Some(&world.repo())));

    assert_eq!(
        why,
        "worktree match unknown: the default branch's list of checks does not parse"
    );
}

#[test]
fn a_planned_checks_call_in_the_background_is_unknown() {
    let world = World::new();
    let call = input(&World::command(LIST, "fmt", None), true);

    let (m, why) = recorded(decided(&world, &call, Some(&world.repo())));

    assert_eq!(
        (m.commit_id, m.tree_id, m.state),
        (None, None, WorktreeMatchState::Unknown)
    );
    assert_eq!(
        why.as_deref(),
        Some("worktree match unknown: the call runs in the background")
    );
}

#[test]
fn a_worktree_that_cannot_be_found_is_unknown() {
    let world = World::new();
    let call = input(&World::command(LIST, "fmt", None), false);
    let outside = world.home().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    for (cwd, detail) in [
        (
            None,
            "worktree match unknown: no SessionStart hook observation an MCP server took names the worktree",
        ),
        (
            Some(world.home().join("gone")),
            "worktree match unknown: the worktree could not be resolved",
        ),
        (
            Some(outside),
            "worktree match unknown: the worktree is in no git repository",
        ),
    ] {
        let why = undecided(decided(&world, &call, cwd.as_deref()));

        assert_eq!(why, detail, "{cwd:?}");
    }
}

#[test]
fn a_clone_or_configuration_it_does_not_follow_is_unknown_never_matches() {
    let world = World::new();
    let command = World::command(LIST, "fmt", None);
    let tool_input = input(&command, false);
    let call = Call::planned(Hook::PreToolUse, &tool_input).unwrap();
    let repo = world.repo();
    let set: &dyn Fn(&str) -> Option<OsString> =
        &|name| (name == "GIT_CONFIG_COUNT").then(|| "1".into());
    let configured = UserGitConfig::standard(world.home(), &world.home().join("etc"), set);
    let decide_with = |user: Option<&UserGitConfig>, deadline: &dyn Deadline| {
        decide(
            &call,
            &Reading {
                worktree: Some(&repo),
                ceiling: Some(world.home()),
                git_config: user,
                deadline,
            },
        )
    };
    let read = |user: Option<&UserGitConfig>, deadline: &dyn Deadline| {
        recorded(decide_with(user, deadline))
    };

    let (m, why) = read(None, &never);
    assert_eq!((m.state, m.commit_id), (WorktreeMatchState::Unknown, None));
    assert_eq!(
        why.as_deref(),
        Some("worktree match unknown: the OS user's git configuration is not known")
    );
    let (m, why) = read(Some(&configured), &never);
    assert_eq!(m.state, WorktreeMatchState::Unknown);
    assert!(m.commit_id.is_some(), "the commit is read before the walk");
    assert_eq!(
        why.as_deref(),
        Some("worktree match unknown: a layout or setting it does not follow")
    );
    assert_eq!(
        undecided(decide_with(Some(&world.user()), &|| true)),
        "worktree match unknown: the hook budget passed reading the list of checks"
    );
}

#[test]
fn a_default_branch_that_cannot_be_read_leaves_the_call_unknown() {
    let world = World::new();
    let call = input(&World::command(LIST, "fmt", None), false);
    fs::write(world.repo().join(".git/HEAD"), "not a reference\n").unwrap();

    let why = undecided(decided(&world, &call, Some(&world.repo())));

    assert_eq!(
        why,
        "worktree match unknown: the default branch's list of checks could not be read"
    );
}

#[cfg(unix)]
#[test]
fn a_git_directory_that_is_a_symbolic_link_is_unknown() {
    let world = World::new();
    let call = input(&World::command(LIST, "fmt", None), false);
    let repo = world.repo();
    fs::rename(repo.join(".git"), world.home().join("real.git")).unwrap();
    std::os::unix::fs::symlink(world.home().join("real.git"), repo.join(".git")).unwrap();

    let why = undecided(decided(&world, &call, Some(&repo)));

    assert_eq!(
        why,
        "worktree match unknown: the worktree's repository could not be located"
    );
}

/// Asserts each of `cases` is audited under `worktree_match_unknown`
/// as its kind, with the fixed text `worktree match <detail>`.
fn audited_so(cases: impl IntoIterator<Item = (Unknown, Kind, &'static str)>) {
    for (why, kind, detail) in cases {
        let expected = format!("worktree match {detail}");

        assert_eq!(
            why.occurrence("hook PreToolUse"),
            Occurrence::Degraded {
                kind,
                counter: Counter::WorktreeMatchUnknown,
                operation: "hook PreToolUse",
                detail: why.detail(),
            }
        );
        assert_eq!(why.detail(), expected);
    }
}

fn io() -> repository::Error {
    repository::Error::Io {
        context: "x",
        source: std::io::Error::other("x"),
    }
}

#[test]
fn each_reason_the_worktree_or_its_list_is_unknown_is_audited_with_fixed_text() {
    use repository::Error;
    audited_so([
        (
            Unknown::NoSessionBinding,
            Kind::Failed,
            "unknown: no SessionStart hook observation an MCP server took names the worktree",
        ),
        (
            Unknown::Unresolved,
            Kind::Failed,
            "unknown: the worktree could not be resolved",
        ),
        (
            Unknown::NoRepository,
            Kind::Failed,
            "unknown: the worktree is in no git repository",
        ),
        (
            Unknown::Unlocated,
            Kind::Failed,
            "unknown: the worktree's repository could not be located",
        ),
        (
            Unknown::ListUnread(Error::Deadline),
            Kind::TimedOut,
            "unknown: the hook budget passed reading the list of checks",
        ),
        (
            Unknown::ListUnread(io()),
            Kind::Failed,
            "unknown: the default branch's list of checks could not be read",
        ),
        (
            Unknown::NoList,
            Kind::Failed,
            "unknown: the default branch holds no list of checks at its path",
        ),
        (
            Unknown::ListUnparsed,
            Kind::Failed,
            "unknown: the default branch's list of checks does not parse",
        ),
    ]);
}

#[test]
fn each_reason_for_unknown_is_audited_under_its_counter_with_fixed_text() {
    use repository::Error;
    let missing = Error::Missing(repository::CommitId::parse(&"1".repeat(40)).unwrap());
    audited_so([
        (
            Unknown::Background,
            Kind::Dropped,
            "unknown: the call runs in the background",
        ),
        (
            Unknown::NoUserGitConfig,
            Kind::Failed,
            "unknown: the OS user's git configuration is not known",
        ),
        (
            Unknown::Repository(Error::Deadline),
            Kind::TimedOut,
            "unknown: the hook budget passed",
        ),
        (
            Unknown::Repository(io()),
            Kind::Failed,
            "unknown: a file could not be read",
        ),
        (
            Unknown::Repository(Error::Corrupt("x")),
            Kind::Failed,
            "unknown: the clone is corrupt or incomplete",
        ),
        (
            Unknown::Repository(missing),
            Kind::Failed,
            "unknown: the clone is corrupt or incomplete",
        ),
        (
            Unknown::Repository(Error::UnsupportedObjectFormat),
            Kind::Failed,
            "unknown: a layout or setting it does not follow",
        ),
        (
            Unknown::Repository(Error::TooLarge("x")),
            Kind::Failed,
            "unknown: a bound passed",
        ),
        (
            Unknown::Repository(Error::Changed),
            Kind::Failed,
            "unknown: a file changed while it was read",
        ),
    ]);
}

#[test]
fn a_list_path_inside_the_repository_is_relative_with_plain_parts() {
    for path in [".parinn/checks", "checks", "a/b/c.txt", "a..b/c"] {
        assert!(inside(path), "{path}");
    }
    for path in ["", "/a", "a/", "a//b", ".", "..", "a/./b", "a/../b", "../a"] {
        assert!(!inside(path), "{path:?}");
    }
}
