//! One ingest of one transcript source: where to resume it (REC-03,
//! REC-07), which run each new line belongs to (REC-02), what becomes
//! of a repeated line (REC-04), and the appends that move the ingest
//! position with the lines they cover.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use administration::home::Home;
use administration::node::Node;
use key::certificate::SeatCertificate;
use key::random::{Entropy, draw};
use provenance::Classifier;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, WriterId};
use redaction::Redactor;
use serde_json::{Value, json};
use store::{Held, IngestedRun, NewEvent, Place, Source, Store};
use transcript::shape::Shapes;

use crate::live::RunSeats;
use crate::observed::{self, Observed};
use crate::prompt::Outcome;
use crate::run::{Defaults, RunKey};
use crate::survey::Survey;

use self::appending::{Appending, Followed, Planning};
use self::plan::{Plan, Planner, Read};
use self::resume::Resume;
use crate::{IngestError, Ingested, Inputs, RunReport};

/// Who records what an ingest reads, and in which seats.
pub(crate) enum Recorder<'r> {
    /// `parinn ingest`: each run in an ingest seat whose key the core
    /// keeps (REC-22).
    Cli,
    /// The harness session's MCP server: each run in a run seat whose
    /// key it holds in memory (REC-13, SEC-10).
    Live(&'r mut RunSeats),
}

/// Ingests the transcript `survey` surveyed, as [`crate::ingest_with`]
/// describes, `recorder` recording it: a window of its lines at a time,
/// each planned and appended before the next is read, then what the lines
/// say of the whole in the device seat. Cut short part way, by a purge or
/// a failure, it reports what it did record beside the error: the next
/// read goes on past those lines, so nothing else would (REC-03, I6). Once
/// the deadline has `passed` it fails while nothing is planned, and stops
/// after a window from then on.
pub(crate) fn ingest(
    home: &Home,
    survey: &Survey,
    redactor: &Redactor,
    inputs: &Inputs,
    recorder: &mut Recorder<'_>,
    entropy: &mut dyn Entropy,
    passed: &dyn Fn() -> bool,
) -> Result<Ingested, IngestError> {
    let path = survey.path();
    let redactor = redactor
        .with_identifiers(&survey.identifiers)
        .map_err(IngestError::Redaction)?;
    let (mut store, node) = started(home, inputs, entropy)?;
    let observed = Observed::load(&store)?;
    let mut inputs = inputs.clone();
    inputs.forks.extend(observed.forks());
    let inputs = &inputs;
    let named = Named::of(path, &redactor);
    let live = matches!(recorder, Recorder::Live(_));
    let spools = &home.store().with_file_name("");
    let long = (spools.as_path(), inputs.longest());
    let resume = Resume::find(&mut store, &named, survey, &redactor, live, long, passed)?;
    let defaults = Defaults::of(path);
    let mut runs = Runs::load(&store, &named.path, recorder)?;
    let own = runs.ensure(&mut store, &node, home, &defaults.own(), entropy)?;
    let seat = seat_of(&store, own)?;
    let main = defaults.own().agent_id.is_none().then_some(own);
    let session = defaults.own().harness_session;
    let seen = Seen::of(&observed, &defaults, &session, main, (inputs, runs.live()));
    let read = Read {
        node: &node,
        home,
        defaults: &defaults,
        redactor: &redactor,
        generation: resume.source.generation,
        last_of_run: &survey.last_of_run,
        path,
        spools,
        passed,
    };
    let mut appending = Appending::new(&resume, survey);
    let (with, into) = ((&seen, inputs), (&mut runs, &mut appending));
    let mut recorded = record(&mut store, survey, &named, &read, with, into, entropy)?;

    let runs = reports(&store, own, &appending.by_writer, &runs)
        .map_err(|e| recorded.failures.push(e))
        .unwrap_or_default();
    let (index_gaps, index_gaps_unread) = gaps(store.unreported_search_index_gaps());
    let (found, followed) = (appending.tally, recorded.followed);

    let report = Ingested {
        index_gaps,
        index_gaps_unread,
        witnessed_repeats: found.witnessed_repeats,
        unread_sources: recorded.plan.unread,
        refused: found.refused,
        recall_results_refused: found.recall_results_refused,
        possible_copies: appending.possible_copies,
        unchecked: found.unchecked,
        matched: followed.observed.matched,
        prompt_conflicts: followed.observed.conflicts,
        not_attended: followed.observed.not_attended,
        observations: followed.observed.appended + recorded.observed_live,
        writer: own,
        seat,
        room: node.personal_room(),
        runs,
        events: appending.landed,
        generation: resume.source.generation,
        new_generation: resume.new_generation,
        // One cut short leaves the hold as it was.
        held: match appending.whole {
            true => recorded.plan.hold,
            false => resume.source.held_since.is_some(),
        },
        cut: appending.cut,
        hold_started: followed.hold_started,
        released: found.released,
        references: found.references,
        conflicts: found.conflicts,
        owners_chosen: followed.owners_chosen,
        redactions: found.redactions,
        scan_limited: found.scan_limited,
        unparsed: found.unparsed,
        drifts: found.drifts,
        redacted_path: named.redacted_path,
        name: named.name,
        read_again: 0,
    };

    crate::report::ended(report, appending.lines, recorded.failures)
}

/// What [`record`] recorded.
struct Recording {
    /// The last window's plan, with the hold it left and what no window
    /// could read.
    plan: Plan,
    followed: Followed,
    /// How many hook observations went to the main run's run seat.
    observed_live: usize,
    /// What failed once it had begun to record, in order.
    failures: Vec<IngestError>,
}

/// Plans and appends every window of `survey`, then records in the device
/// seat what the appended lines say. It fails when nothing was recorded;
/// what failed after that, it returns with what was.
fn record(
    store: &mut Store,
    survey: &Survey,
    named: &Named,
    read: &Read<'_>,
    (seen, inputs): (&Seen<'_>, &Inputs),
    (runs, appending): (&mut Runs<'_>, &mut Appending<'_>),
    entropy: &mut dyn Entropy,
) -> Result<Recording, IngestError> {
    let shapes = Shapes::supported();
    let session = seen.observed.session(seen.session);
    let mut classifier = Classifier::new(&shapes, session, read.redactor);
    let mut planner = Planner::new(store, named, inputs, appending.source, runs)?;
    let mut observing = Observing::new(seen);
    let mut plan = Plan::default();
    let appended = appending.all(
        store,
        survey,
        read,
        &mut Planning {
            planner: &mut planner,
            classifier: &mut classifier,
            runs,
            plan: &mut plan,
        },
        &mut observing,
        entropy,
    );
    let appended = match appended {
        // Nothing was recorded, so nothing follows.
        Err(e) if !appending.begun => return Err(e),
        appended => appended,
    };
    // What the recorded lines say goes with them, though a later window
    // failed: no ingest reads them again.
    let mut followed = Followed::default();
    let with = (seen, inputs);
    let said = appending.say(store, read.node, with, &plan, &mut followed, entropy);

    Ok(Recording {
        plan,
        followed,
        observed_live: observing.appended,
        failures: [appended.err(), said.err()].into_iter().flatten().collect(),
    })
}

/// The gaps a lookup found, or none and why it failed: the events are
/// recorded by then, so a failed lookup is reported beside the ingest,
/// never as its failure (I6).
fn gaps(
    found: Result<Vec<store::IndexGap>, store::StoreError>,
) -> (Vec<store::IndexGap>, Option<String>) {
    match found {
        Ok(gaps) => (gaps, None),
        Err(e) => (Vec::new(), Some(with_causes(&e))),
    }
}

/// `error` and each cause behind it, joined, so the cause chain survives
/// the string the caller logs.
fn with_causes(error: &dyn std::error::Error) -> String {
    let mut said = error.to_string();
    let mut cause = error.source();
    while let Some(c) = cause {
        said.push_str(": ");
        said.push_str(&c.to_string());
        cause = c.source();
    }

    said
}

/// A transcript source's names: its path as the store keys it, its
/// transcript directory, and what it may be shown as.
struct Named {
    path: String,
    directory: String,
    redacted_path: String,
    name: String,
}

impl Named {
    fn of(path: &Path, redactor: &Redactor) -> Self {
        let directory = path.parent().unwrap_or_else(|| Path::new(""));
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();

        // A file name is at most 255 bytes and a `/` ends a chain of
        // adjacent secrets, so neither text can reach the redaction
        // scan limit.
        Self {
            path: path.to_string_lossy().into_owned(),
            directory: directory.to_string_lossy().into_owned(),
            redacted_path: redactor.redact_text(&path.to_string_lossy()).text,
            name: redactor.redact_text(&stem).text,
        }
    }
}

/// The store in `home`, its payloads above the threshold `inputs` names
/// and its ingest markers left at the time on ingest's clock (ADM-09). It
/// records no line planned before a purge (SEC-31).
fn open_store(home: &Home, inputs: &Inputs) -> Result<Store, IngestError> {
    Ok(Store::open(&home.store())?
        .with_payload_threshold(inputs.payload.payload_threshold)
        .with_marker_time(inputs.now_ms)
        .refusing_after_a_purge()?)
}

/// The store in `home` and its node, started first when it never has.
fn started(
    home: &Home,
    inputs: &Inputs,
    entropy: &mut dyn Entropy,
) -> Result<(Store, Node), IngestError> {
    home.create().map_err(IngestError::Admin)?;
    let mut store = open_store(home, inputs)?;
    let node = Node::open(home, &mut store, entropy).map_err(IngestError::Admin)?;

    Ok((store, node))
}

/// The ingested runs of one transcript source, by the harness's agent
/// id, and the harness session of every ingested run, by writer.
struct Runs<'r> {
    path: String,
    of_source: BTreeMap<Option<String>, WriterId>,
    sessions: BTreeMap<WriterId, String>,
    /// The writers whose seat this node's device key is known to certify.
    certified: BTreeSet<WriterId>,
    /// The run seats of the MCP server ingesting live, when one is.
    live: Option<&'r mut RunSeats>,
}

impl<'r> Runs<'r> {
    fn load(
        store: &Store,
        path: &str,
        recorder: &'r mut Recorder<'_>,
    ) -> Result<Self, IngestError> {
        let live = match recorder {
            Recorder::Live(seats) => Some(&mut **seats),
            Recorder::Cli => None,
        };
        let mut runs = Self {
            path: path.to_owned(),
            of_source: BTreeMap::new(),
            sessions: BTreeMap::new(),
            certified: BTreeSet::new(),
            live,
        };
        for run in store.ingested_runs()? {
            runs.keep(&run);
        }

        Ok(runs)
    }

    /// Whether the MCP server ingests live.
    fn live(&self) -> bool {
        self.live.is_some()
    }

    fn keep(&mut self, run: &IngestedRun) {
        // Live, a run's lines go to its run seat, never an ingested run's
        // seat (REC-19).
        if run.path == self.path && self.live.is_none() {
            self.of_source.insert(run.agent_id.clone(), run.writer);
        }
        self.sessions
            .insert(run.writer, run.harness_session.clone());
    }

    /// The writer of the run `key` names in this source, its ingest seat
    /// started in the personal room when it has none yet.
    fn ensure(
        &mut self,
        store: &mut Store,
        node: &Node,
        home: &Home,
        key: &RunKey,
        entropy: &mut dyn Entropy,
    ) -> Result<WriterId, IngestError> {
        if let Some(seats) = self.live.as_mut() {
            let writer = seats.ensure(store, node, key, entropy)?;
            self.of_source.insert(key.agent_id.clone(), writer);
            // The run's writers are those ingest recorded for it, so a
            // recall scoped to the run reaches this seat (RCL-05).
            // A `parinn ingest` may have started an ingest seat past
            // this one since, so any row of this seat counts as kept.
            if store.ingested_run_of(writer)?.is_none() {
                store.add_run(&IngestedRun {
                    writer,
                    path: self.path.clone(),
                    harness_session: key.harness_session.clone(),
                    agent_id: key.agent_id.clone(),
                })?;
            }
            return Ok(writer);
        }
        // After a node identity change, what remains of a run goes to a
        // new ingest seat the new device key certifies (REC-19, REC-24):
        // the old writer gets nothing more. A run seat a stopped MCP
        // server left, whose key only that server held, is no ingest
        // seat: `parinn ingest` starts its own beside it (REC-19, REC-22).
        if let Some(writer) = self.of_source.get(&key.agent_id).copied()
            && (self.certified.contains(&writer) || ingest_seat_of(store, writer, node)?)
        {
            self.certified.insert(writer);
            return Ok(writer);
        }
        let seat = node
            .certify_ingest_seat(home, store, entropy)
            .map_err(IngestError::Admin)?;
        let run = IngestedRun {
            writer: seat.writer,
            path: self.path.clone(),
            harness_session: key.harness_session.clone(),
            agent_id: key.agent_id.clone(),
        };
        store.add_run(&run)?;
        self.keep(&run);
        self.certified.insert(seat.writer);

        Ok(seat.writer)
    }
}

/// Whether the seat of `writer` is an ingest seat `node`'s device key
/// certified.
fn ingest_seat_of(store: &Store, writer: WriterId, node: &Node) -> Result<bool, IngestError> {
    let device = node.device().public();

    Ok(store.seat(writer)?.is_some_and(|seat| {
        SeatCertificate::from_value(&seat.certificate)
            .is_ok_and(|c| c.certifying_key == device && c.ingest_seat)
    }))
}

/// The refused copies, in offset order, that start in `from..to`: the
/// ones a transaction ending at `to` takes, so none is passed to a
/// transaction past the position that moved beyond it (REC-04).
fn refused_from(refused: &[Place], from: u64, to: u64) -> &[Place] {
    let start = refused.partition_point(|p| p.offset < from);
    let end = refused.partition_point(|p| p.offset < to);
    refused.get(start..end).unwrap_or_default()
}

/// The hook observations a live ingest appends to the main run's run
/// seat, each before the first line written after its hook fired.
struct Observing<'s> {
    /// The main run's writer, and its observations by offset.
    pending: Option<(WriterId, Vec<&'s Held>)>,
    appended: usize,
}

impl<'s> Observing<'s> {
    fn new(seen: &Seen<'s>) -> Self {
        let pending = seen.main.zip(seen.live.clone()).map(|(run, mut held)| {
            held.sort_by_key(|h| h.observation.offset);
            (run, held)
        });

        Self {
            pending,
            appended: 0,
        }
    }

    /// The indices of `places` a transaction must start at, so an
    /// observation lands between the lines on either side of its offset.
    fn breaks(&self, places: &[Place]) -> BTreeSet<usize> {
        let offsets = self
            .pending
            .iter()
            .flat_map(|(_, held)| held.iter().filter_map(|h| h.observation.offset));
        offsets
            .filter_map(|o| places.iter().position(|p| p.offset >= o))
            .collect()
    }

    /// Appends each observation whose hook fired at or before `upto`,
    /// none when it has no offset, to the main run's run seat.
    fn flush(
        &mut self,
        store: &mut Store,
        upto: Option<u64>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        let Some((run, held)) = self.pending.as_mut() else {
            return Ok(());
        };
        let due = held
            .iter()
            .take_while(|h| h.observation.offset.zip(upto).is_none_or(|(o, u)| o <= u))
            .count();
        if due == 0 {
            return Ok(());
        }
        let ready: Vec<&Held> = held.drain(..due).collect();
        let observed = ready
            .iter()
            .map(|h| {
                let content = observed::content(h, *run);
                Ok((
                    structural(EventKind::HookObservation, content, entropy)?,
                    h.id,
                ))
            })
            .collect::<Result<Vec<_>, IngestError>>()?;
        store.append_observed(*run, &[], &observed, &[])?;
        self.appended += observed.len();

        Ok(())
    }
}

/// A structural event of `kind` holding `content`.
fn structural(
    kind: EventKind,
    content: Value,
    entropy: &mut dyn Entropy,
) -> Result<NewEvent, IngestError> {
    Ok(NewEvent {
        kind,
        provenance: Provenance::Structural,
        content,
        commitment_key: CommitmentKey::from_bytes(draw(entropy).map_err(IngestError::Key)?),
        transcript_timestamp: None,
    })
}

/// What one ingest found of the hook observations of the harness
/// session it read.
struct Seen<'s> {
    observed: &'s Observed,
    /// The harness session of the transcript's own run.
    session: &'s str,
    /// The writer of that harness session's main run, when the
    /// transcript is its main run's: its hook observations go with it.
    main: Option<WriterId>,
    /// Whether the deployment mode is `interactive` (PRV-04).
    interactive: bool,
    /// Live, the hook observations the main run's run seat takes; none
    /// when `parinn ingest` reads, which puts them in the device seat.
    live: Option<Vec<&'s Held>>,
}

impl<'s> Seen<'s> {
    /// What the hook handlers observed of the harness session `session`,
    /// that of the transcript whose main run is `main`.
    fn of(
        observed: &'s Observed,
        defaults: &Defaults,
        session: &'s str,
        main: Option<WriterId>,
        (inputs, live): (&Inputs, bool),
    ) -> Self {
        Self {
            observed,
            session,
            main,
            interactive: inputs.interactive,
            live: live_observations(observed, defaults, main, live),
        }
    }
}

/// The hook observations a live ingest of the transcript whose main run
/// is `main` appends to that run's run seat: those its harness session
/// holds; none for `parinn ingest`.
fn live_observations<'o>(
    observed: &'o Observed,
    defaults: &Defaults,
    main: Option<WriterId>,
    live: bool,
) -> Option<Vec<&'o Held>> {
    let pending = match main {
        Some(_) => observed.pending(&defaults.own().harness_session),
        None => Vec::new(),
    };

    live.then_some(pending)
}

/// What [`record_observed`] recorded.
#[derive(Debug, Default)]
struct Recorded {
    appended: usize,
    matched: usize,
    conflicts: usize,
    not_attended: usize,
}

/// What the appended lines say in the device seat, each by the line's
/// address.
#[derive(Debug, Default)]
struct Said {
    /// Each prompt line's `prompt_id` and outcome.
    prompts: Vec<(Address, String, Outcome)>,
    /// Each background-end line's tool-use id.
    completions: Vec<(Address, String)>,
}

/// Records, in the device seat, a prompt match event for each prompt
/// `said` holds, a completion event for each background-end line in it
/// (REC-28), and, once the `whole` source was read, a hook observation
/// event for each hook observation the transcript's main run still held,
/// using up the prompt commitments and marking the observations appended
/// in the same transaction (REC-19, PRV-08). After an append another
/// ingest got ahead of, that ingest may have recorded the hook
/// observations too: the next read takes those still held.
fn record_observed(
    store: &mut Store,
    node: &Node,
    seen: &Seen<'_>,
    said: &Said,
    whole: bool,
    entropy: &mut dyn Entropy,
) -> Result<Recorded, IngestError> {
    let mut recorded = Recorded::default();
    let mut contents = Vec::new();
    let mut used = Vec::new();
    for (address, prompt_id, outcome) in &said.prompts {
        let attended = seen.observed.attended(seen.session, prompt_id);
        recorded.matched += usize::from(*outcome == Outcome::Matched);
        recorded.conflicts += usize::from(*outcome == Outcome::Conflict);
        recorded.not_attended +=
            usize::from(seen.interactive && *outcome == Outcome::Matched && !attended);
        used.push((seen.session.to_owned(), prompt_id.clone()));
        contents.push((
            EventKind::PromptMatch,
            json!({
                "event": address.to_string(),
                "prompt_id": prompt_id,
                "result": outcome.as_str(),
                "attended": attended,
            }),
        ));
    }
    for (address, tool_use_id) in &said.completions {
        contents.push((
            EventKind::CompletionEvent,
            json!({"event": address.to_string(), "tool_use_id": tool_use_id}),
        ));
    }
    // Live, the main run's run seat took them (REC-19).
    let pending = seen
        .main
        .filter(|_| whole && seen.live.is_none())
        .map(|run| (run, seen.observed.pending(seen.session)));
    let held: Vec<(Value, i64)> = pending
        .iter()
        .flat_map(|(r, h)| h.iter().map(move |h| (observed::content(h, *r), h.id)))
        .collect();
    recorded.appended = held.len();
    if contents.is_empty() && held.is_empty() {
        return Ok(recorded);
    }
    let events = contents
        .into_iter()
        .map(|(kind, content)| structural(kind, content, entropy))
        .collect::<Result<Vec<_>, IngestError>>()?;
    let observed = held
        .into_iter()
        .map(|(content, id)| {
            Ok((
                structural(EventKind::HookObservation, content, entropy)?,
                id,
            ))
        })
        .collect::<Result<Vec<_>, IngestError>>()?;
    store.append_observed(node.device_writer(), &events, &observed, &used)?;

    Ok(recorded)
}

/// The ranges of `ends` each append transaction takes: consecutive
/// events of one writer, at most a batch, each index in `starts`
/// beginning one.
fn transactions(
    ends: &[(WriterId, bool, u64)],
    starts: &BTreeSet<usize>,
) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, (writer, _, _)) in ends.iter().enumerate() {
        let next_differs = ends.get(i + 1).is_none_or(|(w, _, _)| w != writer);
        if next_differs || starts.contains(&(i + 1)) || i + 1 - start == store::BATCH {
            out.push(start..i + 1);
            start = i + 1;
        }
    }

    out
}

/// Marks `source` held since `now` when `held` and it was not, or no
/// longer held when not; returns whether a hold began.
fn hold(store: &mut Store, source: &Source, held: bool, now: u64) -> Result<bool, IngestError> {
    match (held, source.held_since) {
        (true, None) => store.hold(source.id, Some(now))?,
        (false, Some(_)) => store.hold(source.id, None)?,
        _ => return Ok(false),
    }

    Ok(held)
}

/// Records, in the device seat, a repeat owner event for each pair of
/// writers in `chosen`: the owner of repeated lines no fork observation
/// chose, and the run that repeats them (REC-04).
fn choose_owners(
    store: &mut Store,
    node: &Node,
    chosen: &BTreeSet<(WriterId, WriterId)>,
    entropy: &mut dyn Entropy,
) -> Result<usize, IngestError> {
    for (owner, repeating) in chosen {
        let event = NewEvent {
            kind: EventKind::RepeatOwner,
            provenance: Provenance::Structural,
            content: json!({
                "owner": owner.to_string(),
                "repeating": repeating.to_string(),
                "reason": "first recorded on this node",
            }),
            commitment_key: CommitmentKey::from_bytes(draw(entropy).map_err(IngestError::Key)?),
            transcript_timestamp: None,
        };
        store.append(node.device_writer(), &[event])?;
    }

    Ok(chosen.len())
}

/// The seat of `writer`.
fn seat_of(store: &Store, writer: WriterId) -> Result<record::id::SeatId, IngestError> {
    let seat = store.seat(writer)?;

    seat.map(|s| s.seat).ok_or_else(|| no_seat(writer))
}

/// The error of a run whose writer has no seat in the store.
fn no_seat(writer: WriterId) -> IngestError {
    IngestError::Store(store::StoreError::Corrupt {
        address: None,
        what: format!("writer {writer} has no seat"),
    })
}

/// A report of each run this ingest appended to, the transcript's own
/// run `own` first, each subagent's with its parent link.
fn reports(
    store: &Store,
    own: WriterId,
    appended: &BTreeMap<WriterId, usize>,
    runs: &Runs<'_>,
) -> Result<Vec<RunReport>, IngestError> {
    let all = store.ingested_runs()?;
    let mut writers: Vec<WriterId> = runs.of_source.values().copied().collect();
    writers.sort_by_key(|w| (*w != own, *w));
    writers
        .into_iter()
        .filter(|w| *w == own || appended.contains_key(w))
        .map(|writer| {
            let run = all.iter().find(|r| r.writer == writer);
            let agent_id = run.and_then(|r| r.agent_id.clone());
            let parent = run.filter(|r| r.agent_id.is_some()).and_then(|r| {
                all.iter()
                    .find(|p| p.harness_session == r.harness_session && p.agent_id.is_none())
                    .map(|p| p.writer)
            });
            Ok(RunReport {
                writer,
                seat: seat_of(store, writer)?,
                agent_id,
                parent,
                events: appended.get(&writer).copied().unwrap_or(0),
            })
        })
        .collect()
}

mod appending;
mod found;
mod plan;
mod resume;

#[cfg(test)]
mod tests;
