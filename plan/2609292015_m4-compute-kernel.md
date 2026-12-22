---
id: 2609292015
title: "M4: the hermetic compute kernel"
status: "🔲"
summary: >-
  A per-run SQL kernel in a resource-limited kernel worker with
  read-only, quarantine-aware access to the record.
milestone-order: 5
model: opus
depends-on: [2609292012, 2609292007]
phases:
  - n: 1
    title: "A hermetic kernel_exec in a worker process"
    status: "🔲"
  - n: 2
    title: "Limits that restart the kernel worker"
    status: "🔲"
  - n: 3
    title: "Kernel variables and the three tools"
    status: "🔲"
  - n: 4
    title: "Table functions over the record"
    status: "🔲"
  - n: 5
    title: "Capped and tainted output"
    status: "🔲"
  - n: 6
    title: "Quarantine, scope and reset"
    status: "🔲"
  - n: 7
    title: "Exit: 10M model tokens and the frozen limits"
    status: "🔲"
---
# M4: the hermetic compute kernel

## Goal

Let Claude run code over very long histories without growing the
prompt. The code gets no path to files, the network or processes.

## Context

Milestone M4. Scope: CMP-01 to CMP-07, all P1. The kernel speaks SQL,
by the S5 decision ([ADR-04](../docs/adr/ADR-04-hermetic-sql-kernel.md)),
on the core's SQLite. CMP-08 and CMP-09 are P2 and out.

Both `depends-on` plans are done.
[§12.2](../docs/srs/12-delivery-plan.md)'s execution order still puts M2,
M3 and M7 before M4. No phase below needs their open work.
`landmark_list` returns what the MCP tool returns, which is nothing until
M3 records landmarks.

Reused: the store's reads, the MCP recall tools' scope, quarantine and
recall events, and the envelope crate. The core has no worker process
and no SQL surface an agent writes to yet.

### Table functions need `unsafe`

CMP-03 asks for table functions, and its scenario reads
`FROM event_search('migration')`. In `rusqlite` 0.41.1 a table function
is a virtual table, and `VTab` and `VTabCursor` are `unsafe` traits. The
workspace forbids `unsafe` code. Only `crates/platform` is excepted.
Phase 4 needs the stakeholder's choice:

- A second excepted crate that holds only those trait implementations.
  CMP-03 stays as written. An ADR records it, and the static-analysis
  gate lists the crate. Miri cannot run SQLite's C code, so the ADR says
  what checks the crate instead.
- Scalar functions that return JSON, read through `json_each`. No
  `unsafe`, but CMP-03 and its scenario change, and the SQL gets longer.

### Paths the stakeholder approves

A new kernel crate brings a `Cargo.toml` and a `clippy.toml`. The
`rusqlite` features for the authorizer, progress handler and functions
change the root `Cargo.toml`. `CODEOWNERS` names all three.

### Questions a phase settles

- CMP-05's scenario sets the step budget, but
  [§9.4](../docs/srs/09-interfaces.md) has no setting for it. Phase 2
  chooses a test seam or raises the setting.
- One MCP server serves a run and its subagents' runs, and each run has
  its own namespace. Phase 3 chooses one kernel worker per run or one
  with a connection per run.

## Tasks

1. A hermetic worker behind `kernel_exec`: phase 1
2. Step, wall-clock and memory limits: phase 2
3. The persistent namespace and the three MCP tools: phase 3
4. Table functions, capped and tainted output, quarantine and scope:
   phases 4 to 6
5. The exit criterion and M4's initial targets: phase 7

M4 freezes two [§12.3](../docs/srs/12-delivery-plan.md) rows: CMP-05's
limits and CMP-06's output cap. Phase 7 freezes each with its evidence
and removes its † and its row.

## Execution

"Needs" names phases of this plan that merge first. Phases 2 and 3 can
run side by side, and so can phases 5 and 6. No kernel tool is offered
before its rows are enveloped and its worker is hermetic.

| Phase | Model  | Needs                        | Gate                                                                |
| ----- | ------ | ---------------------------- | ------------------------------------------------------------------- |
| 1     | opus   | none                         | `@CMP-04` passes under cucumber                                     |
| 2     | opus   | 1                            | `@CMP-05` passes under cucumber                                     |
| 3     | opus   | 1                            | `@CMP-01` and `@CMP-02` pass under cucumber                         |
| 4     | opus   | 3 and the choice on `unsafe` | `@CMP-03` passes under cucumber                                     |
| 5     | sonnet | 4                            | `@CMP-06` passes under cucumber                                     |
| 6     | opus   | 4                            | `@CMP-07` passes under cucumber                                     |
| 7     | sonnet | 2, 5, 6                      | A named end-to-end test aggregates 10M model tokens in one envelope |

## Phase 1: A hermetic kernel_exec in a worker process

The proving slice. A kernel crate, `parinn kernel-worker` and a
`kernel_exec` that runs SQL on a read-only connection under an allow-list.
Rows come back enveloped. The reach evidence admits this one program
start (ENG-16). The default limits hold from the start, so no build runs
a statement unbounded. CMP-04.

## Phase 2: Limits that restart the kernel worker

The step budget, wall-clock limit and memory limit. Exceeding one returns an
error that names it, restarts the worker, says the namespace was lost,
and is audited and counted. CMP-05.

## Phase 3: Kernel variables and the three tools

Temporary tables and views that last across calls until `kernel_reset`,
a worker restart or the run's end. `kernel_variable_list` and
`kernel_reset`. CMP-01, CMP-02.

## Phase 4: Table functions over the record

`event_search`, `event_expand`, `event_get` and `landmark_list`, plus
`regexp`, `regexp_capture` and the math and date functions, all on the
allow-list. Each call records a recall event. The namespace keeps the set
of events it read. CMP-03.

## Phase 5: Capped and tainted output

Only the last row-returning statement's rows return, cut at the cap with
a truncation marker saying that kernel variables persist. The envelope is
tainted by every event the namespace read. CMP-06.

## Phase 6: Quarantine, scope and reset

Kernel reads return what MCP recall returns. A quarantine or a purge
resets each namespace that read what it covers. CMP-07.

## Phase 7: Exit: 10M model tokens and the frozen limits

Aggregate over a 10M-model-token history without prompt growth, measure
the limits and the cap, and freeze them.

## Acceptance Criteria

- [ ] Every scenario in scope passes; none of them is still @pending
- [ ] Aggregation over histories of 10M model tokens works without
  prompt growth
- [ ] The reach evidence shows the kernel worker as the core's one
  program start, and the check fails on any other
