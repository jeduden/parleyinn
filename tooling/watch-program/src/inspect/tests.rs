use super::*;
use crate::program::tests::elf32;
use crate::report::NotStored;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use testkit::TempDir;

mod system_links;

struct Tree {
    _dir: TempDir,
    root: String,
}

impl Tree {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap().display().to_string();
        fs::create_dir_all(format!("{root}/w/.git")).unwrap();
        Self { _dir: dir, root }
    }

    fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.root)
    }

    fn write(&self, name: &str, text: &str) -> String {
        let path = self.at(name);
        fs::create_dir_all(holder(&path)).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// The report on `accesses`, as of a check that starts now.
    fn inspect(&self, accesses: Accesses) -> FileAccessReport {
        self.inspect_since(accesses, (i64::MAX, 0))
    }

    fn inspect_since(&self, accesses: Accesses, since: Stamp) -> FileAccessReport {
        let mut report = FileAccessReport::default();
        inspect(&mut report, accesses, &self.at("w"), &self.at("w"), since);
        report
    }
}

fn reasons(report: &FileAccessReport) -> Vec<Reason> {
    report.not_stored.iter().map(|n| n.reason).collect()
}

fn names(entries: &[(&String, Option<bool>)]) -> Accesses {
    let names = entries.iter().map(|&(n, t)| (n.clone(), t)).collect();
    Accesses {
        names,
        ..Accesses::default()
    }
}

#[test]
fn a_link_on_the_way_is_a_name_of_its_own() {
    let tree = Tree::new();
    tree.write("w/real/f", "x");
    symlink("real", tree.at("w/short")).unwrap();
    symlink(tree.at("w/short"), tree.at("w/long")).unwrap();
    let via = tree.at("w/long/../short/./f");

    let report = tree.inspect(names(&[(&via, Some(true))]));

    assert_eq!(report.names[&tree.at("w/long")].kind, Kind::Link);
    assert_eq!(
        report.names[&tree.at("w/short")].target.as_deref(),
        Some("real")
    );
    assert_eq!(report.names[&tree.at("w/real/f")].kind, Kind::File);
}

#[test]
fn a_ring_of_links_ends() {
    let tree = Tree::new();
    symlink("b", tree.at("w/a")).unwrap();
    symlink("a", tree.at("w/b")).unwrap();
    let a = tree.at("w/a");

    let report = tree.inspect(names(&[(&a, None)]));

    assert_eq!(report.names[&a].kind, Kind::Link);
}

#[test]
fn a_name_that_comes_or_goes_during_the_run_is_refused() {
    let tree = Tree::new();
    let here = tree.write("w/here", "x");
    let gone = tree.at("w/gone");

    for (name, there) in [(&gone, true), (&here, false)] {
        let report = tree.inspect(names(&[(name, Some(there))]));

        assert_eq!(reasons(&report), [Reason::InputChanged], "{name}");
    }
}

#[test]
fn an_input_changed_after_the_start_is_refused() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");

    let report = tree.inspect_since(names(&[(&file, Some(true))]), (0, 0));

    assert_eq!(reasons(&report), [Reason::InputChanged]);
}

#[test]
fn a_folder_the_check_wrote_into_is_no_changed_input() {
    let tree = Tree::new();
    let folder = tree.at("w");
    let mut accesses = names(&[(&folder, Some(true))]);
    accesses.changed.insert(folder.clone());

    let report = tree.inspect_since(accesses, (0, 0));

    assert_eq!(reasons(&report), []);
}

#[test]
fn a_folder_the_check_made_a_file_in_is_an_input() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.outputs.insert(tree.write("w/d/new", "x"));
    accesses.changed.insert(tree.at("w/d"));

    let report = tree.inspect_since(accesses, (0, 0));

    assert_eq!(report.names.keys().collect::<Vec<_>>(), [&tree.at("w/d")]);
    assert_eq!(report.names[&tree.at("w/d")].kind, Kind::Folder);
    assert_eq!(reasons(&report), []);
}

#[test]
fn what_the_check_made_is_no_input() {
    let tree = Tree::new();
    let made = tree.write("w/target/deps/out", "x");
    let fresh = tree.at("w/target");
    let kept = tree.write("w/src", "x");
    let link = tree.at("w/target/link");
    symlink(&kept, &link).unwrap();
    let mut accesses = names(&[(&made, Some(true)), (&fresh, Some(false))]);
    accesses.outputs.insert(fresh.clone());
    accesses.opened.extend([made.clone(), link]);
    accesses
        .listed
        .extend([tree.at("w"), tree.at("w/target/deps")]);
    accesses.programs.insert(made.clone());

    let report = tree.inspect_since(accesses, (i64::MAX, 0));

    assert_eq!(report.names.keys().collect::<Vec<_>>(), [&fresh]);
    assert_eq!(report.names[&fresh].kind, Kind::Absent);
    assert_eq!(report.opened.keys().collect::<Vec<_>>(), [&kept]);
    assert_eq!(report.folders.len(), 1);
    assert!(!report.folders[&tree.at("w")].contains("target"));
    assert_eq!(report.programs[&made], Program::default());
    // The report still holds what the check used of its own.
    assert!(report.own.opened.contains(&made), "{report:?}");
    assert_eq!(report.own.names[&made].kind, Kind::File);
    let listed: Vec<_> = report.own.folders[&tree.at("w")].iter().collect();
    assert_eq!(listed, ["target"]);
    assert!(report.own.folders[&tree.at("w/target/deps")].contains("out"));
}

#[test]
fn a_file_the_check_only_writes_is_its_own_and_no_input() {
    let tree = Tree::new();
    let log = tree.write("w/log", "x");
    let mut accesses = Accesses::default();
    accesses.written.insert(log.clone());

    let report = tree.inspect(accesses);

    assert_eq!(report.own.opened.iter().collect::<Vec<_>>(), [&log]);
    assert!(report.opened.is_empty());
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_folder_the_check_made_and_removed_is_listed_with_no_names() {
    let tree = Tree::new();
    let gone = tree.at("w/out");
    let mut accesses = Accesses::default();
    accesses.outputs.insert(gone.clone());
    accesses.listed.insert(gone.clone());

    let report = tree.inspect(accesses);

    assert!(report.own.folders[&gone].is_empty());
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_folder_the_check_made_that_cannot_be_listed_is_refused() {
    let tree = Tree::new();
    let file = tree.write("w/out", "x");
    let mut accesses = Accesses::default();
    accesses.outputs.insert(file.clone());
    let odd = tree.at("w/d");
    fs::create_dir_all(&odd).unwrap();
    fs::write(Path::new(&odd).join(OsStr::from_bytes(b"\xff")), "").unwrap();
    accesses.outputs.insert(odd.clone());
    accesses.listed.insert(odd);

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_name_under_a_file_is_absent() {
    let tree = Tree::new();
    let under = format!("{}/x", tree.write("w/f", "x"));

    let report = tree.inspect(names(&[(&under, Some(false))]));

    assert_eq!(report.names[&under].kind, Kind::Absent);
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_listed_folder_that_is_now_a_file_changed() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.listed.insert(tree.write("w/f", "x"));

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::InputChanged]);
}

#[test]
fn a_file_made_over_another_spelling_stays_the_checks_own() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    fs::create_dir_all(tree.at("w/d")).unwrap();
    let mut accesses = opened(&tree.at("w/d/../f"));
    accesses.outputs.insert(file.clone());

    // Born after a start this long ago.
    let report = tree.inspect_since(accesses, (0, 0));

    assert!(!report.opened.contains_key(&file), "{report:?}");
    assert!(report.own.opened.contains(&file), "{report:?}");
}

#[test]
fn the_running_system_has_names_and_no_digest() {
    let tree = Tree::new();
    let status = "/proc/self/status".to_owned();
    let mut accesses = names(&[(&status, Some(true))]);
    accesses.opened.insert(status.clone());
    accesses.listed.insert("/proc".to_owned());

    let report = tree.inspect(accesses);

    assert_eq!(report.names[&status].kind, Kind::Other);
    assert_eq!(report.opened[&status], None);
    assert!(report.folders["/proc"].is_empty());
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_file_has_its_digest_and_a_folder_has_none() {
    let tree = Tree::new();
    let file = tree.write("w/f", "abc");
    let mut accesses = Accesses::default();
    accesses.opened.extend([file.clone(), tree.at("w")]);

    let report = tree.inspect(accesses);

    assert_eq!(
        report.opened[&file].as_deref(),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    assert_eq!(report.opened.len(), 1);
}

#[test]
fn a_file_has_its_size_where_the_report_holds_no_digest_of_it() {
    let tree = Tree::new();
    let (stated, read) = (tree.write("w/stated", "abc"), tree.write("w/read", "x"));
    let (started, folder) = (tree.write("w/started", "x"), tree.at("w"));
    let there = Some(true);
    let mut accesses = names(&[
        (&stated, there),
        (&read, there),
        (&started, there),
        (&folder, there),
    ]);
    accesses.opened.insert(read.clone());
    accesses.programs.insert(started.clone());

    let report = tree.inspect(accesses);

    assert_eq!(report.names[&stated].size, Some(3));
    for name in [&read, &started, &folder] {
        assert_eq!(report.names[name].size, None, "{name}");
    }
}

#[test]
fn a_read_of_another_checkout_is_refused() {
    let tree = Tree::new();
    fs::create_dir_all(tree.at("other/.git")).unwrap();
    let file = tree.write("other/f", "x");
    let mut accesses = Accesses::default();
    accesses.opened.insert(file);

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::OtherCheckout]);
}

#[test]
fn a_folder_that_cannot_be_listed_again_is_refused() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.listed.insert(tree.at("w/gone"));

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::InputChanged]);
}

#[test]
fn a_script_brings_its_interpreter_and_that_ones_loader() {
    let tree = Tree::new();
    let inner = tree.at("w/inner");
    let loader = tree.write("w/ld", "x");
    let mut elf = loader.clone().into_bytes();
    elf.push(0);
    fs::write(&inner, elf32(&elf)).unwrap();
    let script = tree.write("w/s", &format!("#!{inner}\n"));
    let mut accesses = Accesses::default();
    accesses.programs.insert(script.clone());

    let report = tree.inspect(accesses);

    let program = &report.programs[&script];
    assert_eq!(program.interpreter.as_ref(), Some(&inner));
    assert_eq!(program.loader.as_ref(), Some(&loader));
    assert!(report.opened.contains_key(&loader), "{report:?}");
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_relative_interpreter_is_refused_as_its_folder_is_unknown() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.programs.insert(tree.write("w/s", "#!inner\n"));
    tree.write("w/inner", "x");

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_program_that_cannot_be_read_is_refused() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.programs.insert(tree.write("w/s", "#!\n"));

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_file_that_cannot_be_read_again_is_refused() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    let mut report = FileAccessReport::default();
    let mut inspector = Inspector {
        report: &mut report,
        checkout: "/",
        since: (i64::MAX, 0),
        outputs: BTreeSet::new(),
        changed: BTreeSet::new(),
        digest: |_| Err(io::Error::other("unreadable")),
        build: None,
        caches: Vec::new(),
    };

    inspector.file(&file);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_path_has_a_stamp() {
    let tree = Tree::new();
    let meta = fs::symlink_metadata(tree.at("w")).unwrap();
    let stamped = stamp(Path::new(&tree.at("w"))).unwrap();
    assert_eq!(stamped, (meta.ctime(), meta.ctime_nsec()));
    assert!(stamp(Path::new(&tree.at("gone"))).is_err());
}

#[test]
fn a_socket_is_neither_file_nor_folder() {
    let tree = Tree::new();
    let socket = tree.at("w/s");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    let report = tree.inspect(names(&[(&socket, Some(true))]));

    assert_eq!(report.names[&socket].kind, Kind::Other);
}

#[test]
fn a_file_an_earlier_run_built_is_refused_unless_this_run_made_it() {
    let tree = Tree::new();
    tree.write("w/target/CACHEDIR.TAG", "x");
    let old = tree.write("w/target/debug/old", "x");
    let new = tree.write("w/target/debug/new", "x");
    let mut accesses = Accesses::default();
    accesses.outputs.insert(new.clone());
    accesses.opened.insert(new);
    assert_eq!(reasons(&tree.inspect(accesses)), []);

    let mut accesses = Accesses::default();
    accesses.opened.insert(old.clone());
    accesses.programs.insert(old);

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::EarlierBuild]);
}

#[test]
fn a_build_folder_outside_the_checkout_is_refused_whoever_named_it() {
    for marker in ["CACHEDIR.TAG", ".rustc_info.json", ".cargo-lock"] {
        let tree = Tree::new();
        tree.write(&format!("out/{marker}"), "x");
        let file = tree.write("out/debug/lib", "x");
        // Read warm, made cold, or only listed.
        for set in [0, 1, 2] {
            let mut accesses = Accesses::default();
            match set {
                0 => accesses.opened.insert(file.clone()),
                1 => accesses.outputs.insert(file.clone()),
                _ => accesses.listed.insert(tree.at("out/debug")),
            };

            let report = tree.inspect(accesses);

            assert_eq!(reasons(&report), [Reason::OtherCheckout], "{marker} {set}");
            let detail = &report.not_stored.iter().next().unwrap().detail;
            assert_eq!(*detail, tree.at("out"), "{marker} {set}");
        }
    }
}

#[test]
fn a_tagged_cache_of_the_toolchain_is_no_build_folder() {
    let tree = Tree::new();
    for (name, value) in [
        (
            "home",
            vec!["home/.cargo/registry", "home/.cargo/git", "home/.rustup"],
        ),
        ("set", vec!["c/registry", "c/git", "r"]),
    ] {
        let mut report = FileAccessReport::default();
        let mut environment = |key: &str, path: &str| {
            let value = Some(tree.at(path));
            report.environment.insert(key.to_owned(), value);
        };
        environment("HOME", "home");
        if name == "set" {
            environment("CARGO_HOME", "c");
            environment("RUSTUP_HOME", "r");
        }
        let mut accesses = Accesses::default();
        for cache in value {
            tree.write(&format!("{cache}/CACHEDIR.TAG"), "x");
            accesses
                .opened
                .insert(tree.write(&format!("{cache}/f"), "x"));
        }

        inspect(
            &mut report,
            accesses,
            &tree.at("w"),
            &tree.at("w"),
            (i64::MAX, 0),
        );

        assert_eq!(reasons(&report), [], "{name}");
    }
}

#[test]
fn a_tagged_folder_elsewhere_under_the_toolchains_home_is_a_build_folder() {
    let tree = Tree::new();
    tree.write("home/.cargo/bin/CACHEDIR.TAG", "x");
    let mut report = FileAccessReport::default();
    let home = Some(tree.at("home"));
    report.environment.insert("HOME".to_owned(), home);
    let mut accesses = Accesses::default();
    accesses.opened.insert(tree.write("home/.cargo/bin/f", "x"));

    inspect(
        &mut report,
        accesses,
        &tree.at("w"),
        &tree.at("w"),
        (i64::MAX, 0),
    );

    assert!(!reasons(&report).is_empty());
}

#[test]
fn a_started_program_has_its_digest() {
    let tree = Tree::new();
    let script = tree.write("w/s", "data");
    let mut accesses = Accesses::default();
    accesses.programs.insert(script.clone());

    let report = tree.inspect(accesses);

    assert_eq!(report.programs[&script].sha256, digest(&script).ok());
    assert!(report.programs[&script].sha256.is_some());
}

/// A socket: a name that is no file, and no pipe a test must start a
/// process to make.
fn socket(path: &str) -> std::os::unix::net::UnixListener {
    std::os::unix::net::UnixListener::bind(path).unwrap()
}

#[test]
fn a_program_that_is_no_file_is_refused_and_never_opened() {
    let tree = Tree::new();
    let special = tree.at("w/p");
    let _listener = socket(&special);
    let script = tree.write("w/s", &format!("#!{special}\n"));
    // As an interpreter it is an input too.
    let both = vec![Reason::SpecialFile, Reason::TraceUnreadable];
    let cases = [
        (special.clone(), vec![Reason::TraceUnreadable], None),
        (script, both, Some(special)),
    ];
    for (program, refused, interpreter) in cases {
        let mut accesses = Accesses::default();
        accesses.programs.insert(program);

        let report = tree.inspect(accesses);

        assert_eq!(reasons(&report), refused);
        assert!(report.opened.is_empty());
        let entry = report.programs.values().next().unwrap();
        assert_eq!(entry.interpreter, interpreter);
    }
}

fn opened(path: &str) -> Accesses {
    let mut accesses = Accesses::default();
    accesses.opened.insert(path.to_owned());
    accesses
}

#[test]
fn a_read_of_what_is_no_file_is_refused_unless_it_is_harmless_or_the_checks_own() {
    let tree = Tree::new();
    let special = tree.at("w/p");
    let _listener = socket(&special);
    fs::create_dir_all(tree.at("w/d")).unwrap();

    let report = tree.inspect(opened(&special));
    assert_eq!(reasons(&report), [Reason::SpecialFile]);
    assert!(!report.opened.contains_key(&special));

    let gone = "/proc/0/none";
    let report = tree.inspect(opened(gone));
    assert_eq!(reasons(&report), []);
    assert_eq!(report.opened[gone], None);

    let mut own = opened(&special);
    own.outputs.insert(special.clone());
    assert_eq!(reasons(&tree.inspect(own)), []);
    assert_eq!(reasons(&tree.inspect(opened(&tree.at("w/d")))), []);
}

/// A check that opened `path` with `O_CREAT` and had not looked it up.
fn unsure(path: &str) -> Accesses {
    let mut accesses = opened(path);
    accesses.names.insert(path.to_owned(), None);
    accesses.unsure.insert(path.to_owned());
    accesses
}

#[test]
fn a_file_born_after_the_start_was_made_by_the_check() {
    let tree = Tree::new();
    let new = tree.write("w/new", "x");

    let report = tree.inspect_since(unsure(&new), (0, 0));

    assert_eq!(reasons(&report), []);
    assert_eq!(report.names[&new].kind, Kind::Absent);
    assert!(!report.opened.contains_key(&new));
}

#[test]
fn a_file_born_before_the_start_was_there() {
    let tree = Tree::new();
    let old = tree.write("w/old", "x");

    let report = tree.inspect(unsure(&old));

    assert_eq!(reasons(&report), []);
    assert_eq!(report.names[&old].kind, Kind::File);
    assert!(report.opened.contains_key(&old));
}

#[test]
fn a_file_that_is_gone_cannot_be_told_made_or_found() {
    let tree = Tree::new();

    let report = tree.inspect(unsure(&tree.at("w/gone")));

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_program_whose_digest_fails_is_refused() {
    let tree = Tree::new();
    let script = tree.write("w/s", "data");
    let checkout = tree.at("w");
    let mut report = FileAccessReport::default();
    let mut inspector = Inspector {
        report: &mut report,
        checkout: &checkout,
        since: (i64::MAX, 0),
        outputs: BTreeSet::new(),
        changed: BTreeSet::new(),
        digest: |_| Err(io::Error::other("unreadable")),
        build: None,
        caches: Vec::new(),
    };

    inspector.program(&script);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_file_of_the_named_build_folder_is_an_earlier_runs() {
    let tree = Tree::new();
    let built = tree.write("out/lib", "x");
    let mut accesses = Accesses::default();
    accesses.opened.insert(built);
    let mut report = FileAccessReport::default();
    report
        .environment
        .insert("CARGO_TARGET_DIR".to_owned(), Some(tree.at("out")));

    inspect(
        &mut report,
        accesses,
        &tree.at("w"),
        &tree.at("w"),
        (i64::MAX, 0),
    );

    assert_eq!(reasons(&report), [Reason::EarlierBuild]);
}

#[test]
fn a_probed_name_still_missing_is_recorded_absent() {
    let tree = Tree::new();
    let gone = tree.at("w/gone");

    let report = tree.inspect(names(&[(&gone, Some(false))]));

    assert_eq!(report.names[&gone].kind, Kind::Absent);
    assert_eq!(reasons(&report), []);
}

#[test]
fn a_listed_folder_of_another_checkout_is_refused() {
    let tree = Tree::new();
    fs::create_dir_all(tree.at("other/.git")).unwrap();
    let mut accesses = Accesses::default();
    accesses.listed.insert(tree.at("other"));

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::OtherCheckout]);
}

#[test]
fn the_running_systems_file_is_nothing_the_check_made() {
    let tree = Tree::new();
    let report = tree.inspect(unsure("/dev/null"));

    assert_eq!(reasons(&report), []);
    assert_eq!(report.names["/dev/null"].kind, Kind::Other);
}

#[test]
fn an_opened_file_that_cannot_be_looked_at_is_refused() {
    let tree = Tree::new();

    let report = tree.inspect(opened(&tree.at("w/gone")));

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_name_that_cannot_be_looked_at_is_not_called_absent() {
    let tree = Tree::new();
    let long = tree.at(&format!("w/{}", "x".repeat(300)));

    let report = tree.inspect(names(&[(&long, None)]));

    // Neither the link nor the entry can be told.
    let both = [Reason::TraceUnreadable, Reason::TraceUnreadable];
    assert_eq!(reasons(&report), both);
    assert!(!report.names.contains_key(&long));
}

#[test]
fn a_link_target_or_listed_name_that_is_not_text_is_refused() {
    let tree = Tree::new();
    let odd = OsStr::from_bytes(b"\xff");
    let link = tree.at("w/link");
    symlink(odd, &link).unwrap();
    let report = tree.inspect(names(&[(&link, None)]));
    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);

    fs::create_dir_all(tree.at("w/d")).unwrap();
    fs::write(Path::new(&tree.at("w/d")).join(odd), "").unwrap();
    let mut accesses = Accesses::default();
    accesses.listed.insert(tree.at("w/d"));
    assert_eq!(reasons(&tree.inspect(accesses)), [Reason::TraceUnreadable]);
}

#[test]
fn what_the_trace_refused_reaches_the_report() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    let refusal = NotStored::new(Reason::IoUring, "io_uring_setup");
    accesses.not_stored.insert(refusal.clone());

    let report = tree.inspect(accesses);

    assert_eq!(report.not_stored.into_iter().collect::<Vec<_>>(), [refusal]);
}

#[test]
fn a_changed_file_is_refused_even_where_the_check_wrote() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    let mut accesses = names(&[(&file, Some(true))]);
    accesses.changed.insert(file);

    let report = tree.inspect_since(accesses, (0, 0));

    assert_eq!(reasons(&report), [Reason::InputChanged]);
}

#[test]
fn a_file_read_under_another_spelling_of_a_later_overwrite_stays_an_input() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    fs::create_dir_all(tree.at("w/d")).unwrap();
    let mut accesses = opened(&tree.at("w/d/../f"));
    accesses.outputs.insert(file.clone());

    let report = tree.inspect(accesses);

    assert!(report.opened.contains_key(&file), "{report:?}");
}

#[test]
fn a_name_used_before_and_gone_after_it_was_overwritten_is_refused() {
    let tree = Tree::new();
    let output = tree.at("w/f");
    let spelled = tree.at("w/d/../f");
    fs::create_dir_all(tree.at("w/d")).unwrap();
    let mut accesses = opened(&spelled);
    accesses.outputs.insert(output.clone());

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
    let told = report
        .not_stored
        .iter()
        .all(|n| n.detail.starts_with(&output));
    assert!(told, "{report:?}");
}

#[test]
fn what_is_under_dev_and_no_device_of_no_file_is_refused() {
    let tree = Tree::new();
    let none = "/dev/shm/watch-program-none".to_owned();
    let mut listed = Accesses::default();
    listed.listed.insert("/dev/shm".to_owned());

    for accesses in [opened(&none), listed] {
        let report = tree.inspect(accesses);

        assert_eq!(reasons(&report), [Reason::SpecialFile]);
    }
}

#[test]
fn a_program_of_the_running_system_is_refused() {
    let tree = Tree::new();
    let mut accesses = Accesses::default();
    accesses.programs.insert("/proc/self/exe".to_owned());

    let report = tree.inspect(accesses);

    assert_eq!(reasons(&report), [Reason::SpecialFile]);
}

#[test]
fn a_name_the_running_system_did_not_have_is_recorded_absent() {
    let tree = Tree::new();
    let none = "/proc/watch-program-none".to_owned();

    let report = tree.inspect(names(&[(&none, Some(false))]));

    assert_eq!(report.names[&none].kind, Kind::Absent);
}

#[test]
fn a_link_on_the_way_to_what_the_check_made_is_an_input() {
    let tree = Tree::new();
    tree.write("w/real/new", "x");
    symlink("real", tree.at("w/short")).unwrap();
    let mut accesses = Accesses::default();
    accesses.outputs.insert(tree.at("w/short/new"));

    let report = tree.inspect(accesses);

    assert_eq!(report.names[&tree.at("w/short")].kind, Kind::Link);
    assert_eq!(report.names.len(), 1, "{report:?}");
}

#[test]
fn a_way_through_too_many_links_is_refused() {
    let tree = Tree::new();
    symlink("b", tree.at("w/a")).unwrap();
    symlink("a", tree.at("w/b")).unwrap();
    let a = tree.at("w/a");

    let report = tree.inspect(names(&[(&a, None)]));

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_probe_that_fails_for_another_reason_counts_as_held() {
    let tree = Tree::new();
    symlink("loop", tree.at("w/loop")).unwrap();

    assert!(holds(Path::new(&tree.at("w/loop")), ".git"));
    assert!(!holds(Path::new(&tree.at("w/none")), ".git"));
}

#[test]
fn the_first_interpreter_is_named_and_the_chain_is_followed_only_so_far() {
    let tree = Tree::new();
    // Each script names the next; the sixth is past what the kernel does.
    for step in (0..7).rev() {
        let next = tree.at(&format!("w/s{}", step + 1));
        tree.write(&format!("w/s{step}"), &format!("#!{next}\n"));
    }
    let script = tree.at("w/s0");
    let mut accesses = Accesses::default();
    accesses.programs.insert(script.clone());

    let report = tree.inspect(accesses);

    let program = &report.programs[&script];
    assert_eq!(program.interpreter.as_ref(), Some(&tree.at("w/s1")));
    assert!(report.opened.contains_key(&tree.at("w/s5")));
    assert!(!report.opened.contains_key(&tree.at("w/s6")));
}

#[test]
fn a_name_whose_link_cannot_be_read_is_not_taken_for_no_link() {
    let tree = Tree::new();
    let long = tree.at(&format!("w/{}", "a".repeat(300)));

    assert!(resolve(&long).odd.is_some());
    assert!(resolve(&tree.at("w/nothing")).odd.is_none());
}

#[test]
fn a_link_the_check_made_is_held_with_its_target() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    let link = tree.at("w/l");
    symlink("f", &link).unwrap();
    let mut accesses = names(&[(&link, None)]);
    accesses.outputs.insert(link.clone());
    accesses.opened.insert(link.clone());

    let report = tree.inspect(accesses);

    assert!(report.opened.contains_key(&file));
    assert_eq!(report.own.names[&link].kind, Kind::Link);
    assert_eq!(report.own.names[&link].target.as_deref(), Some("f"));
    assert_eq!(report.names[&file].kind, Kind::File);
    assert_eq!(reasons(&report), []);
}

#[test]
fn an_entry_keeps_a_link_at_its_own_name() {
    let tree = Tree::new();
    tree.write("w/real/f", "x");
    symlink("real", tree.at("w/short")).unwrap();
    symlink("f", tree.at("w/real/l")).unwrap();

    assert_eq!(entry(&tree.at("w/short/l")), tree.at("w/real/l"));
    assert_eq!(entry(&tree.at("w/short/..")), tree.at("w"));
    assert_eq!(entry("/"), "/");
}

#[test]
fn a_file_the_check_read_and_then_wrote_stays_an_input() {
    let tree = Tree::new();
    let file = tree.write("w/f", "x");
    let mut accesses = opened(&file);
    accesses.written.insert(file.clone());

    let report = tree.inspect(accesses);

    assert!(report.opened.contains_key(&file));
    assert!(!report.own.opened.contains(&file));
}

struct Unreadable;

impl std::io::Read for Unreadable {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("gone"))
    }
}

#[test]
fn a_read_that_fails_after_the_open_is_an_error() {
    assert_eq!(hash_of(Unreadable).unwrap_err().to_string(), "gone");
}
