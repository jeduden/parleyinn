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
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, SeatId, WriterId};
use redaction::Redactor;
use redaction::account::HarnessAccountIdentifiers;
use serde_json::{Value, json};
use store::source::Zeroed;
use store::{Held, IngestedRun, NewEvent, Place, Position, Source, Store};

use crate::live::RunSeats;
use crate::observed::{self, Observed};
use crate::prompt::Outcome;
use crate::read::{self, Line};
use crate::run::{Defaults, RunKey};

use self::found::Tally;
use self::plan::{Plan, Planner, Read};
use self::resume::{Resume, as_index};
use crate::{IngestError, Ingested, Inputs, RunReport};

/// `redactor`, also redacting the harness account identifiers `lines`
/// name.
fn with_account_identifiers(
    redactor: &Redactor,
    lines: &[Line<'_>],
) -> Result<Redactor, IngestError> {
    let mut ids = HarnessAccountIdentifiers::default();
    lines.iter().for_each(|l| ids.learn(l.text));

    redactor
        .with_identifiers(&ids)
        .map_err(IngestError::Redaction)
}

/// Who records what an ingest reads, and in which seats.
pub(crate) enum Recorder<'r> {
    /// `parinn ingest`: each run in an ingest seat whose key the core
    /// keeps (REC-22).
    Cli,
    /// The harness session's MCP server: each run in a run seat whose
    /// key it holds in memory (REC-13, SEC-10).
    Live(&'r mut RunSeats),
}

/// Ingests the transcript at `path`, whose text is `text`, as
/// [`crate::ingest_with`] describes, `recorder` recording it.
pub(crate) fn ingest(
    home: &Home,
    path: &Path,
    text: &str,
    redactor: &Redactor,
    inputs: &Inputs,
    recorder: &mut Recorder<'_>,
    entropy: &mut dyn Entropy,
) -> Result<Ingested, IngestError> {
    let lines = read::lines(text);
    let redactor = with_account_identifiers(redactor, &lines)?;
    home.create().map_err(IngestError::Admin)?;
    let mut store = open_store(home, inputs)?;
    let node = Node::open(home, &mut store, entropy).map_err(IngestError::Admin)?;
    let observed = Observed::load(&store)?;
    let mut inputs = inputs.clone();
    inputs.forks.extend(observed.forks());
    let inputs = &inputs;
    let named = Named::of(path, &redactor);
    let live = matches!(recorder, Recorder::Live(_));
    let resume = Resume::find(&mut store, &named, text.as_bytes(), &lines, &redactor, live)?;
    let parsed: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l.text).unwrap_or(Value::Null))
        .collect();
    let defaults = Defaults::of(path);
    let mut runs = Runs::load(&store, &named.path, recorder)?;
    let own = runs.ensure(&mut store, &node, home, &defaults.own(), entropy)?;
    let mut planner = Planner::new(&store, &named, inputs, &resume.source, &runs)?;
    let plan = planner.plan(
        &mut store,
        &mut runs,
        &observed.session(&defaults.own().harness_session),
        Read {
            node: &node,
            home,
            lines: &lines,
            parsed: &parsed,
            from: resume.index,
            defaults: &defaults,
            redactor: &redactor,
        },
        entropy,
    )?;
    let main = defaults.own().agent_id.is_none().then_some(own);
    let seen = Seen {
        observed: &observed,
        session: &defaults.own().harness_session,
        main,
        interactive: inputs.interactive,
        live: live_observations(&observed, &defaults, main, runs.live()),
    };
    let planned = plan.events_by_writer(plan.events.len());
    let recording = Recording {
        node: &node,
        own: (own, seat_of(&store, own)?),
        runs: reports(&store, own, &planned, &runs)?,
        named,
        resume,
        plan,
        seen,
        now_ms: inputs.now_ms,
    };

    recording.record(&mut store, text.as_bytes(), entropy)
}

/// One ingest whose lines are planned: what is left is to record them.
struct Recording<'i> {
    node: &'i Node,
    named: Named,
    resume: Resume,
    /// The writer of the transcript's own run, and its seat.
    own: (WriterId, SeatId),
    /// A report of each run it appends to, were it to append them all.
    runs: Vec<RunReport>,
    plan: Plan,
    seen: Seen<'i>,
    now_ms: u64,
}

/// What an ingest recorded of the lines it appended beside them.
#[derive(Debug, Default)]
struct Followed {
    hold_started: bool,
    owners_chosen: usize,
    observed: Recorded,
}

impl Recording<'_> {
    /// Records the planned lines of `bytes` in `store`, then what follows
    /// from them. Cut short part way, by a purge or a failure, what
    /// follows from the lines it did record is recorded all the same,
    /// and the error reports both: the next read goes on past those
    /// lines, so nothing else would (REC-03, I6).
    fn record(
        mut self,
        store: &mut Store,
        bytes: &[u8],
        entropy: &mut dyn Entropy,
    ) -> Result<Ingested, IngestError> {
        let (resume, plan, seen) = (&self.resume, &self.plan, &self.seen);
        let mut landed = Landed::default();
        let appended = append(store, resume, bytes, plan, seen, &mut landed, entropy);
        let found = std::mem::take(&mut self.plan.found).tally(landed.short());
        let mut followed = Followed::default();
        let follows = self.follow(store, &landed, &found.chosen, &mut followed, entropy);
        let failed = match appended {
            // The next read would pass over what could not follow.
            Err(e) if e.position_moved() => follows.err().or(Some(e)),
            Err(e) => Some(e),
            Ok(()) => follows.err(),
        };
        let lines = self.plan.events.len();
        let report = self.report(store, &landed, found, followed);

        match failed {
            None => Ok(report),
            Some(source) => Err(IngestError::Partial {
                report: Box::new(report),
                lines,
                source: Box::new(source),
            }),
        }
    }

    /// Records what follows from the lines that `landed`, `followed`
    /// saying how far it came: the hold the last of them all ends at,
    /// the repeat owners `chosen`, and what the hook observations tell.
    fn follow(
        &self,
        store: &mut Store,
        landed: &Landed,
        chosen: &BTreeSet<(WriterId, WriterId)>,
        followed: &mut Followed,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        if landed.whole {
            let (source, held) = (&self.resume.source, self.plan.hold);
            followed.hold_started = hold(store, source, held, self.now_ms)?;
        }
        followed.owners_chosen = choose_owners(store, self.node, chosen, entropy)?;
        followed.observed =
            record_observed(store, self.node, &self.seen, &self.plan, landed, entropy)?;

        Ok(())
    }

    /// The report of what `landed`, what was `found` of it and what
    /// `followed` from it.
    fn report(self, store: &Store, landed: &Landed, found: Tally, followed: Followed) -> Ingested {
        let events = landed.addresses.len();
        let appended = self.plan.events_by_writer(events);
        let (writer, seat) = self.own;
        let mut runs = self.runs;
        for run in &mut runs {
            run.events = appended.get(&run.writer).copied().unwrap_or(0);
        }
        runs.retain(|run| run.writer == writer || run.events > 0);
        let possible_copies = found.possible_copies.iter();
        let possible_copies = possible_copies.filter_map(|i| landed.addresses.get(*i).copied());
        let (index_gaps, index_gaps_unread) = gaps(store.unreported_search_index_gaps());

        Ingested {
            index_gaps,
            index_gaps_unread,
            witnessed_repeats: found.witnessed_repeats,
            unread_sources: self.plan.unread,
            refused: found.refused,
            recall_results_refused: found.recall_results_refused,
            possible_copies: possible_copies.collect(),
            unchecked: found.unchecked,
            matched: followed.observed.matched,
            prompt_conflicts: followed.observed.conflicts,
            not_attended: followed.observed.not_attended,
            observations: followed.observed.appended + landed.observations,
            writer,
            seat,
            room: self.node.personal_room(),
            runs,
            events,
            generation: self.resume.source.generation,
            new_generation: self.resume.new_generation,
            held: landed.whole && self.plan.hold,
            hold_started: followed.hold_started,
            released: found.released,
            references: found.references,
            conflicts: found.conflicts,
            owners_chosen: followed.owners_chosen,
            redactions: found.redactions,
            scan_limited: found.scan_limited,
            unparsed: found.unparsed,
            drifts: found.drifts,
            redacted_path: self.named.redacted_path,
            name: self.named.name,
        }
    }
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

/// What [`append`] appended, filled in as it goes, so that it holds
/// what was recorded before an append that failed.
#[derive(Debug, Default)]
struct Landed {
    /// The address of each line event.
    addresses: Vec<Address>,
    /// How many hook observations, live, in the main run's run seat.
    observations: usize,
    /// Whether every planned line was appended.
    whole: bool,
}

impl Landed {
    /// How many line events it appended when it was cut short, none when
    /// it appended all.
    fn short(&self) -> Option<usize> {
        (!self.whole).then_some(self.addresses.len())
    }
}

/// Appends `plan` to its writers a transaction at a time, each moving
/// the source's position past the lines it covers, then records how many
/// bytes the source held; `landed` holds what it appended so far. A
/// transaction holds one writer's run of consecutive lines, at most a
/// batch; its segments close at each turn end and subagent end, and
/// after a writer's last line. Live, each hook observation `hooks` holds
/// goes to the main run's run seat in a transaction of its own, before
/// the first line its hook fired before (REC-13, REC-19).
fn append(
    store: &mut Store,
    resume: &Resume,
    bytes: &[u8],
    plan: &Plan,
    hooks: &Seen<'_>,
    landed: &mut Landed,
    entropy: &mut dyn Entropy,
) -> Result<(), IngestError> {
    let seen = bytes.len() as u64;
    let purged = zeroed_spans(resume, plan);
    let mut running = Zeroed::new(&purged);
    running.update(
        bytes
            .get(..as_index(resume.source.position.offset))
            .unwrap_or_default(),
    );
    let mut position = Position {
        seen,
        ..resume.source.position.clone()
    };
    let last = last_of_each_writer(&plan.ends);
    // A segment closes at each turn end and subagent end, and after each
    // writer's last line.
    let closes: Vec<bool> = plan
        .ends
        .iter()
        .enumerate()
        .map(|(i, (writer, end, _))| *end || last.get(writer) == Some(&i))
        .collect();
    let mut observing = Observing::new(hooks);
    let starts = observing.breaks(&plan.places);
    for range in transactions(&plan.ends, &starts) {
        let (writer, _, end) = plan.ends[range.end - 1];
        let first = plan.places[range.start].offset;
        let from = position.offset;
        observing.flush(store, Some(first), landed, entropy)?;
        // From the position, so a line refused before this one is part
        // of the prefix.
        running.update(
            bytes
                .get(as_index(position.offset)..as_index(end))
                .unwrap_or_default(),
        );
        position = Position {
            offset: end,
            prefix: running.digest(),
            lines: plan.places[range.end - 1].line,
            seen,
        };
        let appended = store.append_lines_refusing(
            writer,
            &plan.events[range.clone()],
            &plan.places[range.clone()],
            &closes[range],
            resume.source.id,
            &position,
            refused_from(&plan.refused_places, from, end),
        );
        landed.addresses.extend(appended?);
    }
    // A refusal no recorded line follows still moves the position, or
    // the next read would refuse it again.
    let tail = position.offset;
    if let Some((line, end)) = plan.refused_to.filter(|(_, end)| *end > position.offset) {
        running.update(
            bytes
                .get(as_index(position.offset)..as_index(end))
                .unwrap_or_default(),
        );
        position = Position {
            offset: end,
            prefix: running.digest(),
            lines: line,
            seen,
        };
    }
    let refused = refused_from(&plan.refused_places, tail, u64::MAX);
    advance(store, resume.source.id, &position, refused)?;
    landed.whole = true;

    observing.flush(store, Some(position.offset), landed, entropy)
}

/// The refused copies, in offset order, that start in `from..to`: the
/// ones a transaction ending at `to` takes, so none is passed to a
/// transaction past the position that moved beyond it (REC-04).
fn refused_from(refused: &[Place], from: u64, to: u64) -> &[Place] {
    let start = refused.partition_point(|p| p.offset < from);
    let end = refused.partition_point(|p| p.offset < to);
    refused.get(start..end).unwrap_or_default()
}

/// The spans of the source whose bytes are zeros in the consumed-prefix
/// hash: each purged line's, and each refused copy of a purged line's,
/// which the hash takes as zeros too (SEC-31).
fn zeroed_spans(resume: &Resume, plan: &Plan) -> Vec<store::source::Span> {
    let mut spans = resume.source.purged.clone();
    spans.extend(plan.refused_places.iter().map(|place| store::source::Span {
        offset: place.offset,
        length: place.length,
    }));
    spans.sort_by_key(|span| (span.offset, span.length));
    spans.dedup();

    spans
}

/// Moves the source `id` to `position`, keeping the places of the refused
/// copies of purged lines `plan` holds when no recorded line did.
fn advance(
    store: &mut Store,
    id: i64,
    position: &Position,
    refused: &[Place],
) -> Result<(), IngestError> {
    if !refused.is_empty() {
        store.advance_refusing(id, position, refused)?;
    } else {
        store.advance(id, position)?;
    }

    Ok(())
}

/// The hook observations a live ingest appends to the main run's run
/// seat, each before the first line written after its hook fired.
struct Observing<'s> {
    /// The main run's writer, and its observations by offset.
    pending: Option<(WriterId, Vec<&'s Held>)>,
}

impl<'s> Observing<'s> {
    fn new(seen: &Seen<'s>) -> Self {
        let pending = seen.main.zip(seen.live.clone()).map(|(run, mut held)| {
            held.sort_by_key(|h| h.observation.offset);
            (run, held)
        });

        Self { pending }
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
    /// none when it has no offset, to the main run's run seat, counted
    /// in `landed`.
    fn flush(
        &mut self,
        store: &mut Store,
        upto: Option<u64>,
        landed: &mut Landed,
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
        landed.observations += observed.len();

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

/// Records, in the device seat, a prompt match event for each prompt
/// line of `plan` that `landed`, a completion event for each
/// background-end line (REC-28), and, once all of them did, a hook
/// observation event for each hook observation the transcript's main
/// run still held, using up the prompt commitments and marking the
/// observations appended in the same transaction (REC-19, PRV-08). After
/// an append another ingest got ahead of, that ingest may have recorded
/// the hook observations too: the next read takes those still held.
fn record_observed(
    store: &mut Store,
    node: &Node,
    seen: &Seen<'_>,
    plan: &Plan,
    landed: &Landed,
    entropy: &mut dyn Entropy,
) -> Result<Recorded, IngestError> {
    let addresses = &landed.addresses;
    let mut recorded = Recorded::default();
    let mut contents = Vec::new();
    let mut used = Vec::new();
    let prompts = plan
        .prompts
        .iter()
        .filter_map(|(index, id, outcome)| Some((addresses.get(*index)?, id, outcome)));
    for (address, prompt_id, outcome) in prompts {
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
    let completions = plan
        .completions
        .iter()
        .filter_map(|(index, id)| Some((addresses.get(*index)?, id)));
    for (address, tool_use_id) in completions {
        contents.push((
            EventKind::CompletionEvent,
            json!({"event": address.to_string(), "tool_use_id": tool_use_id}),
        ));
    }
    // Live, the main run's run seat took them (REC-19).
    let pending = seen
        .main
        .filter(|_| landed.whole && seen.live.is_none())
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

/// The index of each writer's last event in `ends`.
fn last_of_each_writer(ends: &[(WriterId, bool, u64)]) -> BTreeMap<WriterId, usize> {
    ends.iter()
        .enumerate()
        .map(|(i, (writer, _, _))| (*writer, i))
        .collect()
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
    let events = chosen
        .iter()
        .map(|(owner, repeating)| {
            let content = json!({
                "owner": owner.to_string(),
                "repeating": repeating.to_string(),
                "reason": "first recorded on this node",
            });
            structural(EventKind::RepeatOwner, content, entropy)
        })
        .collect::<Result<Vec<_>, IngestError>>()?;
    if !events.is_empty() {
        store.append(node.device_writer(), &events)?;
    }

    Ok(events.len())
}

/// The seat of `writer`.
fn seat_of(store: &Store, writer: WriterId) -> Result<SeatId, IngestError> {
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

mod found;
mod plan;
mod resume;

#[cfg(test)]
mod tests;
