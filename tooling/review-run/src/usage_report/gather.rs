//! The runs, read from the logs under `review/logs/`: each log is one
//! run, an attempt of an agent, a specialist's part or both. What each
//! was handed and read is sized from the work directory's files.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path};

use review_eval::component::{Kind, kind_of};
use review_eval::log::{self, RunLog, Usage};

use super::{FileUse, Handed, ModelUse, RunUse};
use crate::reading::diff_file;
use crate::{LOGS, REPORTS};

/// Where the review bundle is, under the work directory.
pub const BUNDLE: &str = "review/bundle.md";
/// Where a specialist's context is, before its name.
const CONTEXT: &str = "review/context";
/// The run list, whose first line holds the review's start and end.
const AGENT_RUNS: &str = "review/agent-runs.jsonl";

/// What a log's file name says: the agent, its part, its attempt.
#[derive(Debug, PartialEq, Eq)]
pub struct Stem {
    pub agent: String,
    pub part: Option<usize>,
    pub attempt: String,
}

/// Reads `<name>[.<part>][.first|.second|.asked|.skipped].jsonl`; none for any other
/// file name.
#[must_use]
pub fn stem(file: &str) -> Option<Stem> {
    let rest = file.strip_suffix(".jsonl")?;
    let (rest, attempt) = [
        "first",
        "second",
        crate::restate::ASKED,
        crate::skipped::SKIPPED,
    ]
    .iter()
    .find_map(|a| rest.strip_suffix(&format!(".{a}")).map(|r| (r, *a)))
    .unwrap_or((rest, "final"));
    let (agent, part) = match rest.rsplit_once('.') {
        Some((agent, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            (agent, n.parse().ok())
        }
        _ => (rest, None),
    };
    (!agent.is_empty()).then(|| Stem {
        agent: agent.to_owned(),
        part,
        attempt: attempt.to_owned(),
    })
}

/// Every run the logs hold, in file order; a log that does not read is
/// a note.
pub fn runs(workdir: &Path, notes: &mut Vec<String>) -> Vec<RunUse> {
    let dir = workdir.join(LOGS);
    let Ok(entries) = fs::read_dir(&dir) else {
        notes.push(format!("no run logs under {}", dir.display()));
        return Vec::new();
    };
    let mut files = super::names(
        entries.map(|e| e.map(|e| e.file_name())),
        &dir.display().to_string(),
        notes,
    );
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let Some(stem) = stem(&file) else { continue };
        match fs::read(dir.join(&file)) {
            Ok(bytes) => {
                let log = log::parse(&String::from_utf8_lossy(&bytes));
                out.push(run_of(workdir, stem, &log, notes));
            }
            Err(e) => notes.push(format!("read {file}: {e}")),
        }
    }

    out
}

/// One run's usage over `log`.
fn run_of(workdir: &Path, stem: Stem, log: &RunLog, notes: &mut Vec<String>) -> RunUse {
    let kind = kind_of(&stem.agent);
    let files = files_of(workdir, log, notes);
    let outside = files
        .iter()
        .filter(|f| inside(&f.path, &log.cwd, workdir).is_none())
        .count();
    if outside > 0 {
        notes.push(format!(
            "{}: {outside} path(s) read or searched outside the work directory, counted as 0 bytes",
            super::quoted(&stem.agent)
        ));
    }
    RunUse {
        tier: tier(kind).to_owned(),
        // The question on a line's form is handed that line, none of these.
        handed: if stem.attempt == crate::restate::ASKED {
            Handed::default()
        } else {
            handed(workdir, &stem, kind, &files, notes)
        },
        agent: stem.agent,
        part: stem.part,
        attempt: stem.attempt,
        model: model_of(log),
        turns: log.turns,
        duration_ms: log.duration_ms,
        outcome: log.subtype.clone(),
        cost_usd: log.cost,
        models: log.usage.iter().map(|(m, u)| model_use(m, u)).collect(),
        files,
    }
}

/// The model the run's main thread first ran on; a run whose log shows
/// no call names the first model its result's usage holds.
fn model_of(log: &RunLog) -> String {
    if log.resolved_model.is_empty() {
        log.usage.keys().next().cloned().unwrap_or_default()
    } else {
        log.resolved_model.clone()
    }
}

/// The tier's name.
fn tier(kind: Kind) -> &'static str {
    match kind {
        Kind::Specialist => "specialist",
        Kind::Generalist => "generalist",
        Kind::Consultant => "consultant",
    }
}

/// One model's usage as the report keeps it.
fn model_use(model: &str, u: &Usage) -> ModelUse {
    let mut m = ModelUse {
        model: model.to_owned(),
        calls: u.calls,
        input_tokens: u.fresh,
        output_tokens: u.output,
        cache_read_input_tokens: u.cache_read,
        cache_creation_input_tokens: u.cache_write,
        cache_creation_ephemeral_5m_input_tokens: u.cache_write_5m,
        cache_creation_ephemeral_1h_input_tokens: u.cache_write_1h,
        cost_usd: u.cost,
        ..ModelUse::default()
    };
    m.class_cost = m.share_cost();

    m
}

/// `path` as the work directory holds it: a relative path as it is, less
/// a leading `./`; an absolute one less the run's directory; none for a
/// path outside the tree or one that climbs out of it.
fn inside(path: &str, cwd: &str, workdir: &Path) -> Option<String> {
    let rel = if path.starts_with('/') {
        let root = if cwd.is_empty() {
            workdir.to_string_lossy().into_owned()
        } else {
            cwd.to_owned()
        };
        path.strip_prefix(&format!("{}/", root.trim_end_matches('/')))?
    } else {
        path.strip_prefix("./").unwrap_or(path)
    };
    let plain = Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    (plain && !rel.is_empty()).then(|| rel.to_owned())
}

/// The size of the regular file at `rel` under the work directory; 0
/// for a directory or a file that is gone, and for a file whose size
/// cannot be read, which is a note, so the bytes shown are never
/// understated unsaid.
fn size(workdir: &Path, rel: &str, notes: &mut Vec<String>) -> u64 {
    match fs::metadata(workdir.join(rel)) {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => 0,
        Err(e) if e.kind() == ErrorKind::NotFound => 0,
        Err(e) => {
            notes.push(format!(
                "size of {} unread, counted as 0 bytes: {e}",
                super::quoted(rel)
            ));
            0
        }
    }
}

/// The files the run read and searched, each once with its count, the
/// most used first.
fn files_of(workdir: &Path, log: &RunLog, notes: &mut Vec<String>) -> Vec<FileUse> {
    let mut counts: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    for r in &log.reads {
        *counts.entry(("read", r.path.as_str())).or_default() += 1;
    }
    for s in &log.searches {
        *counts.entry(("search", s.path.as_str())).or_default() += 1;
    }
    let mut files: Vec<FileUse> = counts
        .into_iter()
        .map(|((tool, path), count)| FileUse {
            path: path.to_owned(),
            tool: tool.to_owned(),
            count,
            bytes: inside(path, &log.cwd, workdir).map_or(0, |rel| size(workdir, &rel, notes)),
        })
        .collect();
    files.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.path.cmp(&b.path)));

    files
}

/// What the agent was handed: its context, its diff, the bundle for a
/// generalist and the reports its log shows it read.
fn handed(
    workdir: &Path,
    stem: &Stem,
    kind: Kind,
    files: &[FileUse],
    notes: &mut Vec<String>,
) -> Handed {
    let mut own = |rel: String| size(workdir, &rel, notes);
    let diff = match stem.part {
        Some(n) => diff_file(&format!("{}.{n}", stem.agent)),
        None => diff_file(&stem.agent),
    };
    let generalist = kind == Kind::Generalist;
    let reports = format!("{REPORTS}/");
    let read: Vec<&FileUse> = files
        .iter()
        .filter(|f| f.tool == "read" && f.path.contains(&reports))
        .collect();
    Handed {
        context_bytes: own(format!("{CONTEXT}/{}.md", stem.agent)),
        diff_bytes: own(diff),
        bundle_bytes: if generalist {
            own(BUNDLE.to_owned())
        } else {
            0
        },
        reports_bytes: read.iter().map(|f| f.bytes).sum(),
    }
}

/// From the first run's start to the last one's end, from the run
/// list's header; none, and a note saying why, when it does not read,
/// is no header or names no times in order (I6).
#[must_use]
pub fn wall_ms(workdir: &Path, notes: &mut Vec<String>) -> Option<u64> {
    let path = workdir.join(AGENT_RUNS);
    let wall = fs::read_to_string(&path)
        .map_err(|e| format!("read {AGENT_RUNS}: {e}"))
        .and_then(|text| {
            let first = text.lines().next().ok_or("it is empty")?;
            let header: serde_json::Value =
                serde_json::from_str(first).map_err(|e| format!("its header: {e}"))?;
            let at = |key: &str| header["review"][key].as_u64();
            let (start, end) = (at("started"), at("finished"));
            start
                .zip(end)
                .and_then(|(s, f)| f.checked_sub(s))
                .ok_or_else(|| "its header names no start before its end".to_owned())
        });
    match wall {
        Ok(ms) => Some(ms),
        Err(why) => {
            notes.push(format!("wall time unknown: {why}"));
            None
        }
    }
}

#[cfg(test)]
mod tests;
