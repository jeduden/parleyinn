use super::*;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::process::Stdio;
use testkit::TempDir;

/// What a complete file-access report holding `opened` and `programs` names.
fn files(opened: &Value, programs: &Value) -> ReportedFiles {
    let report = json!({ "complete": true, "opened": opened, "programs": programs });
    serde_json::from_value(report).unwrap()
}

fn name(path: &Path) -> String {
    path.display().to_string()
}

#[test]
fn only_files_of_the_input_list_that_are_there_are_allowed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (data, other) = (root.join("data"), root.join("other"));
    fs::write(&data, "d").unwrap();
    fs::write(&other, "o").unwrap();
    symlink(&other, root.join("link")).unwrap();
    symlink(&root, root.join("behind")).unwrap();
    let files = files(
        &json!({
            (name(&data)): "00",
            (name(&root.join("link"))): "00",
            (name(&root.join("behind/other"))): "00",
            (name(&root)): "00",
            (name(&root.join("gone"))): "00",
            "/nonexistent": "00",
        }),
        &json!({
            (name(&data)): { "sha256": "00", "interpreter": null, "loader": "/nonexistent" },
        }),
    );

    let allowed = Allowed::of(&files, [root.clone()]);

    let one = BTreeSet::from([data.clone()]);
    assert_eq!(
        allowed.read, one,
        "the input list follows no link and opens no folder"
    );
    assert_eq!(allowed.run, one);
    assert_eq!(allowed.own, BTreeSet::from([root]));
    assert_eq!(allowed.files().collect::<Vec<_>>(), [data.as_path()]);
}

#[test]
fn only_what_the_report_holds_a_digest_of_is_allowed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let [listed, open, made, script, interpreter] =
        ["listed", "open", "made", "script", "interpreter"].map(|file| {
            let path = root.join(file);
            fs::write(&path, file).unwrap();
            path
        });
    let files = files(
        &json!({ (name(&listed)): "00", (name(&open)): null, "/proc/self/exe": null }),
        &json!({
            (name(&made)): { "sha256": null, "interpreter": null, "loader": null },
            (name(&script)): {
                "sha256": "00",
                "interpreter": name(&interpreter),
                "loader": name(&open),
            },
        }),
    );

    let digested = Allowed {
        read: BTreeSet::from([listed]),
        run: BTreeSet::from([script]),
        ..Allowed::default()
    };
    assert_eq!(Allowed::of(&files, []), digested);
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
fn an_unlisted_file_cannot_be_read_and_the_caller_stays_free() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (listed, other) = (root.join("listed"), root.join("other"));
    fs::write(&listed, "l").unwrap();
    fs::write(&other, "o").unwrap();
    let mut allowed = a_system();
    allowed.read.insert(listed.clone());

    let listed = listed.display();
    assert_eq!(status(&allowed, &format!("read x < {listed}; exit 0")), 0);
    // The name stays visible and a write works; only a read is refused.
    let other_name = other.display();
    assert_eq!(status(&allowed, &format!("test -f {other_name}")), 0);
    assert_eq!(status(&allowed, &format!("echo w > {other_name}")), 0);
    // `cat` itself ends with 1, a shell that cannot start it does not.
    assert_eq!(status(&allowed, &format!("cat {other_name}")), 1);
    assert_eq!(fs::read_to_string(&other).unwrap(), "w\n");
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
    // `mv` copies where it may not rename, `ln` has no other way.
    let link = format!("ln {root}/own/b/f {root}/own/a/f");
    assert_eq!(status(&allowed, &link), 0);
    let gain = format!("ln {root}/else/secret {root}/own/a/secret");
    assert_eq!(status(&allowed, &gain), 1);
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
fn a_lock_the_kernel_took_only_in_part_is_refused() {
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
    let run = |sha256: Option<&str>| {
        let needed = json!({ "sha256": sha256, "interpreter": name(&interpreter), "loader": null });
        let opened = json!({ (name(&interpreter)): "00" });
        Allowed::of(&files(&opened, &json!({ (name(&script)): needed })), []).run
    };

    let both = BTreeSet::from([interpreter.clone(), script.clone()]);
    assert_eq!(run(Some("00")), both);
    // A script the check made itself it makes again, in a folder of its own.
    assert_eq!(run(None), BTreeSet::from([interpreter.clone()]));
}

#[test]
fn the_running_system_stays_readable() {
    let read = "head -c1 /dev/urandom >/dev/null && read line < /proc/self/status \
                && head -c1 /sys/devices/system/cpu/online >/dev/null";

    assert_eq!(status(&a_system(), read), 0);
}
