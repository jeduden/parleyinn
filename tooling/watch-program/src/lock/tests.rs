use super::*;
use crate::reported;
use std::process::Stdio;
use testkit::TempDir;

/// A file-access report that names `opened` and one `program` with what it needs.
fn files(dir: &Path, opened: &[&str], program: &str, loader: &str) -> ReportedFiles {
    let opened: Vec<String> = opened.iter().map(|p| format!("{p:?}:null")).collect();
    let text = format!(
        r#"{{"complete":true,"opened":{{{}}},
            "programs":{{{program:?}:{{"interpreter":null,"loader":{loader:?}}}}}}}"#,
        opened.join(",")
    );
    let path = dir.join("report.json");
    fs::write(&path, text).unwrap();
    reported::read(&path).unwrap()
}

#[test]
fn only_files_of_the_input_list_that_are_there_are_allowed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let data = root.join("data");
    fs::write(&data, "d").unwrap();
    std::os::unix::fs::symlink(&data, root.join("link")).unwrap();
    let name = |p: PathBuf| p.display().to_string();
    let opened = [
        name(root.join("link")),
        name(root.clone()),
        name(root.join("gone")),
    ];
    let opened: Vec<&str> = opened.iter().map(String::as_str).collect();
    let program = name(data.clone());
    let files = files(&root, &opened, &program, "/nonexistent");

    let allowed = Allowed::of(&files, [root.clone()]);

    let one = BTreeSet::from([data.clone()]);
    assert_eq!(
        allowed.read, one,
        "a folder is never opened by the input list"
    );
    assert_eq!(allowed.run, one);
    assert_eq!(allowed.own, BTreeSet::from([root]));
    assert_eq!(allowed.files().collect::<Vec<_>>(), [data.as_path()]);
}

/// The system's folders, for a test that only needs a shell to start.
fn a_system() -> Allowed {
    let own = ["/usr", "/lib", "/lib64", "/bin", "/etc"].map(PathBuf::from);
    Allowed {
        own: own.into_iter().filter(|p| p.exists()).collect(),
        ..Allowed::default()
    }
}

fn status(allowed: &Allowed, script: &str) -> i32 {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", script])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let mut child = spawn(allowed, &mut command).unwrap();
    child.wait().unwrap().code().unwrap()
}

#[test]
fn an_unlisted_file_cannot_be_opened_and_the_caller_stays_free() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (listed, other) = (root.join("listed"), root.join("other"));
    fs::write(&listed, "l").unwrap();
    fs::write(&other, "o").unwrap();
    let mut allowed = a_system();
    allowed.read.insert(listed.clone());

    let listed = listed.display();
    assert_eq!(status(&allowed, &format!("read x < {listed}; exit 0")), 0);
    // The name stays visible; only the open is refused.
    let other_name = other.display();
    assert_eq!(status(&allowed, &format!("test -f {other_name}")), 0);
    assert_ne!(status(&allowed, &format!("cat {other_name}")), 0);
    assert_eq!(fs::read_to_string(&other).unwrap(), "o");
}

#[test]
fn a_rename_between_folders_works_and_gains_no_right() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for folder in ["own/a", "own/b", "else"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    fs::write(root.join("own/a/f"), "f").unwrap();
    fs::write(root.join("else/secret"), "s").unwrap();
    let mut allowed = a_system();
    allowed.own.insert(root.join("own"));

    let root = root.display();
    let within = format!("mv {root}/own/a/f {root}/own/b/f && cat {root}/own/b/f >/dev/null");
    assert_eq!(status(&allowed, &within), 0);
    let gain = format!("ln {root}/else/secret {root}/own/a/secret");
    assert_ne!(status(&allowed, &gain), 0);
}

#[test]
fn a_program_not_allowed_does_not_start() {
    let mut command = Command::new("/bin/sh");
    let error = spawn(&Allowed::default(), &mut command).unwrap_err();

    assert_eq!(error.to_string(), "cannot start the restricted check");
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn a_rule_that_cannot_be_made_starts_nothing() {
    let mut allowed = a_system();
    allowed.read.insert(PathBuf::from("/nonexistent"));
    let error = spawn(&allowed, &mut Command::new("/bin/sh")).unwrap_err();

    assert_eq!(
        error.to_string(),
        "cannot restrict the check to its input list"
    );
    assert!(std::error::Error::source(&error).is_some());
    assert!(std::error::Error::source(&RestrictError::NotRestricted(None)).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn a_lock_the_kernel_took_only_in_part_is_none() {
    use landlock::RulesetStatus;
    assert!(enforced(RulesetStatus::FullyEnforced).is_ok());
    for status in [RulesetStatus::PartiallyEnforced, RulesetStatus::NotEnforced] {
        let error = enforced(status).unwrap_err();
        assert_eq!(
            error.to_string(),
            "cannot restrict the check to its input list"
        );
    }
}

#[test]
fn a_scripts_interpreter_may_be_started() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (script, interpreter) = (root.join("script"), root.join("interpreter"));
    fs::write(&script, "#!").unwrap();
    fs::write(&interpreter, "i").unwrap();
    let report = root.join("report.json");
    let text = format!(
        r#"{{"complete":true,"opened":{{}},
            "programs":{{{:?}:{{"interpreter":{:?},"loader":null}}}}}}"#,
        script.display().to_string(),
        interpreter.display().to_string()
    );
    fs::write(&report, text).unwrap();

    let allowed = Allowed::of(&reported::read(&report).unwrap(), []);

    assert_eq!(allowed.run, BTreeSet::from([interpreter, script]));
}

#[test]
fn the_running_system_stays_readable() {
    let read = "head -c1 /dev/urandom >/dev/null && read line < /proc/self/status \
                && head -c1 /sys/kernel/uevent_seqnum >/dev/null";

    assert_eq!(status(&a_system(), read), 0);
}
