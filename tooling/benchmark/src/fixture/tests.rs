use super::*;
use testkit::TempDir;

#[test]
fn a_transcript_repeats_the_recorded_lines_each_copy_with_its_own_uuids() {
    let recorded = RECORDED.lines().count();

    let text = transcript(recorded + 2);

    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), recorded + 2);
    let first_uuid = RECORDED
        .lines()
        .find(|l| l.contains("\"uuid\":\""))
        .unwrap();
    let at = RECORDED.lines().position(|l| l == first_uuid).unwrap();
    assert!(lines[at].contains("\"uuid\":\"c0-"));
    assert!(text.ends_with('\n'));
    assert!(transcript(0).is_empty());
}

#[test]
fn a_run_s_transcript_is_its_own_harness_session_with_its_own_uuids() {
    let first = run_transcript(3, 0);
    let second = run_transcript(3, 7);

    assert_eq!(first.lines().count(), 3);
    assert!(!first.contains(RECORDED_SESSION) && !second.contains(RECORDED_SESSION));
    assert!(first.contains("\"sessionId\":\"00000000-b535-45bc-9ed0-5400ea84bec7\""));
    assert!(second.contains("\"sessionId\":\"00000007-b535-45bc-9ed0-5400ea84bec7\""));
    let uuids = |t: &str| -> Vec<String> {
        t.match_indices("\"uuid\":\"")
            .map(|(at, _)| t[at..at + 20].to_owned())
            .collect()
    };
    assert!(
        uuids(&second)
            .iter()
            .all(|u| u.starts_with("\"uuid\":\"r7c0-"))
    );
    assert!(uuids(&first).iter().all(|u| !uuids(&second).contains(u)));
}

#[test]
fn a_home_of_runs_holds_one_transcript_for_each() {
    let base = TempDir::new().unwrap();

    let home = Home::with_runs(base.path(), 3, 2).unwrap();

    let projects = home.env()[0].1.join(".claude/projects/-w-bench");
    let mut names: Vec<String> = fs::read_dir(&projects)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["run-0.jsonl", "run-1.jsonl", "run-2.jsonl"]);
    assert_eq!(
        fs::read_to_string(projects.join("run-1.jsonl")).unwrap(),
        run_transcript(2, 1)
    );
    assert!(Home::with_runs(&base.path().join("f\0"), 1, 1).is_err());
}

#[test]
fn a_hook_input_names_the_homes_transcript_in_its_hooks_recorded_shape() {
    let base = TempDir::new().unwrap();
    let home = Home::with_transcript(base.path(), "x\n").unwrap();
    let transcript = home.env()[0]
        .1
        .join(".claude/projects/-w-bench/bench.jsonl");

    let start = home.hook_input("SessionStart");
    let prompt = home.hook_input("UserPromptSubmit");
    let other = home.hook_input("PermissionRequest");

    assert!(start.contains(&json_string(&transcript.to_string_lossy())));
    assert!(start.ends_with(r#""hook_event_name":"SessionStart","source":"startup"}"#));
    assert!(prompt.contains(r#""prompt":"Reply with just the word A1.""#));
    assert!(other.ends_with(r#""hook_event_name":"PermissionRequest"}"#));
    assert_eq!(json_string("a\"b\\c\u{1}"), r#""a\"b\\c\u0001""#);
}

#[test]
fn a_home_holds_its_transcript_and_is_removed_when_dropped() {
    let base = TempDir::new().unwrap();

    let home = Home::with_transcript(base.path(), "x\n").unwrap();
    let [(home_var, root), (parinn_var, parinn)] = home.env();

    assert_eq!((home_var, parinn_var), ("HOME", "PARINN_HOME"));
    assert_eq!(parinn, root.join(".parinn"));
    let placed = root.join(".claude/projects/-w-bench/bench.jsonl");
    assert_eq!(fs::read_to_string(placed).unwrap(), "x\n");
    let other = Home::with_transcript(base.path(), "y\n").unwrap();
    assert_ne!(other.env()[0].1, root);
    drop(home);
    assert!(!root.exists());
    assert!(Home::with_transcript(&base.path().join("f\0"), "").is_err());
}

#[test]
fn a_home_reports_whether_its_audit_log_counted_a_counter() {
    let base = TempDir::new().unwrap();
    let home = Home::with_transcript(base.path(), "x\n").unwrap();
    assert!(!home.counted("hook_budget_exceeded").unwrap());

    let audit = home.env()[1].1.join("audit");
    fs::create_dir_all(&audit).unwrap();
    fs::write(
        audit.join("audit-000001.jsonl"),
        "{\"counter\":\"other\"}\n",
    )
    .unwrap();
    assert!(!home.counted("hook_budget_exceeded").unwrap());

    fs::write(
        audit.join("audit-000002.jsonl"),
        "{\"counter\":\"hook_budget_exceeded\"}\n",
    )
    .unwrap();
    assert!(home.counted("hook_budget_exceeded").unwrap());
}

/// A home whose ParleyInn home holds the file `keys/device`.
fn keyed(base: &TempDir) -> (Home, PathBuf) {
    let home = Home::with_transcripts(base.path(), &[]).unwrap();
    let key = home.env()[1].1.join("keys/device");
    fs::create_dir_all(key.parent().unwrap()).unwrap();
    fs::write(&key, "seed").unwrap();
    (home, key)
}

#[test]
fn a_home_takes_a_copy_of_anothers_parinn_home_its_own_to_write() {
    let base = TempDir::new().unwrap();
    let (from, key) = keyed(&base);
    let to = Home::with_transcript(base.path(), "x\n").unwrap();

    to.copy_parinn_home(&from).unwrap();

    let copied = to.env()[1].1.join("keys/device");
    assert_eq!(fs::read_to_string(&copied).unwrap(), "seed");
    fs::write(&copied, "other").unwrap();
    assert_eq!(fs::read_to_string(&key).unwrap(), "seed");
}

#[cfg(unix)]
#[test]
fn a_copied_parinn_home_keeps_the_mode_of_each_directory_and_file() {
    use std::os::unix::fs::PermissionsExt;
    let base = TempDir::new().unwrap();
    let (from, key) = keyed(&base);
    let to = Home::with_transcripts(base.path(), &[]).unwrap();
    let modes = [("", 0o700), ("keys", 0o500), ("keys/device", 0o400)];
    let set = |path: PathBuf, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
    for (name, mode) in modes.iter().rev() {
        set(from.env()[1].1.join(name), *mode).unwrap();
    }

    to.copy_parinn_home(&from).unwrap();

    for (name, mode) in modes {
        let found = fs::metadata(to.env()[1].1.join(name)).unwrap();
        assert_eq!(found.permissions().mode() & 0o777, mode, "{name:?}");
    }
    for home in [&from, &to] {
        set(home.env()[1].1.join("keys"), 0o700).unwrap();
    }
    assert!(key.exists());
}

#[test]
fn a_parinn_home_that_cannot_be_copied_is_an_error() {
    let base = TempDir::new().unwrap();
    let (from, _) = keyed(&base);
    let empty = Home::with_transcripts(base.path(), &[]).unwrap();
    let to = Home::with_transcripts(base.path(), &[]).unwrap();

    assert!(to.copy_parinn_home(&empty).is_err(), "none to copy");
    to.copy_parinn_home(&from).unwrap();
    assert!(to.copy_parinn_home(&from).is_err(), "one there already");
    #[cfg(unix)]
    {
        let link = from.env()[1].1.join("keys/gone");
        std::os::unix::fs::symlink("/no/such/file", link).unwrap();
        assert!(empty.copy_parinn_home(&from).is_err(), "an unreadable file");
    }
}

#[test]
fn the_search_requests_initialize_then_ask_event_search_in_the_room() {
    let lines: Vec<&str> = SEARCH_REQUESTS.lines().collect();

    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(r#""method":"initialize""#));
    assert!(lines[1].contains(r#""name":"event_search""#));
    assert!(lines[1].contains(r#""scope":"room""#));
    assert!(SEARCH_REQUESTS.ends_with('\n'));
}

#[test]
fn a_generated_file_is_its_size_of_lines_the_same_on_every_run() {
    let text = generated(0, 100);

    assert_eq!(text.len(), 100);
    assert_eq!(generated(0, 100), text);
    assert_ne!(generated(1, 100), text, "each file its own lines");
    let first = String::from_utf8(text[..LINE].to_vec()).unwrap();
    assert!(
        first.starts_with("line ") && first.ends_with('\n'),
        "{first}"
    );
    assert_eq!(first.len(), LINE);
    assert_eq!(generated(3, 0), Vec::<u8>::new());
}

/// Every file under `dir`, by its path from `dir`, with its size.
fn files_under(dir: &Path) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path).into_iter().map(|(name, size)| {
                let top = path.file_name().unwrap().to_string_lossy();
                (format!("{top}/{name}"), size)
            }));
        } else {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            found.push((name, fs::metadata(&path).unwrap().len()));
        }
    }
    found.sort();
    found
}

#[test]
fn a_generated_worktree_holds_its_files_and_bytes_its_list_among_them() {
    let base = TempDir::new().unwrap();

    let worktree = Worktree::generate(base.path(), 203, 10_000).unwrap();

    let found = files_under(worktree.root());
    assert_eq!(found.len(), 203);
    assert_eq!(found.iter().map(|(_, size)| size).sum::<u64>(), 10_000);
    assert_eq!(
        fs::read_to_string(worktree.root().join(CHECKS)).unwrap(),
        PLANNED_LIST
    );
    assert!(found.iter().any(|(name, _)| name == "d02/f0201.txt"));
    let sizes: Vec<u64> = found
        .iter()
        .filter(|(name, _)| name.starts_with('d'))
        .map(|(_, size)| *size)
        .collect();
    assert!(sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1);
    let other = Worktree::generate(base.path(), 2, 100).unwrap();
    assert_ne!(other.root(), worktree.root());
    let root = worktree.root().to_path_buf();
    drop(worktree);
    assert!(!root.exists());
}

#[test]
fn a_worktree_with_no_room_for_its_list_or_nowhere_to_go_is_refused() {
    let base = TempDir::new().unwrap();

    for (files, bytes) in [(0, 100), (2, 3)] {
        let e = Worktree::generate(base.path(), files, bytes).unwrap_err();
        assert_eq!(
            e.to_string(),
            "no room for the list of checks",
            "{files} {bytes}"
        );
    }
    assert!(Worktree::generate(&base.path().join("f\0"), 2, 100).is_err());
}

#[test]
fn a_plans_first_command_is_read_its_list_named_as_the_repository_does() {
    let plan = r#"{"checks":[{"command":"run --checks /t/x/.parinn/checks \"a\\b\"\n\tA\/","name":"fmt"}]}"#;

    assert_eq!(
        planned_command(plan, "/t/x/.parinn/checks").as_deref(),
        Some("run --checks .parinn/checks \"a\\b\"\n\tA/")
    );
    for plan in [
        r#"{"checks":[]}"#,
        r#"{"command":"cut"#,
        r#"{"command":"cut\"#,
        r#"{"command":"\uzzzz"}"#,
        r#"{"command":"\ud800"}"#,
    ] {
        assert_eq!(planned_command(plan, "/t"), None, "{plan}");
    }
}

#[test]
fn a_tool_calls_hook_input_runs_its_command_in_the_homes_harness_session() {
    let base = TempDir::new().unwrap();
    let home = Home::with_transcript(base.path(), "x\n").unwrap();

    let before = home.tool_call_input("PreToolUse", "a \"b\"");
    let after = home.tool_call_input("PostToolUse", "c");

    assert!(before.starts_with(r#"{"session_id":"bench","#), "{before}");
    assert!(before.contains(r#""hook_event_name":"PreToolUse","tool_name":"Bash""#));
    assert!(before.contains(r#""command":"a \"b\"""#), "{before}");
    assert!(before.ends_with(r#""tool_use_id":"toolu_1"}"#), "{before}");
    assert!(after.contains(r#""duration_ms":28}"#), "{after}");
    let start = home.session_start_in(Path::new("/w/\"x\""));
    assert!(start.contains(r#""cwd":"/w/\"x\"""#), "{start}");
    assert!(!start.contains("/w/bench"), "{start}");
}

#[test]
fn a_home_holds_a_file_it_is_handed_and_a_harness_stand_in() {
    let base = TempDir::new().unwrap();
    let home = Home::with_transcript(base.path(), "x\n").unwrap();

    let path = home.write("start.json", "{}").unwrap();

    assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    assert!(home.write("no/such/dir", "").is_err());
    #[cfg(unix)]
    {
        let harness = home.harness().unwrap();
        assert_eq!(harness.file_name().unwrap(), "claude");
        assert_eq!(fs::read_link(&harness).unwrap(), Path::new("/bin/sh"));
        assert!(home.harness().is_err(), "made once");
    }
}
