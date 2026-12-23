//! An isolated checkout and the watch program run in it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
// Each test target uses its own part of the world.
#![allow(dead_code)]

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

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
        let built = Command::new("cc")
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

    /// The watch program behind a shell that first closes every
    /// descriptor the test runner handed down, then applies `redirect`.
    pub fn command(&self, redirect: &str, options: &[&str], check: &[&str]) -> Command {
        // A CI runner hands descriptors far above 9 down.
        let script = format!(
            "for f in /proc/$$/fd/*; do n=${{f##*/}}; [ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done\n\
             exec \"$0\" \"$@\" {redirect}"
        );
        let mut command = Command::new("bash");
        command
            .arg("-c")
            .arg(script)
            .arg(env!("CARGO_BIN_EXE_watch-program"))
            .args(["--checkout", &self.checkout().display().to_string()])
            .args(["--report", &self.path("report.json")])
            .args(options)
            .arg("--")
            .args(check);
        testkit::isolate(&mut command, &self.dir.path().join("home"));
        command.current_dir(self.checkout());
        command.env_remove("CARGO_TARGET_DIR");
        command.env("TMPDIR", self.path("tmp"));
        command
    }

    pub fn run(&self, mut command: Command) -> Watched {
        let output = command.output().unwrap();
        let report = std::fs::read(self.path("report.json")).unwrap_or_default();
        Watched {
            report: serde_json::from_slice(&report).unwrap_or(Value::Null),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            root: self.checkout().display().to_string(),
        }
    }

    pub fn watch(&self, check: &[&str]) -> Watched {
        self.run(self.command("", &[], check))
    }

    pub fn watch_with_descriptor_3(&self, file: &str, check: &[&str]) -> Watched {
        self.run(self.command(&format!("3<{file}"), &[], check))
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
