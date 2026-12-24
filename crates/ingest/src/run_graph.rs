//! What a harness session's logs say of its runs (LMK-01), taken in one
//! event at a time and in any order of writers, so it ends in the same
//! place however its events arrived (I10). It notes each run whose end a
//! new event can change, and nothing else is looked at again. Nothing
//! here reads a file, a clock or randomness.

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Address, WriterId};

use crate::event_marks::{Answer, Instant, Marks, Observation};
use crate::run::RunKey;
use crate::run_end::Cause;

/// Where a line comes in the order LMK-01 puts a harness session's lines
/// in: by the instant its timestamp names, one with none first, then by
/// its line number, then by its address.
type Order = (Option<Instant>, Option<u64>, Address);

/// A line of a parent's run that reports a subagent's run, continues
/// it, or ends a call.
#[derive(Debug)]
struct Mention {
    address: Address,
    at: Option<Instant>,
    line: Option<u64>,
}

impl Mention {
    fn order(&self) -> Order {
        (self.at, self.line, self.address)
    }
}

/// What a tool result of the run `run` says of its call.
#[derive(Debug)]
struct Said {
    run: RunKey,
    mention: Mention,
    answer: Answer,
}

/// What one writer holds of the run its log ends in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Held {
    /// The latest line number in the writer's log.
    pub(crate) latest: u64,
    /// The writer's last event.
    pub(crate) last: Address,
}

/// The runs of one harness session.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    /// The writers whose logs end in each run.
    held: BTreeMap<RunKey, BTreeMap<WriterId, Held>>,
    /// The hook order of the latest start observation of the harness
    /// session, the highest there is once one keeps none: nothing shows
    /// which end that one comes before.
    started: Option<u64>,
    /// The hook order of its latest end observation; one that keeps none
    /// ends nothing.
    ended: Option<u64>,
    /// The calls that started or continued each subagent's run, and
    /// whether each continued it.
    calls_of: BTreeMap<RunKey, BTreeSet<(String, bool)>>,
    /// The calls an `Agent` tool call made (REC-02).
    agent_calls: BTreeSet<String>,
    /// The results naming a subagent's agent id whose call no line read
    /// yet shows to be an `Agent` call, by call: no other tool's result
    /// says anything of a subagent but that the harness continued it.
    unmade: BTreeMap<String, Vec<Said>>,
    /// The subagent runs each call started or continued.
    called: BTreeMap<String, BTreeSet<RunKey>>,
    /// The calls whose tool results claim each subagent's run by its
    /// agent id (REC-02).
    claims: BTreeMap<RunKey, BTreeSet<String>>,
    /// Each run's calls run in the background, with the order of the line
    /// that says so.
    background: BTreeMap<RunKey, BTreeSet<(String, Order)>>,
    /// The runs each call runs in the background of.
    holders: BTreeMap<String, BTreeSet<RunKey>>,
    /// Each run's subagent runs.
    subagent_runs: BTreeMap<RunKey, BTreeSet<RunKey>>,
    /// The runs each run is a subagent run of.
    parents: BTreeMap<RunKey, BTreeSet<RunKey>>,
    /// Each background-end line, by the call it ends.
    completions: BTreeMap<String, Vec<Mention>>,
    /// Each foreground report of a subagent's run.
    reports: BTreeMap<RunKey, Vec<Mention>>,
    /// Each continuation of a subagent's run.
    continuations: BTreeMap<RunKey, Vec<Mention>>,
    /// The runs whose end may have changed since they were last looked
    /// at, or waits to be found again.
    changed: BTreeSet<RunKey>,
}

impl Graph {
    /// Takes in what the log of `writer`, which ends in `run`, now holds
    /// of it.
    pub(crate) fn hold(&mut self, run: &RunKey, writer: WriterId, held: Held) {
        self.changed.insert(run.clone());
        self.held
            .entry(run.clone())
            .or_default()
            .insert(writer, held);
    }

    /// Drops what the log of `writer` held of `run`, which it no longer
    /// ends in.
    pub(crate) fn leave(&mut self, run: &RunKey, writer: WriterId) {
        self.changed.insert(run.clone());
        self.held.entry(run.clone()).or_default().remove(&writer);
    }

    /// Takes in a start or end observation of the harness session, which
    /// bears on each of its runs where it is what ends it.
    pub(crate) fn observed(&mut self, observed: &Observation) {
        let was_ended = self.ended();
        if observed.start {
            let order = observed.hook_order.unwrap_or(u64::MAX);
            self.started = self.started.max(Some(order));
        } else {
            self.ended = self.ended.max(observed.hook_order);
        }
        if !was_ended && self.ended() {
            self.changed.extend(self.held.keys().cloned());
        }
    }

    /// Takes in what the event at `address`, of `run`, says.
    pub(crate) fn event(&mut self, run: &RunKey, address: Address, marks: &Marks) {
        let mention = || Mention {
            address,
            at: marks.at,
            line: marks.line,
        };
        if let Some(call) = &marks.ended_call {
            self.completions
                .entry(call.clone())
                .or_default()
                .push(mention());
            let subagents = self.called.get(call).into_iter().flatten();
            self.changed.extend(subagents.cloned());
            let holders = self.holders.get(call).cloned().unwrap_or_default();
            for holder in &holders {
                self.change_up(holder);
            }
        }
        for call in &marks.subagent_calls {
            self.agent_calls.insert(call.clone());
            for said in self.unmade.remove(call).into_iter().flatten() {
                self.answered(said);
            }
        }
        let Some(answer) = &marks.answer else {
            return;
        };
        let said = Said {
            run: run.clone(),
            mention: mention(),
            answer: answer.clone(),
        };
        match answer {
            Answer::Report { call, .. }
            | Answer::Started {
                call,
                continued: false,
                ..
            } if !self.agent_calls.contains(call) => {
                self.unmade.entry(call.clone()).or_default().push(said);
            }
            _ => self.answered(said),
        }
    }

    fn answered(&mut self, said: Said) {
        let Said {
            run,
            mention,
            answer,
        } = said;
        let subagent = |agent: String| RunKey {
            agent_id: Some(agent),
            harness_session: run.harness_session.clone(),
        };
        match answer {
            Answer::Report { call, agent } => {
                let subagent = subagent(agent);
                self.claim(&subagent, &call);
                self.below(&run, &subagent);
                self.reports.entry(subagent).or_default().push(mention);
            }
            Answer::Started {
                call,
                agent,
                continued,
            } => {
                let subagent = subagent(agent);
                self.below(&run, &subagent);
                self.calls_of
                    .entry(subagent.clone())
                    .or_default()
                    .insert((call.clone(), continued));
                self.called
                    .entry(call.clone())
                    .or_default()
                    .insert(subagent.clone());
                // It is a claim on the agent id too (REC-02). A
                // continuing call orders nothing (LMK-01), so it keeps
                // no run from ending.
                self.claim(&subagent, &call);
                if continued {
                    self.continuations
                        .entry(subagent)
                        .or_default()
                        .push(mention);
                } else {
                    self.in_background(&run, &call, mention.order());
                }
            }
            Answer::Background { call } => {
                self.in_background(&run, &call, mention.order());
            }
        }
    }

    fn claim(&mut self, subagent: &RunKey, call: &str) {
        self.claims
            .entry(subagent.clone())
            .or_default()
            .insert(call.to_owned());
    }

    /// `subagent` is a subagent run of `run`; both may end otherwise now.
    fn below(&mut self, run: &RunKey, subagent: &RunKey) {
        self.subagent_runs
            .entry(run.clone())
            .or_default()
            .insert(subagent.clone());
        self.parents
            .entry(subagent.clone())
            .or_default()
            .insert(run.clone());
        self.changed.insert(subagent.clone());
        self.change_up(run);
    }

    fn in_background(&mut self, run: &RunKey, call: &str, answered: Order) {
        self.background
            .entry(run.clone())
            .or_default()
            .insert((call.to_owned(), answered));
        self.holders
            .entry(call.to_owned())
            .or_default()
            .insert(run.clone());
        self.change_up(run);
    }

    /// Notes `run` and each run above it, whose end a call in `run`'s
    /// background bears on. A run is seen once, however the record links
    /// them.
    fn change_up(&mut self, run: &RunKey) {
        let mut seen = BTreeSet::new();
        let mut next = vec![run.clone()];
        while let Some(run) = next.pop() {
            if seen.insert(run.clone()) {
                next.extend(self.parents.get(&run).into_iter().flatten().cloned());
            }
        }
        self.changed.extend(seen);
    }

    /// The runs noted since they were last [settled](Self::settle).
    pub(crate) fn changed(&self) -> impl Iterator<Item = &RunKey> {
        self.changed.iter()
    }

    /// Forgets the noted runs but those whose end `waits`: no other has
    /// an end due until it changes.
    pub(crate) fn settle(&mut self, waits: impl Fn(&RunKey) -> bool) {
        self.changed.retain(waits);
    }

    /// The run's last event: that of its writer holding its latest line.
    pub(crate) fn last(&self, run: &RunKey) -> Option<Address> {
        self.held
            .get(run)?
            .values()
            .max_by_key(|h| (h.latest, h.last))
            .map(|h| h.last)
    }

    /// Whether the harness session has ended: its latest end observation
    /// follows each start observation of it in hook order (REC-28).
    pub(crate) fn ended(&self) -> bool {
        self.ended > self.started
    }

    /// Whether `run`, or a run below it, ran a call in the background at
    /// the line whose order is `at`. A run is seen once, however the
    /// record links them, and no depth of runs grows the stack.
    fn running(&self, run: &RunKey, at: Order) -> bool {
        let mut seen = BTreeSet::new();
        let mut next = vec![run];
        while let Some(run) = next.pop() {
            if !seen.insert(run) {
                continue;
            }
            let open = self
                .background
                .get(run)
                .into_iter()
                .flatten()
                .any(|(call, answered)| {
                    *answered <= at
                        && !self
                            .completions
                            .get(call)
                            .into_iter()
                            .flatten()
                            .any(|end| end.order() <= at)
                });
            if open {
                return true;
            }
            next.extend(self.subagent_runs.get(run).into_iter().flatten());
        }

        false
    }

    /// The background-end lines of the call `call`, which started or
    /// continued the subagent's run `run`, but the interim ones: those
    /// at which it or a run below it ran a call in the background.
    fn background_ends(&self, run: &RunKey, call: &str) -> impl Iterator<Item = &Mention> {
        self.completions
            .get(call)
            .into_iter()
            .flatten()
            .filter(|m| !self.running(run, m.order()))
    }

    /// The lines that end a subagent: each report, and each
    /// background-end line but the interim ones. Those of two calls that
    /// claim one agent id do too: only which run each ends cannot be told
    /// (REC-02), which bears on [`Self::ended_by`] alone.
    pub(crate) fn subagent_ends(&self) -> impl Iterator<Item = Address> {
        let background = self.calls_of.iter().flat_map(|(run, calls)| {
            calls
                .iter()
                .flat_map(|(call, _)| self.background_ends(run, call))
        });

        self.reports
            .values()
            .flatten()
            .chain(background)
            .map(|m| m.address)
    }

    /// The calls that continued a subagent.
    pub(crate) fn continuing(&self) -> impl Iterator<Item = &String> {
        self.calls_of
            .values()
            .flatten()
            .filter(|(_, continued)| *continued)
            .map(|(call, _)| call)
    }

    /// The line that ends the subagent's run `run`, the latest one that
    /// ends it and that no continuation follows, and why. When two calls
    /// claim its agent id, neither one's result or background-end line
    /// ends it, as which run each names cannot be told (REC-02); a
    /// continuation's still does.
    pub(crate) fn ended_by(&self, run: &RunKey) -> Option<(Address, Cause)> {
        let continued = self
            .continuations
            .get(run)
            .into_iter()
            .flatten()
            .map(Mention::order)
            .max();
        let claimed_twice = self.claims.get(run).is_some_and(|c| c.len() > 1);
        let foreground = self
            .reports
            .get(run)
            .into_iter()
            .flatten()
            .filter(|_| !claimed_twice)
            .map(|m| (m.order(), Cause::SubagentResult));
        let background = self
            .calls_of
            .get(run)
            .into_iter()
            .flatten()
            .filter(|(_, continued)| *continued || !claimed_twice)
            .flat_map(|(call, _)| self.background_ends(run, call))
            .map(|m| (m.order(), Cause::BackgroundEnd));

        foreground
            .chain(background)
            .filter(|(order, _)| continued.is_none_or(|c| c < *order))
            .max_by_key(|(order, _)| *order)
            .map(|((_, _, address), cause)| (address, cause))
    }
}
