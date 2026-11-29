//! A temporary home and the `git` that runs in it, for the tests that
//! build their repositories with the real binary. Every start is
//! isolated to the home (ENG-14) and waited on up to a deadline (ENG-03);
//! the crate under test starts no program.

#![allow(dead_code, reason = "each test target uses part of it")]

use std::cell::Cell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use testkit::TempDir;

/// How long one `git` start may take.
const START: Duration = Duration::from_secs(60);

/// A temporary home, and the `git` that runs in it.
pub(crate) struct World {
    pub(crate) home: TempDir,
    clock: Cell<u64>,
}

impl World {
    /// A world, or `None` (saying why) on a machine without `git`.
    pub(crate) fn new() -> Option<Self> {
        let world = Self {
            home: TempDir::new().unwrap(),
            clock: Cell::new(1_700_000_000),
        };
        fs::create_dir_all(world.home.path().join(".out")).unwrap();
        match world.run(world.home.path(), &["--version"]) {
            Ok(_) => Some(world),
            Err(e) => {
                eprintln!("skipped: no usable git binary ({e})");
                None
            }
        }
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    /// Runs `git args` in `dir`, isolated, and returns its output.
    pub(crate) fn run(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        let tick = self.clock.get();
        self.clock.set(tick + 1);
        let out = self.home.path().join(".out").join(format!("{tick}.out"));
        let err = self.home.path().join(".out").join(format!("{tick}.err"));
        let date = format!("{tick} +0000");
        let mut command = Command::new("git");
        testkit::isolate(&mut command, self.home.path());
        command
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_CONFIG_HOME", self.home.path().join(".config"))
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .env("GIT_AUTHOR_NAME", "A")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "A")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .stdout(File::create(&out).unwrap())
            .stderr(File::create(&err).unwrap());
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let mut waited = Duration::ZERO;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if waited >= START {
                let _ = child.kill();
                return Err(format!("git {args:?} did not finish"));
            }
            std::thread::sleep(Duration::from_millis(5));
            waited += Duration::from_millis(5);
        };
        if status.success() {
            Ok(fs::read_to_string(out).unwrap())
        } else {
            let message = fs::read_to_string(err).unwrap_or_default();
            Err(format!("git {args:?} failed: {message}"))
        }
    }

    pub(crate) fn git(&self, dir: &Path, args: &[&str]) -> String {
        self.run(dir, args).unwrap_or_else(|e| panic!("{e}"))
    }

    /// A new repository whose first branch is `main`.
    pub(crate) fn init(&self, name: &str) -> PathBuf {
        let dir = self.path(name);
        fs::create_dir_all(&dir).unwrap();
        self.git(&dir, &["init", "-q", "-b", "main"]);
        dir
    }

    /// A commit changing `file` to `text`.
    pub(crate) fn commit(&self, repo: &Path, file: &str, text: &str, message: &str) {
        fs::write(repo.join(file), text).unwrap();
        self.git(repo, &["add", "-A"]);
        self.git(repo, &["commit", "-q", "-m", message]);
    }
}
