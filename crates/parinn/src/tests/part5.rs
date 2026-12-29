//! `parinn doctor` and `parinn doctor --fix` on a home other OS users
//! can reach (ADM-10).

use std::io;
use std::os::unix::fs::PermissionsExt;

use super::*;

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// A process whose home has its first start behind it, its store file
/// readable by other OS users.
fn loose_store() -> (Process, PathBuf) {
    let p = Process::new();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    let store = p.parinn_home().join("store.db");
    set_mode(&store, 0o644);
    (p, store)
}

/// An output that runs `on_write` with what it is given to write.
struct Watched<F: FnMut(&str) -> io::Result<()>>(F);

impl<F: FnMut(&str) -> io::Result<()>> Write for Watched<F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (self.0)(&String::from_utf8_lossy(buf))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn fix_into(p: &Process, out: &mut dyn Write) -> (u8, String) {
    let mut err = Vec::new();
    let code = p.with_context(&DEV, |ctx| {
        let args = ["doctor", "--fix"].map(str::to_owned);
        run(args, ctx, out, &mut err)
    });
    (code, String::from_utf8(err).unwrap())
}

#[test]
fn doctor_names_each_change_a_loose_home_needs_and_makes_none() {
    let (p, store) = loose_store();
    let shown = format!("chmod 0600 {}", store.display());

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!((code, out), (EXIT_FAILURE, format!("{shown}\n")));
    assert_eq!(
        err,
        "parinn doctor: the home lets other OS users in; nothing is changed, `parinn doctor \
         --fix` makes each change\n"
    );
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        format!("{}\n", json!({"changes": [shown], "commands": []}))
    );
    assert_eq!(mode_of(&store), 0o644);
}

#[test]
fn doctor_fix_shows_each_change_makes_it_and_goes_on_to_diagnose() {
    let (p, store) = loose_store();
    let shown = format!("chmod 0600 {}\n", store.display());

    let (code, out, err) = p.invoke(&["doctor", "--fix"], &DEV);

    let healthy = "no counter rose since the counters were last acknowledged\n";
    assert_eq!(
        (code, out, err),
        (EXIT_OK, format!("{shown}{healthy}"), String::new())
    );
    assert_eq!(mode_of(&store), 0o600);
    set_mode(&store, 0o644);
    let (code, out, err) = p.invoke(&["doctor", "--fix", "--json"], &DEV);
    assert_eq!(
        (code, out.as_str(), err),
        (
            EXIT_OK,
            "{\"acts_owed_audit_entry\":[],\"commands\":[],\"files_with_unfinished_entry\":[],\"purge_residue\":[],\"recovery_key\":\"kept\",\"retention_purges_owed_audit_entry\":[],\"risen\":{},\"transcript_source_unaudited\":false}\n",
            shown
        )
    );
}

#[test]
fn doctor_fix_shows_a_change_before_it_makes_it() {
    let (p, store) = loose_store();
    let mut seen = Vec::new();

    let (code, _) = fix_into(
        &p,
        &mut Watched(|text: &str| {
            seen.push((text.starts_with("chmod "), mode_of(&store)));
            Ok(())
        }),
    );

    assert_eq!(code, EXIT_OK);
    assert_eq!(seen.first(), Some(&(true, 0o644)));
    assert_eq!(seen.last(), Some(&(false, 0o600)));
}

#[test]
fn doctor_fix_makes_no_change_it_cannot_show() {
    let (p, store) = loose_store();

    let (code, err) = fix_into(
        &p,
        &mut Watched(|_: &str| Err(io::ErrorKind::BrokenPipe.into())),
    );

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.starts_with("parinn: write the output: "), "{err}");
    assert_eq!(mode_of(&store), 0o644);
}

#[test]
fn doctor_fix_reports_a_change_it_cannot_make() {
    let (p, store) = loose_store();

    // The store is replaced by a link once its change is shown.
    let (code, err) = fix_into(
        &p,
        &mut Watched(|text: &str| {
            if text.starts_with("chmod ") {
                std::fs::rename(&store, store.with_extension("moved"))?;
                std::os::unix::fs::symlink(store.with_extension("moved"), &store)?;
            }
            Ok(())
        }),
    );

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("a symbolic link inside the home"), "{err}");
    assert_eq!(mode_of(&store), 0o644);
}

#[test]
fn doctor_fix_changes_nothing_in_a_directory_that_holds_no_store() {
    let p = Process::new();
    let root = p.parinn_home();
    std::fs::create_dir_all(&root).unwrap();
    set_mode(&root, 0o755);

    for args in [&["doctor"][..], &["doctor", "--fix"]] {
        let (code, out, err) = p.invoke(args, &DEV);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{args:?}");
        assert_eq!(
            err,
            format!(
                "parinn doctor: {root}: mode 0755 lets other OS users in; the home wants \
                 owner-only permissions\nparinn doctor: {root} holds no store.db, so `parinn \
                 doctor --fix` changes nothing there\n",
                root = root.display()
            )
        );
        assert_eq!(mode_of(&root), 0o755);
    }
}

#[test]
fn doctor_fix_changes_nothing_when_it_refuses_the_home() {
    let (mut p, store) = loose_store();
    let binding = p.parinn_home().join("home.json");
    std::fs::write(&binding, r#"{"id":"home-a"}"#).unwrap();
    set_mode(&binding, 0o600);
    p.home_id = Some("home-b".into());

    let (code, out, err) = p.invoke(&["doctor", "--fix"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("does not match the home's"), "{err}");
    assert_eq!(mode_of(&store), 0o644);

    p.home_id = Some("home-a".into());
    std::os::unix::fs::symlink(&binding, p.parinn_home().join("zz-link")).unwrap();

    let (code, out, err) = p.invoke(&["doctor", "--fix"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("zz-link: a symbolic link"), "{err}");
    assert_eq!(mode_of(&store), 0o644);
}
