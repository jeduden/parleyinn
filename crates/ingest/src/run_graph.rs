//! What a harness session's logs say of its runs (LMK-01), taken in one
//! event at a time and in any order of writers, so it ends in the same
//! place however its events arrived (I10). It notes each run whose end a
//! new event can make due, and nothing else is looked at again. Nothing
//! here reads a file, a clock or randomness.

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Address, WriterId};

use crate::event_marks::{Answer, LinePlace, Marks, Observation, Turn};
use crate::run::RunKey;
use crate::run_end::Cause;

/// Where an event stands among those of its run, whichever of the run's
/// writers holds it: its line's place, or that of its writer's line
/// before it where it is none, then its address. It orders nothing
/// between two runs (REC-12).
pub(crate) type Place = (LinePlace, Address);

/// How a tool result names a subagent's agent id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// As the subagent run in the foreground that it reports.
    Report,
    /// As one its call started in the background.
    Start,
    /// As one its call continued.
    Continuation,
}

/// A tool result's claim on the run whose agent id it names (REC-02).
#[derive(Debug)]
struct Claim {
    /// The run whose log holds it.
    by: RunKey,
    place: Place,
    call: String,
    naming: Naming,
}

/// What one writer's log ends with, of the run it ends in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LogEnd {
    /// Its last event.
    pub(crate) last: Place,
    /// Its last `user` or `assistant` line, and whether that is a turn
    /// end.
    pub(crate) turn: Option<(Place, bool)>,
}

/// The runs of one harness session.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    /// What the log of each writer that ends in each run ends with.
    log_ends: BTreeMap<RunKey, BTreeMap<WriterId, LogEnd>>,
    /// The hook order of the latest start observation of the harness
    /// session, the highest there is once one keeps none: nothing shows
    /// which end that one comes before.
    started: Option<u64>,
    /// The hook order of its latest end observation; one that keeps none
    /// ends nothing.
    ended: Option<u64>,
    /// The calls an `Agent` tool call made (REC-02).
    agent_calls: BTreeSet<String>,
    /// The reports and starts whose call no line read yet shows to be an
    /// `Agent` call, by call, each with the run it names: another tool's
    /// result claims a run only by continuing it.
    unmade: BTreeMap<String, Vec<(RunKey, Claim)>>,
    /// The claims on each subagent's run.
    claims: BTreeMap<RunKey, Vec<Claim>>,
    /// The subagents' runs that each call's results claim.
    called: BTreeMap<String, BTreeSet<RunKey>>,
    /// The subagents' runs a call continued, as its result says, or as the
    /// message it sent shows in the run's own log.
    continued: BTreeSet<RunKey>,
    /// Each run's calls run in the background (REC-29).
    background: BTreeMap<RunKey, BTreeSet<String>>,
    /// The runs that hold each call run in the background.
    holders: BTreeMap<String, BTreeSet<RunKey>>,
    /// Each run's subagent runs.
    subagent_runs: BTreeMap<RunKey, BTreeSet<RunKey>>,
    /// The runs each run is a subagent run of.
    parents: BTreeMap<RunKey, BTreeSet<RunKey>>,
    /// The last background-end line naming each call in the logs of each
    /// run.
    call_ends: BTreeMap<String, BTreeMap<RunKey, Place>>,
    /// The runs whose end may have come due since they were last looked
    /// at, or waits to be found again.
    changed: BTreeSet<RunKey>,
}

impl Graph {
    /// Takes in what the log of `writer`, which ends in `run`, now ends
    /// with: a new turn end bears on whether the run, and each run above
    /// it, may run on.
    pub(crate) fn hold(&mut self, run: &RunKey, writer: WriterId, end: LogEnd) {
        self.changed.insert(run.clone());
        let was = self
            .log_ends
            .entry(run.clone())
            .or_default()
            .insert(writer, end);
        let over = end.turn.is_some_and(|(_, over)| over);
        if over && was.is_none_or(|was| was.turn != end.turn) {
            self.change_up(run);
        }
    }

    /// Drops what the log of `writer` ended with in `run`, which it no
    /// longer ends in.
    pub(crate) fn leave(&mut self, run: &RunKey, writer: WriterId) {
        self.log_ends
            .entry(run.clone())
            .or_default()
            .remove(&writer);
        self.change_up(run);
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
            self.changed.extend(self.log_ends.keys().cloned());
        }
    }

    /// Takes in what the event at `place` in a log of `run` says.
    pub(crate) fn event(&mut self, run: &RunKey, place: Place, marks: &Marks) {
        if marks.turn == Some(Turn::Tool) {
            self.continued.insert(run.clone());
        }
        if let Some(call) = &marks.ended_call {
            self.call_ended(run, place, call);
        }
        for call in &marks.subagent_calls {
            self.agent_calls.insert(call.clone());
            for (subagent, claim) in self.unmade.remove(call).into_iter().flatten() {
                self.claimed(subagent, claim);
            }
        }
        if let Some(answer) = &marks.answer {
            self.answered(run, place, answer);
        }
    }

    /// Takes in a background-end line of `run` naming `call`: the last
    /// one may end the run that the call claims, and bears on whether
    /// those that hold the call, and each run above them, may run on.
    fn call_ended(&mut self, run: &RunKey, place: Place, call: &str) {
        let named = self.call_ends.entry(call.to_owned()).or_default();
        let last = named.entry(run.clone()).or_insert(place);
        *last = place.max(*last);
        let claimed = self.called.get(call).into_iter().flatten();
        self.changed.extend(claimed.cloned());
        for holder in self.holders.get(call).cloned().unwrap_or_default() {
            self.change_up(&holder);
        }
    }

    /// Takes in what a tool result of `run` says of its call.
    fn answered(&mut self, run: &RunKey, place: Place, answer: &Answer) {
        let (call, agent, naming) = match answer {
            Answer::Background { call } => return self.in_background(run, call),
            Answer::Report { call, agent } => (call, agent, Naming::Report),
            Answer::Started {
                call,
                agent,
                continued: false,
            } => (call, agent, Naming::Start),
            Answer::Started { call, agent, .. } => (call, agent, Naming::Continuation),
        };
        if naming != Naming::Report {
            self.in_background(run, call);
        }
        let subagent = RunKey {
            agent_id: Some(agent.clone()),
            harness_session: run.harness_session.clone(),
        };
        let claim = Claim {
            by: run.clone(),
            place,
            call: call.clone(),
            naming,
        };
        if naming == Naming::Continuation || self.agent_calls.contains(call) {
            self.claimed(subagent, claim);
        } else {
            let unmade = self.unmade.entry(call.clone()).or_default();
            unmade.push((subagent, claim));
        }
    }

    /// Takes in that `run` holds `call`, run in the background. No end
    /// comes due by it, so no run is noted.
    fn in_background(&mut self, run: &RunKey, call: &str) {
        self.background
            .entry(run.clone())
            .or_default()
            .insert(call.to_owned());
        self.holders
            .entry(call.to_owned())
            .or_default()
            .insert(run.clone());
    }

    /// Takes in `claim` on the run `subagent`, a subagent run of the one
    /// whose log holds it. A run above may run on no more by it: one that
    /// waited for the subagent until another run continued it.
    fn claimed(&mut self, subagent: RunKey, claim: Claim) {
        self.subagent_runs
            .entry(claim.by.clone())
            .or_default()
            .insert(subagent.clone());
        self.parents
            .entry(subagent.clone())
            .or_default()
            .insert(claim.by.clone());
        self.called
            .entry(claim.call.clone())
            .or_default()
            .insert(subagent.clone());
        if claim.naming == Naming::Continuation {
            self.continued.insert(subagent.clone());
        }
        self.change_up(&subagent);
        self.claims.entry(subagent).or_default().push(claim);
    }

    /// Notes `run` and each run above it, as whether it may run on bears
    /// on their ends. A run is seen once, however the record links them.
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
        let ends = self.log_ends.get(run)?.values();

        ends.map(|end| end.last).max().map(|(_, address)| address)
    }

    /// Whether the harness session has ended: its latest end observation
    /// follows each start observation of it in hook order (REC-28).
    pub(crate) fn ended(&self) -> bool {
        self.ended > self.started
    }

    /// Whether the last turn of `run` is over: the last of its `user` and
    /// `assistant` lines, whichever writer holds it, is a turn end.
    fn turn_over(&self, run: &RunKey) -> bool {
        let ends = self.log_ends.get(run).into_iter().flatten();

        ends.filter_map(|(_, end)| end.turn)
            .max()
            .is_some_and(|(_, over)| over)
    }

    /// Whether a background-end line naming `run` may be interim (ASM-25):
    /// it or a run it waits for holds a call run in the background, as a
    /// continued run counts as doing (REC-29), and a call of one of them
    /// still runs in the background, no background-end line naming it, or
    /// the last turn of one is not over. A run waits for each subagent
    /// whose last claim its log holds, or may hold, and for each run that
    /// one waits for. It waits for none that another run continued since:
    /// that subagent had stopped, and its end is now reported to the run
    /// that continued it. A run is seen once, however the record links
    /// them, and no depth of runs grows the stack.
    fn may_run_on(&self, run: &RunKey) -> bool {
        let (mut holds, mut over) = (false, true);
        let mut seen = BTreeSet::new();
        let mut next = vec![run];
        while let Some(run) = next.pop() {
            if !seen.insert(run) {
                continue;
            }
            let calls = self.background.get(run);
            holds |= calls.is_some() || self.continued.contains(run);
            let mut calls = calls.into_iter().flatten();
            over &= self.turn_over(run) && calls.all(|c| self.call_ends.contains_key(c));
            if holds && !over {
                return true;
            }
            let below = self.subagent_runs.get(run).into_iter().flatten();
            next.extend(below.filter(|below| self.latest_claims(below).any(|c| c.by == *run)));
        }

        false
    }

    /// The claims on `run` the last is among. A call continues a subagent
    /// by naming its agent id again (ASM-24), so each continuation follows
    /// the report or start, whichever run's log holds the two: they are
    /// the continuations, else the reports and starts.
    fn latest_claims(&self, run: &RunKey) -> impl Iterator<Item = &Claim> + Clone {
        let claims = self.claims.get(run).map_or(&[][..], Vec::as_slice);
        let continues = |claim: &Claim| claim.naming == Naming::Continuation;
        let continued = claims.iter().any(continues);

        claims.iter().filter(move |c| continues(c) == continued)
    }

    /// The last claim on `run`; none where the record does not tell it:
    /// the logs of two runs hold the [latest](Self::latest_claims), which
    /// nothing orders (REC-12), or two calls report or start the run, and
    /// none continued it (REC-02).
    fn last_claim(&self, run: &RunKey) -> Option<&Claim> {
        let mut latest = self.latest_claims(run);
        let last = latest.clone().max_by_key(|claim| claim.place)?;
        let continued = last.naming == Naming::Continuation;

        latest
            .all(|claim| claim.by == last.by && (continued || claim.call == last.call))
            .then_some(last)
    }

    /// The last background-end line naming `call`, where the logs of one
    /// run hold them all.
    fn last_line_naming(&self, call: &str) -> Option<Address> {
        let mut lasts = self.call_ends.get(call)?.values();
        let (_, address) = lasts.next()?;

        lasts.next().is_none().then_some(*address)
    }

    /// The lines that end a subagent: each report, and for each call that
    /// started or continued one, the last background-end line naming it.
    /// That line may be interim while the run may run on, so it counts
    /// then only where another call's claim is the last, which shows that
    /// the subagent had stopped. Which of two calls that start one agent
    /// id ran it cannot be told (REC-02), which bears on
    /// [`Self::ended_by`] alone.
    pub(crate) fn subagent_ends(&self) -> impl Iterator<Item = Address> {
        self.claims.iter().flat_map(move |(run, claims)| {
            let last = self.last_claim(run).map(|claim| &claim.call);
            let may_run_on = self.may_run_on(run);
            claims.iter().filter_map(move |claim| match claim.naming {
                Naming::Report => Some(claim.place.1),
                _ if may_run_on && last.is_none_or(|last| *last == claim.call) => None,
                _ => self.last_line_naming(&claim.call),
            })
        })
    }

    /// The calls that continued a subagent.
    pub(crate) fn continuing(&self) -> impl Iterator<Item = &String> {
        self.claims
            .values()
            .flatten()
            .filter(|claim| claim.naming == Naming::Continuation)
            .map(|claim| &claim.call)
    }

    /// The line that ends the subagent's run `run`, and why: the last
    /// claim on it, when that is its report, else the last background-end
    /// line naming that claim's call, unless it may be interim. A report
    /// ends the run whatever it holds (ASM-24), but while the turn of a
    /// message that continues it runs.
    pub(crate) fn ended_by(&self, run: &RunKey) -> Option<(Address, Cause)> {
        let last = self.last_claim(run)?;
        if last.naming == Naming::Report {
            let runs_on = self.continued.contains(run) && !self.turn_over(run);
            return (!runs_on).then_some((last.place.1, Cause::SubagentResult));
        }
        if self.may_run_on(run) {
            return None;
        }

        Some((self.last_line_naming(&last.call)?, Cause::BackgroundEnd))
    }
}
