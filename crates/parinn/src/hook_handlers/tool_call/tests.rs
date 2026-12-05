use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use repository::{CommitId, TreeId};
use testkit::TempDir;

use super::*;

/// The list of checks the tests' default branch holds.
pub(crate) const LIST: &str = "# gates\nfmt|cargo fmt\nlint|cargo clippy\n";

/// The commit the tests' worktree has checked out, and its tree.
const COMMIT: &str = "1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c";
const TREE: &str = "a0b1c2d3e4f5a6b7c8d9a0b1c2d3e4f5a6b7c8d9";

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

/// A stand-in for the file system: what each read gives, and each read
/// asked, in order.
struct Fake {
    resolve: fn() -> Result<PathBuf, repository::Error>,
    locate: fn() -> Result<Option<Located>, repository::Error>,
    list: fn() -> Result<Option<Vec<u8>>, repository::Error>,
    matched: fn() -> repository::WorktreeMatch,
    asked: RefCell<Vec<String>>,
}

/// The repository the tests' worktree is in.
fn located_app() -> Located {
    Located {
        worktree: PathBuf::from("/w/app"),
        git_dir: PathBuf::from("/w/app/.git"),
    }
}

/// A worktree match of the tests' commit and tree, in `state`.
fn found(state: repository::WorktreeMatchState) -> repository::WorktreeMatch {
    repository::WorktreeMatch {
        commit: CommitId::parse(COMMIT),
        tree: TreeId::parse(TREE),
        state,
    }
}

impl Fake {
    /// A clone at `/w/app` whose default branch lists [`LIST`], its
    /// worktree clean.
    fn clean() -> Self {
        Self {
            resolve: || Ok(PathBuf::from("/w/app")),
            locate: || Ok(Some(located_app())),
            list: || Ok(Some(LIST.as_bytes().to_vec())),
            matched: || found(repository::WorktreeMatchState::Matches),
            asked: RefCell::new(Vec::new()),
        }
    }

    /// Notes the read `what`, and whether `deadline` had passed.
    fn ask(&self, what: String, deadline: &dyn Deadline) {
        let passed = if deadline.expired() { " late" } else { "" };
        self.asked.borrow_mut().push(format!("{what}{passed}"));
    }

    fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }
}

impl Reader for Fake {
    fn resolve(
        &self,
        worktree: &Path,
        deadline: &dyn Deadline,
    ) -> Result<PathBuf, repository::Error> {
        self.ask(format!("resolve {}", worktree.display()), deadline);
        (self.resolve)()
    }

    fn locate(
        &self,
        directory: &Path,
        ceiling: Option<&Path>,
        deadline: &dyn Deadline,
    ) -> Result<Option<Located>, repository::Error> {
        let below = ceiling.map(|c| c.display().to_string());
        self.ask(
            format!("locate {} below {below:?}", directory.display()),
            deadline,
        );
        (self.locate)()
    }

    fn default_branch_file(
        &self,
        git_dir: &Path,
        path: &str,
        deadline: &dyn Deadline,
    ) -> Result<Option<Vec<u8>>, repository::Error> {
        self.ask(format!("read {path} in {}", git_dir.display()), deadline);
        (self.list)()
    }

    fn worktree_match(
        &self,
        located: &Located,
        _: &UserGitConfig,
        deadline: &dyn Deadline,
    ) -> repository::WorktreeMatch {
        self.ask(format!("match {}", located.worktree.display()), deadline);
        (self.matched)()
    }
}

/// A tool call's hook input of `command`, in the background when
/// `background`.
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

/// The OS user's git configuration, as a home at `/home/u` names it;
/// nothing is read to name it.
fn user() -> UserGitConfig {
    UserGitConfig::standard(Path::new("/home/u"), Path::new("/etc"), &|_| None)
}

/// What decides a call: where the session binding names the worktree,
/// the OS user's git configuration, the deadline and the reader.
struct With<'a> {
    worktree: Option<&'a Path>,
    git_config: Option<&'a UserGitConfig>,
    deadline: &'a dyn Deadline,
    reader: &'a Fake,
}

/// Decides the call `input` names `with` what it is read with.
fn decide_with(input: &HookInput, with: &With) -> Decided {
    let call = Call::planned(Hook::PreToolUse, input).unwrap();
    decide(
        &call,
        &Reading {
            worktree: with.worktree,
            ceiling: Some(Path::new("/home/u")),
            git_config: with.git_config,
            deadline: with.deadline,
            reader: with.reader,
        },
    )
}

/// Decides the call `input` names over `reader`, the worktree at
/// `/w/app`.
fn decided(reader: &Fake, input: &HookInput) -> Decided {
    let user = user();
    decide_with(
        input,
        &With {
            worktree: Some(Path::new("/w/app")),
            git_config: Some(&user),
            deadline: &never,
            reader,
        },
    )
}

/// The worktree match `decided` recorded, and why it is unknown.
fn recorded(decided: Decided) -> (WorktreeMatch, Option<Unknown>) {
    match decided {
        Decided::Match(m, why, _) => (m, why),
        other => panic!("{other:?}"),
    }
}

/// The audit entry of why `decided` recorded an `unknown` with no
/// commit or tree read.
fn undecided(decided: Decided) -> Occurrence<'static> {
    let (m, why) = recorded(decided);
    assert_eq!(
        (m.state, m.commit_id, m.tree_id),
        (WorktreeMatchState::Unknown, None, None)
    );
    why.unwrap().occurrence("hook PreToolUse")
}

/// The audit entry of a match left unknown as `kind`, with `detail`.
fn audited(kind: Kind, detail: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind,
        counter: Counter::WorktreeMatchUnknown,
        operation: "hook PreToolUse",
        detail,
    }
}

fn io() -> repository::Error {
    repository::Error::Io {
        context: "x",
        source: std::io::Error::other("x"),
    }
}

#[test]
fn only_a_bash_call_on_a_planned_checks_grammar_is_a_call_to_decide() {
    let command = command(LIST, "fmt", None);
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
    assert_eq!(
        Call::planned(Hook::PostToolUseFailure, &call).map(|c| c.side),
        Some(Side::After)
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
    let command = command(LIST, "fmt", None);
    let call = input(&command, false);

    let shown = format!("{:?}", Call::planned(Hook::PreToolUse, &call).unwrap());

    assert_eq!(
        shown,
        r#"Call { harness_session: "s1", tool_use_id: "toolu_1", agent_id: None, side: Before, background: false, .. }"#
    );
}

#[test]
fn a_subagents_planned_check_records_its_agent_id_whatever_its_state() {
    let mut call = input(&command(LIST, "fmt", None), false);
    call.agent_id = Some("a666d62ff58fed26d".into());
    let clean = Fake::clean();

    let (m, _) = recorded(decided(&clean, &call));
    assert_eq!(m.agent_id.as_deref(), Some("a666d62ff58fed26d"));
    assert_eq!(m.state, WorktreeMatchState::Matches);

    call.run_in_background = Some(true);
    let (m, why) = recorded(decided(&clean, &call));
    assert_eq!(
        (m.agent_id.as_deref(), m.state),
        (Some("a666d62ff58fed26d"), WorktreeMatchState::Unknown)
    );
    assert!(matches!(why, Some(Unknown::Background)), "{why:?}");
}

#[test]
fn a_planned_checks_call_on_a_clean_worktree_matches_its_commit_and_tree() {
    for (check, os_user) in [("fmt", None), ("lint", None), ("fmt", Some("checker"))] {
        let reader = Fake::clean();
        let call = input(&command(LIST, check, os_user), false);

        let (m, why) = recorded(decided(&reader, &call));

        assert_eq!(
            m,
            WorktreeMatch {
                tool_use_id: "toolu_1".into(),
                side: Side::Before,
                commit_id: Some(COMMIT.into()),
                tree_id: Some(TREE.into()),
                state: WorktreeMatchState::Matches,
                agent_id: None,
            }
        );
        assert!(why.is_none(), "{why:?}");
        assert_eq!(
            reader.asked(),
            [
                "resolve /w/app",
                r#"locate /w/app below Some("/home/u")"#,
                "read .parinn/checks in /w/app/.git",
                "match /w/app",
            ],
            "the worktree resolved, its repository located, then read"
        );
    }
}

#[test]
fn a_worktree_that_differs_records_differs_with_its_commit_and_tree() {
    let reader = Fake {
        matched: || found(repository::WorktreeMatchState::Differs),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    let (m, why) = recorded(decided(&reader, &call));

    assert_eq!(
        (m.state, why.is_none()),
        (WorktreeMatchState::Differs, true)
    );
    assert_eq!(
        (m.commit_id.as_deref(), m.tree_id.as_deref()),
        (Some(COMMIT), Some(TREE))
    );
}

#[test]
fn a_command_plan_does_not_give_for_the_default_branchs_list_records_nothing() {
    let other = "fmt|cargo fmt --all\nlint|cargo clippy\n";
    let digest = PlannedCheck::from_command(&command(LIST, "fmt", None))
        .unwrap()
        .entry_digest
        .to_owned();
    let fmt = command(LIST, "fmt", None);
    let commands = [
        command(other, "fmt", None),
        command("test|cargo test\n", "test", None),
        fmt.replace("scripts/check.sh", "scripts/forged.sh")
            .replace(&digest, &"0".repeat(64)),
        fmt.replace(" fmt", " lint"),
    ];
    for command in commands {
        let reader = Fake::clean();
        let call = input(&command, false);

        let found = decided(&reader, &call);

        assert!(
            matches!(found, Decided::NotPlanned { refused: false }),
            "{command}: {found:?}"
        );
        assert!(
            !reader.asked().iter().any(|a| a.starts_with("match")),
            "no worktree is matched: {:?}",
            reader.asked()
        );
    }
}

#[test]
fn a_list_path_that_leaves_the_repository_is_refused_before_any_read_of_it() {
    let fmt = command(LIST, "fmt", None);
    for path in [
        "/etc/passwd",
        "../app/.parinn/checks",
        ".parinn/../.parinn/checks",
        "./.parinn/checks",
        ".parinn//checks",
    ] {
        let reader = Fake::clean();
        let call = input(&fmt.replace(".parinn/checks", path), false);

        let found = decided(&reader, &call);

        assert!(
            matches!(found, Decided::NotPlanned { refused: true }),
            "{path}: {found:?}"
        );
        assert_eq!(reader.asked().len(), 2, "{path}: {:?}", reader.asked());
    }
}

#[test]
fn a_list_the_default_branch_does_not_hold_or_parse_leaves_the_call_unknown() {
    let no_list = Fake {
        list: || Ok(None),
        ..Fake::clean()
    };
    let unparsed = Fake {
        list: || Ok(Some(b"fmt|a\nfmt|b\n".to_vec())),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    assert_eq!(
        undecided(decided(&no_list, &call)),
        audited(
            Kind::Failed,
            "worktree match unknown: the default branch holds no list of checks at its path"
        )
    );
    assert_eq!(
        undecided(decided(&unparsed, &call)),
        audited(
            Kind::Failed,
            "worktree match unknown: the default branch's list of checks does not parse"
        )
    );
}

#[test]
fn a_list_that_cannot_be_read_leaves_the_call_unknown_the_budget_named() {
    let unread = Fake {
        list: || Err(io()),
        ..Fake::clean()
    };
    let late = Fake {
        list: || Err(repository::Error::Deadline),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    assert_eq!(
        undecided(decided(&unread, &call)),
        audited(
            Kind::Failed,
            "worktree match unknown: the default branch's list of checks could not be read"
        )
    );
    assert_eq!(
        undecided(decided(&late, &call)),
        audited(
            Kind::TimedOut,
            "worktree match unknown: the hook budget passed reading the list of checks"
        )
    );
}

#[test]
fn a_planned_checks_call_in_the_background_is_unknown_its_worktree_unread() {
    let reader = Fake::clean();
    let call = input(&command(LIST, "fmt", None), true);

    assert_eq!(
        undecided(decided(&reader, &call)),
        audited(
            Kind::Dropped,
            "worktree match unknown: the call runs in the background"
        )
    );
    assert!(!reader.asked().iter().any(|a| a.starts_with("match")));
}

#[test]
fn a_worktree_with_no_session_binding_is_unknown_and_nothing_is_read() {
    let reader = Fake::clean();
    let user = user();
    let call = input(&command(LIST, "fmt", None), false);

    let found = decide_with(
        &call,
        &With {
            worktree: None,
            git_config: Some(&user),
            deadline: &never,
            reader: &reader,
        },
    );

    assert_eq!(
        undecided(found),
        audited(
            Kind::Failed,
            "worktree match unknown: no SessionStart hook observation an MCP server took names the worktree"
        )
    );
    assert_eq!(reader.asked(), Vec::<String>::new());
}

#[test]
fn a_worktree_that_cannot_be_resolved_or_is_in_no_repository_is_unknown() {
    let unresolved = Fake {
        resolve: || Err(io()),
        ..Fake::clean()
    };
    let outside = Fake {
        locate: || Ok(None),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    assert_eq!(
        undecided(decided(&unresolved, &call)),
        audited(
            Kind::Failed,
            "worktree match unknown: the worktree could not be resolved"
        )
    );
    assert_eq!(unresolved.asked().len(), 1, "nothing located");
    assert_eq!(
        undecided(decided(&outside, &call)),
        audited(
            Kind::Failed,
            "worktree match unknown: the worktree is in no git repository"
        )
    );
}

#[test]
fn a_worktree_whose_repository_cannot_be_located_is_unknown_and_nothing_more_is_read() {
    let unlocated = Fake {
        locate: || Err(repository::Error::Unsupported("symbolic link as .git")),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    let (m, why) = recorded(decided(&unlocated, &call));

    assert_eq!(
        (m.state, m.commit_id, m.tree_id),
        (WorktreeMatchState::Unknown, None, None)
    );
    assert_eq!(
        why.unwrap().occurrence("hook PreToolUse"),
        audited(
            Kind::Failed,
            "worktree match unknown: the worktree's repository could not be located"
        )
    );
    assert_eq!(unlocated.asked().len(), 2, "{:?}", unlocated.asked());
}

#[test]
fn the_hook_budget_passing_while_the_worktree_is_found_is_a_time_out() {
    let late_resolve = Fake {
        resolve: || Err(repository::Error::Deadline),
        ..Fake::clean()
    };
    let late_locate = Fake {
        locate: || Err(repository::Error::Deadline),
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);
    for reader in [late_resolve, late_locate] {
        assert_eq!(
            undecided(decided(&reader, &call)),
            audited(
                Kind::TimedOut,
                "worktree match unknown: the hook budget passed"
            )
        );
    }
}

#[test]
fn every_read_is_asked_under_the_hook_budgets_deadline() {
    let reader = Fake::clean();
    let user = user();
    let call = input(&command(LIST, "fmt", None), false);

    decide_with(
        &call,
        &With {
            worktree: Some(Path::new("/w/app/src")),
            git_config: Some(&user),
            deadline: &|| true,
            reader: &reader,
        },
    );

    assert_eq!(
        reader.asked(),
        [
            "resolve /w/app/src late",
            r#"locate /w/app below Some("/home/u") late"#,
            "read .parinn/checks in /w/app/.git late",
            "match /w/app late",
        ]
    );
}

#[test]
fn a_planned_checks_call_without_the_users_git_configuration_is_unknown_its_worktree_unread() {
    let reader = Fake::clean();
    let call = input(&command(LIST, "fmt", None), false);

    let found = decide_with(
        &call,
        &With {
            worktree: Some(Path::new("/w/app")),
            git_config: None,
            deadline: &never,
            reader: &reader,
        },
    );

    let (m, why) = recorded(found);
    assert_eq!(
        (m.state, m.commit_id, m.tree_id),
        (WorktreeMatchState::Unknown, None, None)
    );
    assert_eq!(
        why.unwrap().occurrence("hook PreToolUse"),
        audited(
            Kind::Failed,
            "worktree match unknown: the OS user's git configuration is not known"
        )
    );
    assert_eq!(
        reader.asked().last().map(String::as_str),
        Some("read .parinn/checks in /w/app/.git"),
        "the list is read, the worktree never matched"
    );
}

#[test]
fn a_match_the_clone_leaves_undecided_is_unknown_its_commit_and_tree_kept() {
    let reader = Fake {
        matched: || {
            found(repository::WorktreeMatchState::Unknown(
                repository::Error::Unsupported("a setting"),
            ))
        },
        ..Fake::clean()
    };
    let call = input(&command(LIST, "fmt", None), false);

    let (m, why) = recorded(decided(&reader, &call));

    assert_eq!(m.state, WorktreeMatchState::Unknown);
    assert_eq!(
        (m.commit_id.as_deref(), m.tree_id.as_deref()),
        (Some(COMMIT), Some(TREE)),
        "the commit is read before the walk"
    );
    assert_eq!(
        why.unwrap().occurrence("hook PreToolUse"),
        audited(
            Kind::Failed,
            "worktree match unknown: a layout or setting it does not follow"
        )
    );
}

#[test]
fn the_file_system_resolves_the_worktree_under_the_deadline() {
    let dir = TempDir::new().unwrap();
    let real = dir.path().join("real");
    fs::create_dir(&real).unwrap();
    let below = dir.path().join("real/../real");

    assert_eq!(
        OnDisk.resolve(&below, &never).unwrap(),
        fs::canonicalize(&real).unwrap()
    );
    assert!(matches!(
        OnDisk.resolve(&dir.path().join("gone"), &never),
        Err(repository::Error::Io { .. })
    ));
    assert!(matches!(
        OnDisk.resolve(&real, &|| true),
        Err(repository::Error::Deadline)
    ));
}

#[test]
fn the_file_system_locates_and_reads_the_clone_under_the_deadline() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path().join("app");
    let git_dir = repo.join(".git");
    fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
    fs::create_dir_all(git_dir.join("objects")).unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let below = repo.join("src");

    let located = OnDisk.locate(&below, Some(dir.path()), &never).unwrap();

    assert_eq!(
        located,
        Some(Located {
            worktree: repo.clone(),
            git_dir: git_dir.clone()
        })
    );
    assert!(matches!(
        OnDisk.locate(&below, None, &|| true),
        Err(repository::Error::Deadline)
    ));
    assert_eq!(
        OnDisk
            .default_branch_file(&git_dir, ".parinn/checks", &never)
            .unwrap(),
        None,
        "a branch with no commit holds no list"
    );
    let user = UserGitConfig::standard(dir.path(), &dir.path().join("etc"), &|_| None);
    let found = OnDisk.worktree_match(&located.unwrap(), &user, &never);
    assert_eq!(
        (found.commit, found.state.as_str()),
        (None, "unknown"),
        "no commit checked out"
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
    let missing = Error::Missing(CommitId::parse(&"1".repeat(40)).unwrap());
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

#[test]
fn a_background_match_keys_its_located_root_and_an_unlocated_one_none() {
    let reader = Fake::clean();
    let user = user();
    let root = |decided: Decided| match decided {
        Decided::Match(_, _, root) => root,
        other => panic!("{other:?}"),
    };

    let background = decided(&reader, &input(&command(LIST, "fmt", None), true));
    let unlocated = decide_with(
        &input(&command(LIST, "fmt", None), false),
        &With {
            worktree: None,
            git_config: Some(&user),
            deadline: &never,
            reader: &reader,
        },
    );

    assert_eq!(root(background), Some(located_app().worktree));
    assert_eq!(root(unlocated), None);
}
