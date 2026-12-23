use super::*;
use std::os::unix::fs::symlink;
use testkit::TempDir;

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
}

#[test]
fn the_running_system_has_names_and_no_digest() {
    let tree = Tree::new();
    let status = "/proc/self/status".to_owned();
    let mut accesses = names(&[(&status, Some(true))]);
    accesses.opened.insert(status.clone());
    accesses.listed.insert("/proc".to_owned());
    accesses.programs.insert("/proc/self/exe".to_owned());

    let report = tree.inspect(accesses);

    assert_eq!(report.names[&status].kind, Kind::Other);
    assert_eq!(report.opened[&status], None);
    assert!(report.folders["/proc"].is_empty());
    assert!(report.programs.is_empty());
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
    let script = tree.write("w/s", "#!inner\n");
    let inner = tree.write(
        "w/inner",
        &format!("#!{}\n", std::env::current_exe().unwrap().display()),
    );
    let mut accesses = Accesses::default();
    accesses.programs.insert(script.clone());

    let report = tree.inspect(accesses);

    let program = &report.programs[&script];
    assert_eq!(program.interpreter.as_ref(), Some(&inner));
    let loader = program.loader.as_ref().unwrap();
    assert!(report.opened.contains_key(loader), "{report:?}");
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
        start: "/",
        since: (i64::MAX, 0),
        outputs: BTreeSet::new(),
        changed: BTreeSet::new(),
        digest: |_| Err(io::Error::other("unreadable")),
        build: None,
    };

    inspector.file(&file);

    assert_eq!(reasons(&report), [Reason::TraceUnreadable]);
}

#[test]
fn a_path_has_a_stamp() {
    assert!(stamp(Path::new("/")).unwrap().0 > 0);
    assert!(stamp(Path::new("/nonexistent")).is_err());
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
fn a_tag_outside_the_checkout_marks_no_build_folder() {
    let tree = Tree::new();
    tree.write("cache/CACHEDIR.TAG", "x");
    let mut accesses = Accesses::default();
    accesses.opened.insert(tree.write("cache/f", "x"));

    assert_eq!(reasons(&tree.inspect(accesses)), []);
}

#[test]
fn a_started_program_has_its_digest() {
    let tree = Tree::new();
    let script = tree.write("w/s", "#!/bin/sh\n");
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
    for (program, refused) in [(special, vec![Reason::TraceUnreadable]), (script, both)] {
        let mut accesses = Accesses::default();
        accesses.programs.insert(program);

        let report = tree.inspect(accesses);

        assert_eq!(reasons(&report), refused);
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

    let device = tree.inspect(opened("/dev/kmsg"));
    assert_eq!(reasons(&device), [Reason::SpecialFile]);

    for harmless in ["/dev/null", "/dev/urandom", "/dev/fd/0", "/proc/version"] {
        let report = tree.inspect(opened(harmless));
        assert_eq!(reasons(&report), [], "{harmless}");
        assert_eq!(report.opened[harmless], None, "{harmless}");
    }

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
        start: "/",
        since: (i64::MAX, 0),
        outputs: BTreeSet::new(),
        changed: BTreeSet::new(),
        digest: |_| Err(io::Error::other("unreadable")),
        build: None,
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
