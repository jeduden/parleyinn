//! An isolated checkout and the watch program run in it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(dead_code, reason = "each test target uses its own part of the world")]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;
use testkit::TempDir;

/// A checkout, a home and a place for reports, all thrown away.
pub struct World {
    dir: TempDir,
}

/// What one run of the watch program left.
#[derive(Debug)]
pub struct Watched {
    pub report: Value,
    pub status: Option<i32>,
    pub stderr: String,
    root: String,
}

impl World {
    pub fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let world = Self { dir };
        for folder in ["checkout/.git", "checkout/data", "home", "tmp"] {
            std::fs::create_dir_all(world.dir.path().join(folder)).unwrap();
        }
        for name in [
            "open", "raw", "mmap", "statx", "access", "inherit", "static", "t1",
        ] {
            world.write(&format!("data/{name}.txt"), name);
        }
        symlink("t1.txt", world.checkout().join("data/link")).unwrap();
        world
    }

    pub fn checkout(&self) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join("checkout")
    }

    /// A path outside the checkout, in this world.
    pub fn path(&self, name: &str) -> String {
        let root = self.dir.path().canonicalize().unwrap();
        root.join(name).display().to_string()
    }

    pub fn write(&self, name: &str, text: &str) -> String {
        let path = self.checkout().join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    pub fn executable(&self, name: &str, text: &str) -> String {
        let path = self.write(name, text);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    pub fn copy(&self, from: &str, name: &str) -> String {
        let path = self.checkout().join(name);
        std::fs::copy(from, &path).unwrap();
        path.display().to_string()
    }

    /// Compiles the C `source` into the checkout and names the program.
    pub fn probe(&self, source: &str, flags: &[&str]) -> String {
        let file = self.path("tmp/probe.c");
        std::fs::write(&file, source).unwrap();
        let program = self.checkout().join("probe");
        let mut cc = Command::new("timeout");
        testkit::isolate(&mut cc, &self.dir.path().join("home"));
        let built = cc
            .args(["60", "cc"])
            .args(flags)
            .arg("-w")
            .arg("-o")
            .arg(&program)
            .arg(&file)
            .status()
            .unwrap();
        assert!(built.success(), "cc {flags:?}");
        program.display().to_string()
    }

    /// The variables a run is given: a home and a temporary folder of
    /// this world, and this process's `PATH`.
    fn variables(&self, more: &[(&str, &str)]) -> BTreeMap<String, OsString> {
        let mut variables: BTreeMap<String, OsString> = BTreeMap::from([
            ("HOME".to_owned(), self.path("home").into()),
            ("TMPDIR".to_owned(), self.path("tmp").into()),
        ]);
        variables.extend(std::env::var_os("PATH").map(|path| ("PATH".to_owned(), path)));
        variables.extend(more.iter().map(|&(k, v)| (k.to_owned(), v.into())));
        variables
    }

    /// The watch program's arguments for `check` in this checkout.
    pub fn args(&self, options: &[&str], check: &[&str]) -> Vec<String> {
        let checkout = self.checkout().display().to_string();
        let report = self.path("report.json");
        // A hung check fails the test: a later `--timeout` overrides.
        let fixed = [
            "--checkout",
            &checkout,
            "--report",
            &report,
            "--timeout",
            "60",
        ];
        fixed
            .iter()
            .chain(options)
            .chain(&["--"])
            .chain(check)
            .map(|&a| a.to_owned())
            .collect()
    }

    /// What a run that ended with `status` left.
    pub fn watched(&self, status: Option<i32>, stderr: String) -> Watched {
        let report = std::fs::read(self.path("report.json")).unwrap_or_default();
        Watched {
            report: serde_json::from_slice(&report).unwrap_or(Value::Null),
            status,
            stderr,
            root: self.checkout().display().to_string(),
        }
    }

    /// Runs the watch program in this process, handed no descriptor:
    /// this process's own belong to the test runner.
    pub fn run(&self, options: &[&str], check: &[&str], more: &[(&str, &str)]) -> Watched {
        let process = self.path("tmp/proc");
        std::fs::create_dir_all(format!("{process}/fd")).unwrap();
        let variables = self.variables(more);
        let mut terminal = Vec::new();
        let ran = watch_program::main_with(
            self.args(options, check),
            &self.checkout(),
            |name| variables.get(name).cloned(),
            Path::new(&process),
            &mut terminal,
        );
        let mut stderr = String::from_utf8_lossy(&terminal).into_owned();
        let status = match ran {
            Ok(status) => status,
            Err(e) => {
                stderr = e.to_string();
                e.status()
            }
        };
        self.watched(Some(i32::from(status)), stderr)
    }

    pub fn watch(&self, check: &[&str]) -> Watched {
        self.run(&[], check, &[])
    }
}

/// Watches `script`, keeps its file-access report to restrict to and removes it.
pub fn listed(world: &World, script: &str) -> Value {
    let watched = world.watch(&["sh", "-c", script]);
    assert_eq!(watched.status, Some(0), "{watched:?}");
    std::fs::write(world.path("earlier.json"), watched.report.to_string()).unwrap();
    std::fs::remove_file(world.path("report.json")).unwrap();
    watched.report
}

/// Whether the process `pid` ends within a minute. The kill that stopped
/// it is not waited for, and a CI machine can stall. Left alone, it must
/// run for longer, or this would show no kill.
pub fn ended(pid: &str) -> bool {
    let started = Instant::now();
    loop {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).unwrap_or_default();
        if stat.is_empty() || String::from_utf8_lossy(&stat).contains(") Z ") {
            return true;
        }
        if started.elapsed() > Duration::from_secs(60) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

impl Watched {
    fn full(&self, name: &str) -> String {
        if name.starts_with('/') {
            name.to_owned()
        } else {
            format!("{}/{name}", self.root)
        }
    }

    pub fn opened(&self, name: &str) -> bool {
        self.report["opened"].get(self.full(name)).is_some()
    }

    /// Whether the report holds `name` as an opened file with a digest.
    pub fn digested(&self, name: &str) -> bool {
        self.report["opened"][self.full(name)].is_string()
    }

    /// Whether the report holds `name` as a file of the check's own.
    pub fn own_opened(&self, name: &str) -> bool {
        let own = self.report["own"]["opened"].as_array();
        own.into_iter().flatten().any(|n| n == &self.full(name))
    }

    pub fn program(&self, name: &str) -> &Value {
        &self.report["programs"][self.full(name)]
    }

    pub fn started(&self, name: &str) -> bool {
        self.report["programs"].get(self.full(name)).is_some()
    }

    pub fn kind(&self, name: &str) -> &str {
        self.report["names"][self.full(name)]["kind"]
            .as_str()
            .unwrap_or("unnamed")
    }

    pub fn size(&self, name: &str) -> Option<u64> {
        self.report["names"][self.full(name)]["size"].as_u64()
    }

    pub fn target(&self, name: &str) -> &str {
        self.report["names"][self.full(name)]["target"]
            .as_str()
            .unwrap_or("untargeted")
    }

    pub fn folder(&self, name: &str) -> Vec<String> {
        let names = self.report["folders"][self.full(name)].as_array();
        names
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect()
    }

    /// The distinct reasons no pass may be stored, sorted.
    pub fn reasons(&self) -> Vec<String> {
        let mut reasons: Vec<String> = self.report["not_stored"]
            .as_array()
            .expect("a report")
            .iter()
            .filter_map(|r| r["reason"].as_str().map(str::to_owned))
            .collect();
        reasons.sort();
        reasons.dedup();
        reasons
    }

    pub fn complete(&self) -> bool {
        self.report["complete"].as_bool().expect("a report")
    }
}
