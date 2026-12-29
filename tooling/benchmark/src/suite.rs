//! The benchmark suite: each benchmark registered against the NFR id it
//! measures toward, and each NFR id ENG-15 names that no benchmark of
//! real code covers yet, with what it waits on.
//!
//! A benchmark measures code that exists. The MCP tools and the store
//! at scale that NFR-01..05 set targets for arrive with M1's other
//! phases, so they are declared [`AWAITING`] here rather than stood in
//! for by a benchmark of something else. [`SUITE`]'s core start-up is a
//! [`Coverage::Floor`]: a cost every hook handler pays, not a hook
//! handler. Its ingestion benchmark times `parinn ingest` over a
//! synthetic transcript in a fresh home (NFR-04). Its hook handler
//! benchmarks time each handler on a hook input over a fresh home:
//! `SessionStart` against its hook budget (NFR-02), once with nothing
//! to restore and once building a restore block from its principal's
//! pins past the quarantines the home records, `UserPromptSubmit` a
//! floor of NFR-01's target, which a store of 1M events under fleet
//! load sets. Both are timed again over a home that recorded 300 runs,
//! so a cost each run adds to a hook shows. Its planned check
//! benchmarks time `PreToolUse` and `PostToolUse` on a planned check's
//! call over a generated clone of NFR-01's 3,000 tracked files and
//! 32 MiB, each worktree match included: floors of NFR-01 too. Its
//! scale benchmark times one ingest of 50 runs, a floor of NFR-05's 50
//! runs writing at once into a store of 10M events. The ENG-15 scenario
//! stays pending until every NFR id it names has a
//! [`Coverage::Target`] benchmark.
//!
//! The CI job runs the base commit's suite and the head's. A benchmark
//! renamed or removed on the head goes into [`RETIRED`] in the same
//! change, so the gate reports it rather than failing on it as missing.

use crate::samples::valid_name;

/// How much of its requirement's target a benchmark measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// What the requirement's target names: the requirement is covered.
    Target,
    /// A cost the target's subject pays, a lower bound on it; the
    /// requirement is not covered.
    Floor,
}

/// What a benchmark's core executable runs over, made before each
/// sample and outside its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fixture {
    /// Nothing: the core starts in the benchmark's own environment.
    None,
    /// A fresh home, `HOME` and `PARINN_HOME` both inside it, holding one
    /// transcript of this many lines under its transcript roots, taken
    /// from a recorded Claude Code transcript.
    Transcript { lines: usize },
    /// A fresh home holding one transcript of [`HOOK_LINES`] lines, as
    /// [`Fixture::Transcript`] does, and on the core's stdin the hook
    /// input of the hook this names, in Claude Code 2.1.296's recorded
    /// shape, naming that transcript.
    HookInput { hook: &'static str },
    /// A fresh home as for [`Fixture::HookInput`], the hook input
    /// `SessionStart`'s, holding a copy of the ParleyInn home of a
    /// principal who added `pins` pins, edited each once and recorded
    /// `quarantines` quarantines, one of them covering every edit. The
    /// copied home is made once, at a pseudo-terminal, and shared.
    RestoreBlock { pins: usize, quarantines: usize },
    /// A fresh home as for [`Fixture::HookInput`], the hook input
    /// `SessionStart`'s, holding a copy of the ParleyInn home of a
    /// principal whose run joined `rooms` rooms (LANE-23), `pins` pins
    /// shared out among them. The copied home is made once, at a
    /// pseudo-terminal beside the run's MCP server, and shared.
    JoinedRooms { rooms: usize, pins: usize },
    /// A fresh home as for [`Fixture::HookInput`], the hook input
    /// `hook`'s, holding a copy of the ParleyInn home of a node that
    /// recorded `runs` runs of `lines` lines each. The copied home is
    /// made once and shared.
    RecordedRuns {
        hook: &'static str,
        runs: usize,
        lines: usize,
    },
    /// A fresh home as for [`Fixture::Transcript`], prepared by running
    /// the core with `prepare`, outside the time. The core under test
    /// then reads the recall requests of [`crate::fixture::SEARCH_REQUESTS`]
    /// on its standard input.
    Search {
        lines: usize,
        prepare: &'static [&'static str],
    },
    /// A fresh home holding one transcript of [`HOOK_LINES`] lines whose
    /// run's worktree is a generated clone of `files` tracked files of
    /// `bytes` in all, its default branch listing one check, bound as a
    /// harness session's would be; on the core's stdin the hook input of
    /// `hook`, `PreToolUse` or `PostToolUse`, on that planned check's
    /// `Bash` call (REC-27). The clone is made once and shared.
    PlannedCheck {
        hook: &'static str,
        files: usize,
        bytes: u64,
    },
    /// A fresh home as for [`Fixture::Transcript`], holding `runs`
    /// transcripts of `lines` lines each, every one its own harness
    /// session, so an ingest records `runs` runs.
    Runs { runs: usize, lines: usize },
}

/// The lines the transcript a hook handler's benchmark names holds.
pub const HOOK_LINES: usize = 200;

/// One benchmark of the suite. Every benchmark today starts the core
/// executable with `args` and times it until it exits; a benchmark that
/// calls into a crate in-process joins with the crate it measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Benchmark {
    /// Its name in the samples file and the gate's report.
    pub name: &'static str,
    /// The NFR id it measures toward.
    pub requirement: &'static str,
    pub coverage: Coverage,
    /// What it measures, in words a reader of the report checks it by.
    pub measures: &'static str,
    /// The core executable's arguments.
    pub args: &'static [&'static str],
    /// What the core runs over.
    pub fixture: Fixture,
}

/// An NFR id ENG-15 names that no benchmark of real code covers yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Awaiting {
    pub requirement: &'static str,
    /// What the benchmark waits on.
    pub on: &'static str,
}

/// The tracked files of a planned check's generated worktree: NFR-01's
/// 3,000.
pub const PLANNED_FILES: usize = 3_000;

/// The bytes of those files: NFR-01's 32 MiB.
pub const PLANNED_BYTES: u64 = 32 << 20;

/// The pins the restore block's benchmark restores: as many of its
/// texts as the default pin budget of 1,000 model tokens holds.
pub const RESTORE_PINS: usize = 24;

/// The quarantines its home records, as many as NFR-05's concurrent
/// runs.
pub const RESTORE_QUARANTINES: usize = 50;

/// The rooms the run joined in the joined rooms' benchmark: enough that a
/// cost each join adds to a restore block shows, few enough to join
/// within a CI shard's time.
pub const JOINED_ROOMS: usize = 8;

/// The runs recorded in the home a hook handler's benchmark over many
/// runs copies: enough that a cost each run adds to a hook shows, few
/// enough to record and copy within a CI shard's time.
pub const RECORDED_RUNS: usize = 300;

/// The lines each of those runs' transcripts holds.
pub const RECORDED_LINES: usize = 3;

/// The lines the ingestion benchmark's transcript holds.
pub const INGEST_LINES: usize = 2_000;

/// The events the search benchmark's store holds.
pub const SEARCH_LINES: usize = 2_000;

/// The runs the scale benchmark's home holds, as many as NFR-05's
/// concurrent runs.
pub const SCALE_RUNS: usize = 50;

/// The lines each of those runs' transcripts holds: few, so the sample
/// times what 50 runs cost the store beyond their lines.
pub const SCALE_LINES: usize = 10;

/// The suite.
pub const SUITE: [Benchmark; 13] = [
    Benchmark {
        name: "core_start_up",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "the core executable started with `version` until it exits: \
                   the process start every hook handler pays before its own work, \
                   not a hook handler",
        args: &["version"],
        fixture: Fixture::None,
    },
    Benchmark {
        name: "ingest_transcript",
        requirement: "NFR-04",
        coverage: Coverage::Target,
        measures: "`parinn ingest --all` over one transcript of 2,000 recorded Claude Code \
                   lines in a fresh home, until it exits: ingestion's events per second",
        args: &["ingest", "--all"],
        fixture: Fixture::Transcript {
            lines: INGEST_LINES,
        },
    },
    Benchmark {
        name: "hook_session_start",
        requirement: "NFR-02",
        coverage: Coverage::Target,
        measures: "`parinn hook SessionStart` on a recorded-shape hook input in a fresh home, \
                   until it exits: the handler holding its session binding at the \
                   transcript's ingest marker, against its 150 ms hook budget",
        args: &["hook", "SessionStart"],
        fixture: Fixture::HookInput {
            hook: "SessionStart",
        },
    },
    Benchmark {
        name: "hook_session_start_restore_block",
        requirement: "NFR-02",
        coverage: Coverage::Target,
        measures: "`parinn hook SessionStart` on a recorded-shape hook input in a home whose \
                   principal added 24 pins, edited each once and recorded 50 quarantines, one \
                   of them covering every pin's newest version, until it exits: the handler \
                   holding its session binding, deriving the qualifying pins and building the \
                   restore block that holds each pin's first version, against its 150 ms hook \
                   budget",
        args: &["hook", "SessionStart"],
        fixture: Fixture::RestoreBlock {
            pins: RESTORE_PINS,
            quarantines: RESTORE_QUARANTINES,
        },
    },
    Benchmark {
        name: "hook_session_start_joined_rooms",
        requirement: "NFR-02",
        coverage: Coverage::Target,
        measures: "`parinn hook SessionStart` on a recorded-shape hook input of a run that \
                   joined 8 rooms holding 24 pins, until it exits: the handler reading each \
                   join and the ask it is on, and building the restore block that holds each \
                   room's pins, against its 150 ms hook budget",
        args: &["hook", "SessionStart"],
        fixture: Fixture::JoinedRooms {
            rooms: JOINED_ROOMS,
            pins: RESTORE_PINS,
        },
    },
    Benchmark {
        name: "hook_session_end",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "`parinn hook SessionEnd` on a recorded-shape hook input in a fresh home, \
                   until it exits: the handler holding the harness session's end \
                   observation with its hook order, on a fresh home rather than a store \
                   of 1M events under fleet load",
        args: &["hook", "SessionEnd"],
        fixture: Fixture::HookInput { hook: "SessionEnd" },
    },
    Benchmark {
        name: "hook_user_prompt_submit",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "`parinn hook UserPromptSubmit` on a recorded-shape hook input in a fresh \
                   home, until it exits: the handler keeping its prompt commitment, on a \
                   fresh home rather than a store of 1M events under fleet load",
        args: &["hook", "UserPromptSubmit"],
        fixture: Fixture::HookInput {
            hook: "UserPromptSubmit",
        },
    },
    Benchmark {
        name: "hook_pre_tool_use_planned_check",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "`parinn hook PreToolUse` on a planned check's `Bash` call in a fresh home \
                   whose run is bound to a generated clone of 3,000 tracked files and 32 MiB, \
                   until it exits: the worktree match (REC-27) included, on a fresh home rather \
                   than a store of 1M events under fleet load",
        args: &["hook", "PreToolUse"],
        fixture: Fixture::PlannedCheck {
            hook: "PreToolUse",
            files: PLANNED_FILES,
            bytes: PLANNED_BYTES,
        },
    },
    Benchmark {
        name: "hook_post_tool_use_planned_check",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "`parinn hook PostToolUse` on a planned check's `Bash` call in a fresh home \
                   whose run is bound to a generated clone of 3,000 tracked files and 32 MiB, \
                   until it exits: the worktree match (REC-27) included, on a fresh home rather \
                   than a store of 1M events under fleet load",
        args: &["hook", "PostToolUse"],
        fixture: Fixture::PlannedCheck {
            hook: "PostToolUse",
            files: PLANNED_FILES,
            bytes: PLANNED_BYTES,
        },
    },
    Benchmark {
        name: "hook_session_start_many_runs",
        requirement: "NFR-02",
        coverage: Coverage::Target,
        measures: "`parinn hook SessionStart` on a recorded-shape hook input in a home that \
                   recorded 300 runs of 3 lines, until it exits: what the runs a node \
                   recorded add to the handler, against its 150 ms hook budget",
        args: &["hook", "SessionStart"],
        fixture: Fixture::RecordedRuns {
            hook: "SessionStart",
            runs: RECORDED_RUNS,
            lines: RECORDED_LINES,
        },
    },
    Benchmark {
        name: "hook_user_prompt_submit_many_runs",
        requirement: "NFR-01",
        coverage: Coverage::Floor,
        measures: "`parinn hook UserPromptSubmit` on a recorded-shape hook input in a home that \
                   recorded 300 runs of 3 lines, until it exits: what the runs a node recorded \
                   add to the handler, on a store far below 1M events under fleet load",
        args: &["hook", "UserPromptSubmit"],
        fixture: Fixture::RecordedRuns {
            hook: "UserPromptSubmit",
            runs: RECORDED_RUNS,
            lines: RECORDED_LINES,
        },
    },
    Benchmark {
        name: "search_events",
        requirement: "NFR-03",
        coverage: Coverage::Target,
        measures: "`parinn mcp` answering one `event_search` for a common word over a store \
                   of 2,000 ingested Claude Code lines, until its input closes: a search \
                   ranking the newest 2,000 matches, with the process start it pays",
        args: &["mcp"],
        fixture: Fixture::Search {
            lines: SEARCH_LINES,
            prepare: &["ingest", "--all"],
        },
    },
    Benchmark {
        name: "ingest_fifty_runs",
        requirement: "NFR-05",
        coverage: Coverage::Floor,
        measures: "`parinn ingest --all` over 50 transcripts of 10 recorded Claude Code lines \
                   in a fresh home, each its own run, until it exits: the store taking 50 \
                   runs' writers, a floor of NFR-05's 50 runs writing at once into a store of \
                   10M events",
        args: &["ingest", "--all"],
        fixture: Fixture::Runs {
            runs: SCALE_RUNS,
            lines: SCALE_LINES,
        },
    },
];

/// The NFR ids ENG-15 names that have no benchmark of real code yet.
pub const AWAITING: [Awaiting; 2] = [
    Awaiting {
        requirement: "NFR-01",
        on: "the hook handlers timed on a store of 1M events with the room view open and \
             ten harnesses writing (plans 2609292012 and M7's)",
    },
    Awaiting {
        requirement: "NFR-05",
        on: "the store at 10M events, 100 GiB of payloads and 50 runs writing at once on the \
             reference hardware, beyond a CI runner's budget; ENG-09's nightly soak appends \
             1M events from 50 writers",
    },
];

/// The benchmarks the suite no longer runs, by the name the base's
/// suite gave them.
pub const RETIRED: [&str; 0] = [];

/// The problems with `suite`: a name the samples file cannot carry, or
/// one used twice, or one also retired.
#[must_use]
pub fn problems(suite: &[Benchmark], retired: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    for (i, b) in suite.iter().enumerate() {
        if !valid_name(b.name) {
            problems.push(format!(
                "benchmark {:?} is not lowercase letters, digits and underscores",
                b.name
            ));
        }
        if suite[..i].iter().any(|earlier| earlier.name == b.name) {
            problems.push(format!("benchmark {} is registered twice", b.name));
        }
        if retired.contains(&b.name) {
            problems.push(format!("benchmark {} is registered and retired", b.name));
        }
    }

    problems
}

#[cfg(test)]
mod tests;
