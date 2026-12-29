use super::*;
use crate::report::NotStored;
use std::collections::BTreeSet;
use std::process::ExitStatus;
use testkit::TempDir;

fn reasons(report: &FileAccessReport) -> Vec<Reason> {
    report.not_stored.iter().map(|n| n.reason).collect()
}

fn with_target(folder: &str) -> FileAccessReport {
    let mut report = FileAccessReport::default();
    let value = Some(folder.to_owned());
    report
        .environment
        .insert("CARGO_TARGET_DIR".to_owned(), value);
    report
}

#[test]
fn a_build_folder_is_made_and_one_with_a_build_is_not_stored() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let checkout = root.display().to_string();
    let mut report = FileAccessReport::default();

    let made = build_folder(&mut report, &checkout, &checkout).unwrap();

    assert_eq!(made, Some(root.join("target")));
    assert!(root.join("target/CACHEDIR.TAG").is_file());
    // Its own tag alone is no build.
    build_folder(&mut report, &checkout, &checkout).unwrap();
    assert_eq!(reasons(&report), []);
    fs::write(root.join("target/built"), "").unwrap();
    build_folder(&mut report, &checkout, &checkout).unwrap();
    assert_eq!(reasons(&report), [Reason::EarlierBuild]);
}

#[test]
fn a_build_folder_that_holds_the_checkout_is_not_opened_to_the_check() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let checkout = root.join("checkout");
    fs::create_dir(&checkout).unwrap();
    let checkout = checkout.display().to_string();
    let mut report = with_target("..");

    let folder = build_folder(&mut report, &checkout, &checkout).unwrap();

    assert_eq!(folder, None);
    assert_eq!(reasons(&report), [Reason::EarlierBuild]);
}

#[test]
fn a_build_folder_that_is_a_file_is_an_error() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("file"), "").unwrap();
    let checkout = root.display().to_string();

    let mut report = with_target("file");

    assert!(build_folder(&mut report, &checkout, &checkout).is_err());
}

fn ended(raw: i32, stopped: Option<Reason>) -> Ended {
    Ended {
        status: ExitStatus::from_raw(raw),
        stopped,
    }
}

#[test]
fn each_end_has_its_status_and_reason() {
    let cases = [
        (ended(0, None), 0, vec![]),
        (ended(3 << 8, None), 3, vec![Reason::Failed]),
        (ended(9, None), 137, vec![Reason::Killed]),
        (
            ended(9, Some(Reason::TimedOut)),
            TIMED_OUT,
            vec![Reason::TimedOut],
        ),
        (
            ended(0, Some(Reason::ProcessLeftBehind)),
            0,
            vec![Reason::ProcessLeftBehind],
        ),
    ];
    for (ended, status, noted) in cases {
        let mut report = FileAccessReport::default();
        assert_eq!(judge(&mut report, &ended, "c"), status);
        assert_eq!(reasons(&report), noted);
    }
}

#[test]
fn the_check_is_handed_only_the_variables_that_are_set_and_its_own_folder() {
    let args = ["--checkout", "/c", "--report", "r", "--", "env"];
    let options = Options::parse(args.map(str::to_owned)).unwrap();
    let mut report = FileAccessReport::default();
    for (name, value) in [("A", Some("1")), ("B", None), ("TMPDIR", Some("/caller"))] {
        let value = value.map(str::to_owned);
        report.environment.insert(name.to_owned(), value);
    }

    let mut command = command(&options, &report, "/usr/bin/env", Path::new("/own"));

    let set: Vec<_> = command.get_envs().collect();
    let own = ("TMPDIR".as_ref(), Some("/own".as_ref()));
    assert_eq!(set, [("A".as_ref(), Some("1".as_ref())), own]);
    // That leaves out what a check would inherit, which `env` prints.
    // Its values may be secret, so a failure shows only the names.
    let printed = String::from_utf8(command.output().unwrap().stdout).unwrap();
    let names = printed.lines().map(|line| line.split('=').next());
    assert_eq!(names.collect::<Vec<_>>(), [Some("A"), Some("TMPDIR")]);
}

#[test]
fn a_listed_file_changed_or_gone_after_the_start_is_refused() {
    let dir = TempDir::new().unwrap();
    let [gone, kept] = ["gone", "kept"].map(|name| dir.path().join(name));
    fs::write(&kept, "k").unwrap();
    let mut allowed = Allowed::default();
    allowed.read.insert(kept.clone());
    allowed.run.insert(gone.clone());
    let note = |path: &Path| NotStored::new(Reason::InputChanged, path.display().to_string());
    let one = BTreeSet::from([note(&gone)]);
    let both = BTreeSet::from([note(&gone), note(&kept)]);
    // A change in the start's own tick came before it: `mark` waits.
    let own = inspect::stamp(&kept).unwrap();

    for (since, refused) in [((i64::MAX, 0), &one), (own, &one), ((0, 0), &both)] {
        let mut report = FileAccessReport::default();

        changed(&mut report, &allowed, since);

        assert_eq!(&report.not_stored, refused, "{since:?}");
    }
}

#[test]
fn the_start_is_marked_by_the_stamp_of_a_file_made_for_it() {
    let dir = TempDir::new().unwrap();

    let since = mark(dir.path()).unwrap();

    assert_eq!(since, inspect::stamp(&dir.path().join("start")).unwrap());
}

/// A file-access report with a digest of the shell, its loader, each file it
/// maps and `more`.
fn shell_report(folder: &Path, more: &[&Path]) -> PathBuf {
    let shell = fs::canonicalize("/bin/sh").unwrap().display().to_string();
    let crate::program::Needs::Loader(loader) = crate::program::needs(&shell).unwrap() else {
        panic!("the shell names no loader")
    };
    let loader = fs::canonicalize(loader).unwrap().display().to_string();
    // Builtins only, so that the maps printed are the shell's own.
    let script = "while read -r line; do echo \"$line\"; done < /proc/self/maps";
    let mut printer = Command::new("/bin/sh");
    let printed = printer.args(["-c", script]).env_clear().output().unwrap();
    let maps = String::from_utf8(printed.stdout).unwrap();
    let mapped = maps.lines().filter_map(|l| l.find('/').map(|at| &l[at..]));
    let opened: BTreeSet<String> = mapped
        .map(str::to_owned)
        .chain(more.iter().map(|p| p.display().to_string()))
        .chain([loader.clone()])
        .collect();
    let opened: Vec<String> = opened.iter().map(|p| format!("{p:?}:\"00\"")).collect();
    let text = format!(
        r#"{{"complete":true,"opened":{{{}}},
            "programs":{{{shell:?}:{{"sha256":"00","interpreter":null,"loader":{loader:?}}}}}}}"#,
        opened.join(",")
    );
    let report = folder.join("earlier.json");
    fs::write(&report, text).unwrap();
    report
}

/// Runs `script` restricted to the report `from`, in a checkout `folder`.
fn restricted(folder: &Path, from: &Path, script: &str) -> Result<(FileAccessReport, u8), Error> {
    let process = folder.join("proc");
    fs::create_dir_all(process.join("fd")).unwrap();
    let checkout = folder.display().to_string();
    let args = [
        "--checkout",
        &checkout,
        "--report",
        "r",
        "--",
        "/bin/sh",
        "-c",
        script,
    ];
    let options = Options::parse(args.map(str::to_owned)).unwrap();
    let temp = folder.as_os_str().to_owned();
    let host = Host {
        var: move |name: &str| (name == "TMPDIR").then(|| temp.clone()),
        run: (),
        process: &process,
    };
    run(&options, from, &checkout, &host)
}

#[test]
fn a_restricted_check_runs_and_reports_its_end() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let data = root.join("data");
    fs::write(&data, "d\n").unwrap();
    let earlier = shell_report(&root, &[&data]);
    let other = root.join("other");
    fs::write(&other, "o\n").unwrap();

    let read = format!("read x < {}", data.display());
    let (report, status) = restricted(&root, &earlier, &read).unwrap();
    assert_eq!((status, reasons(&report)), (0, vec![]), "{report:?}");
    assert!(report.complete);

    // Shells end a refused `read` differently, so the script says how.
    let read = format!("read x < {} || exit 7", other.display());
    let (report, status) = restricted(&root, &earlier, &read).unwrap();
    assert_eq!(status, 7);
    assert_eq!(reasons(&report), [Reason::Failed]);
}

#[test]
fn no_check_runs_without_an_earlier_report() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let gone = root.join("gone");

    let error = restricted(&root, &gone, "true").unwrap_err();

    assert_eq!(error.to_string(), "cannot read the file-access report");
    assert_eq!(error.status(), 125);
}

#[test]
fn a_program_the_input_list_does_not_name_is_a_failed_check() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let earlier = root.join("earlier.json");
    fs::write(&earlier, r#"{"complete":true,"opened":{},"programs":{}}"#).unwrap();

    let (report, status) = restricted(&root, &earlier, "true").unwrap();

    assert_eq!(status, NOT_STARTED);
    assert_eq!(reasons(&report), [Reason::Failed]);
}

#[test]
fn a_check_that_cannot_start_for_another_reason_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let script = root.join("script").display().to_string();
    fs::write(&script, "#!/nonexistent\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let earlier = root.join("earlier.json");
    let text = format!(
        r#"{{"complete":true,"opened":{{}},
            "programs":{{{script:?}:{{"sha256":"00","interpreter":null,"loader":null}}}}}}"#
    );
    fs::write(&earlier, text).unwrap();
    fs::create_dir_all(root.join("proc/fd")).unwrap();
    let checkout = root.display().to_string();
    let args = ["--checkout", &checkout, "--report", "r", "--", &script];
    let options = Options::parse(args.map(str::to_owned)).unwrap();
    let temp = root.as_os_str().to_owned();
    let host = Host {
        var: move |name: &str| (name == "TMPDIR").then(|| temp.clone()),
        run: (),
        process: &root.join("proc"),
    };

    let error = run(&options, &earlier, &checkout, &host).unwrap_err();

    assert_eq!(error.to_string(), "cannot start the restricted check");
}
