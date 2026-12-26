//! Live ingest's read of the lines it ingested: their tool-use ids
//! (PRV-14) and path fields (SEC-18).

use std::io;
use std::path::Path;

use audit::entry::{Counter, Kind, Occurrence};
use ingest::run::Defaults;
use serde_json::Value;
use store::Store;

use super::{Running, run_name, tool_use_ids};

impl Running {
    /// Reads the tool-use ids and checks the path fields of the lines of
    /// the transcript at `path` that ingest read since the last time.
    /// A transcript line's `cwd` never becomes an allowed root; an
    /// outside one is rejected and audited (SEC-18). `true` when
    /// `passed` cut the read short: the next one goes on from there. Until
    /// then a tool call on a line past it is answered as one whose line
    /// ingest has not read: its run is waited for, then unknown.
    pub(super) fn read_line_fields(&mut self, path: &Path, passed: &dyn Fn() -> bool) -> bool {
        let Some(from) = self.transcripts.get(path).copied() else {
            return false;
        };
        let source =
            Store::open(&self.capture.home.store()).and_then(|s| s.source(&path.to_string_lossy()));
        let read = match source {
            // One not in the store yet has no line to scan.
            Ok(source) => source.map_or(0, |s| s.position.offset),
            Err(e) => {
                self.audit_unscanned(path, &io::Error::other(e));
                return false;
            }
        };
        if read <= from {
            self.unscanned.remove(path);
            return false;
        }
        let cut = match self.scan(path, (from, read), passed) {
            Ok(cut) => cut,
            Err(e) => {
                self.audit_unscanned(path, &e);
                return false;
            }
        };
        self.unscanned.remove(path);
        self.transcripts
            .insert(path.to_path_buf(), cut.unwrap_or(read));

        cut.is_some()
    }

    /// Reads the lines of the transcript at `path` between the bytes
    /// `from` and `to`, a line at a time, until `passed` says the deadline
    /// has. Answers the byte it stopped at when lines are left; it takes
    /// one line at least, so every read gets further.
    pub(super) fn scan(
        &mut self,
        path: &Path,
        (from, to): (u64, u64),
        passed: &dyn Fn() -> bool,
    ) -> io::Result<Option<u64>> {
        let mut cut = None;
        let defaults = Defaults::of(path);
        let unread = ingest::read::each_line(path, from, to, &mut |line, end| {
            let parsed: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            if let Some(cwd) = parsed["cwd"].as_str() {
                self.resolve(Path::new(cwd));
            }
            let run = run_name(&defaults.key(&parsed));
            for id in tool_use_ids(&parsed) {
                self.capture.shared.read(id, run.clone());
            }
            cut = (end < to && passed()).then_some(end);

            cut.is_none()
        })?;
        if unread > 0 {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: "a long transcript line's structure could not be read, so it gave no tool-use ids",
            });
        }

        Ok(cut)
    }

    /// Audits, once until it reads again, a transcript whose tool-use ids
    /// could not be scanned; the next poll tries again. One gone gives
    /// none: its loss is counted where it is found (REC-08, I6).
    fn audit_unscanned(&mut self, path: &Path, e: &io::Error) {
        if e.kind() == io::ErrorKind::NotFound || !self.unscanned.insert(path.to_path_buf()) {
            return;
        }
        let why = e.to_string();
        tracing::warn!(error = why.as_str(), "scan a transcript's tool uses");
        self.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::LiveIngestFailed,
            operation: "mcp",
            detail: "a transcript's tool-use ids could not be read; the next read tries again",
        });
    }
}
