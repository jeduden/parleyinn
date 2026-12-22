//! `scripts/apt-install.sh`, which CI installs its pinned apt packages
//! with, run as a process over stand-ins for `sudo`, `apt-get`, `dpkg`
//! and `dpkg-query`, so no package and no mirror is touched.

#![cfg(target_os = "linux")]
#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use testkit::TempDir;

const PIN: &str = "clang-18=1:18.1.3-1ubuntu1";

fn stand_in(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs the script on `PIN` where `dpkg-query` answers `status` and
/// `apt-get update` exits with `update`. Gives what it printed and each
/// `apt-get` command it ran.
fn apt_install(status: &str, update: u8) -> (Output, String) {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("apt-get.log");
    stand_in(dir.path(), "sudo", r#"exec "$@""#);
    stand_in(dir.path(), "dpkg", "exit 0");
    stand_in(dir.path(), "dpkg-query", &format!("printf '{status}'"));
    stand_in(
        dir.path(),
        "apt-get",
        &format!(
            r#"echo "$*" >> "{}"; case "$*" in *update*) exit {update};; esac"#,
            log.display()
        ),
    );
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/apt-install.sh");
    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap()
    );
    let out = Command::new("bash")
        .arg(script)
        .arg(PIN)
        .env("PATH", path)
        .env_remove("APT_CACHE")
        .env_remove("GITHUB_STEP_SUMMARY")
        .output()
        .unwrap();

    (out, fs::read_to_string(log).unwrap_or_default())
}

#[test]
fn a_pin_the_runner_already_holds_installs_without_a_mirror() {
    let (out, ran) = apt_install("installed 1:18.1.3-1ubuntu1", 100);

    assert!(out.status.success(), "{out:?}");
    assert_eq!(ran, "");
    assert!(String::from_utf8_lossy(&out.stdout).contains("already installed"));
}

#[test]
fn another_version_of_a_pinned_package_is_installed_over() {
    let (out, ran) = apt_install("installed 1:18.1.3-1", 0);

    assert!(out.status.success(), "{out:?}");
    assert!(
        ran.contains(&format!("--no-install-recommends {PIN}")),
        "{ran}"
    );
}

#[test]
fn an_update_that_fails_still_tries_the_install_with_the_lists_at_hand() {
    let (out, ran) = apt_install("not-installed ", 100);

    assert!(out.status.success(), "{out:?}");
    assert!(
        ran.contains(&format!("--no-install-recommends {PIN}")),
        "{ran}"
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("::warning::apt-get update failed"));
}
