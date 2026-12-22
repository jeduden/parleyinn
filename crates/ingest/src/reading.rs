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
use store::source::{Span, Zeroed};
use store::{Held, IngestedRun, NewEvent, Place, Placed, Position, Source, Store};
use transcript::shape::Shapes;

use crate::live::RunSeats;
use crate::observed::{self, Observed};
use crate::prompt::Outcome;
use crate::read;
use crate::repeat;
use crate::run::{Defaults, RunKey};
use crate::survey::Survey;

use self::plan::{Plan, Planner, Read};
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
/// say of the whole in the device seat.
pub(crate) fn ingest(
    home: &Home,
    survey: &Survey,
    redactor: &Redactor,
    inputs: &Inputs,
    recorder: &mut Recorder<'_>,
    entropy: &mut dyn Entropy,
) -> Result<Ingested, IngestError> {
    let path = survey.path();
    let redactor = redactor
        .with_identifiers(&survey.identifiers)
        .map_err(IngestError::Redaction)?;
    home.create().map_err(IngestError::Admin)?;
    let mut store = open_store(home, inputs)?;
    let node = Node::open(home, &mut store, entropy).map_err(IngestError::Admin)?;
    let observed = Observed::load(&store)?;
    let mut inputs = inputs.clone();
    inputs.forks.extend(observed.forks());
    let inputs = &inputs;
    let named = Named::of(path, &redactor);
    let live = matches!(recorder, Recorder::Live(_));
    let resume = Resume::find(&mut store, &named, survey, &redactor, live)?;
    let defaults = Defaults::of(path);
    let mut runs = Runs::load(&store, &named.path, recorder)?;
    let own = runs.ensure(&mut store, &node, home, &defaults.own(), entropy)?;
    let main = defaults.own().agent_id.is_none().then_some(own);
    let seen = Seen {
        observed: &observed,
        session: &defaults.own().harness_session,
        main,
        interactive: inputs.interactive,
        live: live_observations(&observed, &defaults, main, runs.live()),
    };
    let read = Read {
        node: &node,
        home,
        defaults: &defaults,
        redactor: &redactor,
        last_of_run: &survey.last_of_run,
    };
    let mut appending = Appending::new(&resume, survey);
    let Recording {
        plan,
        said: (hold_started, owners_chosen, observations),
        observed_live,
    } = record(
        &mut store,
        survey,
        &named,
        &read,
        (&seen, inputs),
        &mut runs,
        &mut appending,
        entropy,
    )?;

    let (index_gaps, index_gaps_unread) = gaps(store.unreported_search_index_gaps());

    Ok(Ingested {
        index_gaps,
        index_gaps_unread,
        witnessed_repeats: plan.witnessed_repeats,
        unread_sources: plan.unread.clone(),
        refused: plan.refused,
        unchecked: plan.unchecked,
        matched: observations.matched,
        prompt_conflicts: observations.conflicts,
        not_attended: observations.not_attended,
        observations: observations.appended + observed_live,
        writer: own,
        seat: seat_of(&store, own)?,
        room: node.personal_room(),
        runs: reports(&store, own, &appending.by_writer, &runs)?,
        events: appending.landed,
        generation: resume.source.generation,
        new_generation: resume.new_generation,
        held: plan.hold,
        hold_started,
        released: plan.released,
        references: plan.references,
        conflicts: plan.conflicts,
        owners_chosen,
        redactions: plan.redactions,
        scan_limited: plan.scan_limited,
        unparsed: plan.unparsed,
        drifts: plan.drifts,
        redacted_path: named.redacted_path,
        name: named.name,
    })
}

/// What [`record`] recorded.
struct Recording {
    /// The counts of every window's plan.
    plan: Plan,
    /// Whether a hold began, how many repeat owners were chosen, and what
    /// else the device seat took.
    said: (bool, usize, Recorded),
    /// How many hook observations went to the main run's run seat.
    observed_live: usize,
}

/// Plans and appends every window of `survey`, then records in the device
/// seat what the appended lines say.
#[expect(
    clippy::too_many_arguments,
    reason = "what one ingest set up before it reads its first window"
)]
fn record(
    store: &mut Store,
    survey: &Survey,
    named: &Named,
    read: &Read<'_>,
    (seen, inputs): (&Seen<'_>, &Inputs),
    runs: &mut Runs<'_>,
    appending: &mut Appending<'_>,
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
    // What the recorded lines say goes with them, though a later window
    // failed: no ingest reads them again.
    let said = appending.say(store, read.node, seen, &plan, inputs, entropy);
    appended?;

    Ok(Recording {
        said: said?,
        observed_live: observing.appended,
        plan,
    })
}

/// What plans each window's lines, keeping what it learnt of the windows
/// before.
struct Planning<'p, 'n, 'r, 'c> {
    planner: &'p mut Planner<'n>,
    classifier: &'p mut Classifier<'c>,
    runs: &'p mut Runs<'r>,
    plan: &'p mut Plan,
}

/// The appending of a source's windows, one after the other.
struct Appending<'s> {
    source: &'s Source,
    /// The offset the first line to record starts at.
    from: u64,
    /// How many lines the windows read so far hold.
    number: u64,
    /// The position after the last line appended or refused.
    position: Position,
    /// The consumed-prefix hash up to that position.
    hash: Zeroed<'s>,
    /// The bytes between that position and the window being appended,
    /// which the hash has not taken: the newline written after a line was
    /// read without one.
    carry: Vec<u8>,
    /// How many line events landed, and of how many lines to read.
    landed: usize,
    lines: usize,
    by_writer: BTreeMap<WriterId, usize>,
    /// The writers whose last line appended closed no segment.
    open: BTreeSet<WriterId>,
    /// Each prompt line's address, with its `prompt_id` and outcome.
    prompts: Vec<(Address, String, Outcome)>,
    /// Each background-end line's address, with the tool-use id.
    completions: Vec<(Address, String)>,
}

impl<'s> Appending<'s> {
    fn new(resume: &'s Resume, survey: &Survey) -> Self {
        Self {
            source: &resume.source,
            from: resume.position.offset,
            number: 0,
            position: Position {
                seen: survey.len,
                ..resume.position.clone()
            },
            hash: Zeroed::new(&resume.source.purged),
            carry: Vec::new(),
            landed: 0,
            lines: as_index(survey.lines.saturating_sub(resume.position.lines)),
            by_writer: BTreeMap::new(),
            open: BTreeSet::new(),
            prompts: Vec::new(),
            completions: Vec::new(),
        }
    }

    /// Plans and appends each window of `survey` until a line is held,
    /// then closes the segments left open and moves the position to where
    /// reading stopped.
    fn all(
        &mut self,
        store: &mut Store,
        survey: &Survey,
        read: &Read<'_>,
        planning: &mut Planning<'_, '_, '_, '_>,
        observing: &mut Observing<'_>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        for window in survey.windows()? {
            let (base, text) = window?;
            let lines = read::lines_at(&text, base);
            let consumed = lines.partition_point(|l| l.offset < self.from);
            let prefix = as_index(self.from.saturating_sub(base)).min(text.len());
            self.hash.update(&text.as_bytes()[..prefix]);
            // The lines read before, replayed, so a result finds its call.
            for line in &lines[..consumed] {
                planning.classifier.line(line.text);
            }
            planning.planner.plan(
                store,
                planning.runs,
                planning.classifier,
                read,
                &lines[consumed..],
                self.number + consumed as u64,
                planning.plan,
                entropy,
            )?;
            self.number += lines.len() as u64;
            self.window(
                store,
                (base, text.as_bytes()),
                planning.plan,
                observing,
                entropy,
            )?;
            if planning.plan.hold {
                break;
            }
        }
        for writer in &self.open {
            store.close_segment(*writer)?;
        }
        store.advance(self.source.id, &self.position)?;
        observing.flush(store, Some(self.position.offset), entropy)
    }

    /// Appends what `plan` holds of the window `bytes`, which start at
    /// `base`, to its writers a transaction at a time, each moving the
    /// source's position past the lines it covers, and takes the events
    /// out of the plan. A transaction holds one writer's run of
    /// consecutive lines, at most a batch. Live, each hook observation
    /// goes to the main run's run seat in a transaction of its own, before
    /// the first line its hook fired before (REC-13, REC-19).
    fn window(
        &mut self,
        store: &mut Store,
        (base, bytes): (u64, &[u8]),
        plan: &mut Plan,
        observing: &mut Observing<'_>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        // The hash takes each refused copy of a purged line as zeros, as
        // it takes each purged line (SEC-31).
        for place in &plan.refused_places {
            self.hash.zero(Span {
                offset: place.offset,
                length: place.length,
            });
        }
        let closes: Vec<bool> = plan.ends.iter().map(|(_, end, _)| *end).collect();
        let mut addresses = Vec::with_capacity(plan.events.len());
        let starts = observing.breaks(&plan.places);
        for range in transactions(&plan.ends, &starts) {
            let (writer, end_of_segment, end) = plan.ends[range.end - 1];
            let first = plan.places[range.start].offset;
            let from = self.position.offset;
            observing.flush(store, Some(first), entropy)?;
            self.consume(base, bytes, end, plan.places[range.end - 1].line);
            let appended = store.append_lines_refusing(
                writer,
                &plan.events[range.clone()],
                &plan.places[range.clone()],
                &closes[range.clone()],
                self.source.id,
                &self.position,
                refused_from(&plan.refused_places, from, end),
            );
            addresses.extend(appended.map_err(|source| IngestError::Partial {
                writer,
                landed: self.landed,
                lines: self.lines,
                source,
            })?);
            self.landed += range.len();
            *self.by_writer.entry(writer).or_insert(0) += range.len();
            if end_of_segment {
                self.open.remove(&writer);
            } else {
                self.open.insert(writer);
            }
        }
        // A refusal no recorded line follows still moves the position, or
        // the next read would refuse it again.
        let tail = self.position.offset;
        if let Some((line, end)) = plan.refused_to.filter(|(_, end)| *end > tail) {
            self.consume(base, bytes, end, line);
            let refused = refused_from(&plan.refused_places, tail, u64::MAX);
            store.advance_refusing(self.source.id, &self.position, refused)?;
        }
        self.keep(plan, &addresses);
        let rest = as_index(self.position.offset.saturating_sub(base));
        self.carry
            .extend_from_slice(bytes.get(rest..).unwrap_or_default());

        Ok(())
    }

    /// Moves the position to `end`, just past line `line` of the window
    /// `bytes` at `base`: from the position, so a line refused before is
    /// part of the prefix.
    fn consume(&mut self, base: u64, bytes: &[u8], end: u64, line: u64) {
        self.hash.update(&std::mem::take(&mut self.carry));
        let range = as_index(self.position.offset.saturating_sub(base))..as_index(end - base);
        self.hash.update(bytes.get(range).unwrap_or_default());
        self.position = Position {
            offset: end,
            prefix: self.hash.digest(),
            lines: line,
            seen: self.position.seen,
        };
    }

    /// Takes the appended lines out of `plan`, keeping by address what
    /// they say in the device seat.
    fn keep(&mut self, plan: &mut Plan, addresses: &[Address]) {
        let at = |index: usize| addresses.get(index).copied();
        self.prompts.extend(
            plan.prompts
                .drain(..)
                .filter_map(|(i, id, outcome)| Some((at(i)?, id, outcome))),
        );
        self.completions.extend(
            plan.completions
                .drain(..)
                .filter_map(|(i, id)| Some((at(i)?, id))),
        );
        plan.events.clear();
        plan.places.clear();
        plan.ends.clear();
        plan.refused_places.clear();
        plan.refused_to = None;
    }

    /// Marks the hold `plan` left, and records in the device seat what the
    /// appended lines say; whether a hold began, how many repeat owners
    /// were chosen, and what else was recorded.
    fn say(
        &self,
        store: &mut Store,
        node: &Node,
        seen: &Seen<'_>,
        plan: &Plan,
        inputs: &Inputs,
        entropy: &mut dyn Entropy,
    ) -> Result<(bool, usize, Recorded), IngestError> {
        let hold_started = hold(store, self.source, plan.hold, inputs.now_ms)?;
        let owners_chosen = choose_owners(store, node, &plan.chosen, entropy)?;
        let recorded =
            record_observed(store, node, seen, &self.prompts, &self.completions, entropy)?;

        Ok((hold_started, owners_chosen, recorded))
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
/// and its ingest markers left at the time on ingest's clock (ADM-09).
fn open_store(home: &Home, inputs: &Inputs) -> Result<Store, IngestError> {
    Ok(Store::open(&home.store())?
        .with_payload_threshold(inputs.payload.payload_threshold)
        .with_marker_time(inputs.now_ms))
}

/// Where an ingest resumes its transcript source.
struct Resume {
    /// The generation it reads.
    source: Source,
    /// The position before the first line it reads.
    position: Position,
    new_generation: bool,
}

impl Resume {
    /// Where to resume the source `named`, which `survey` surveyed: past
    /// its position while its consumed prefix stands; else in a new
    /// generation, past the longest prefix equal by content to the
    /// earlier generation's ingested lines (REC-07). A `live` ingest
    /// starts no generation of a source a purge erased a line of that
    /// kept no `uuid`: it waits for `parinn ingest`.
    fn find(
        store: &mut Store,
        named: &Named,
        survey: &Survey,
        redactor: &Redactor,
        live: bool,
    ) -> Result<Self, IngestError> {
        let Some(source) = store.source(&named.path)? else {
            let source = store.start_generation(&named.path, &named.directory)?;
            return Ok(Self {
                source,
                position: Position::start(),
                new_generation: false,
            });
        };
        if continues(&source, survey)? {
            let position = source.position.clone();
            return Ok(Self {
                source,
                position,
                new_generation: false,
            });
        }
        // Bytes read before another ingest moved the position past their
        // end are no rewrite: the source only grew since (REC-06).
        if behind(&source, survey.len, survey.path()) {
            return Err(IngestError::Store(store::StoreError::PositionMoved {
                source: source.id,
            }));
        }
        if live && store.purged_without_uuid(&named.path)? {
            return Err(IngestError::Waits {
                name: named.name.clone(),
            });
        }
        let position = same_as_before(store, &named.path, survey, redactor)?;
        let source = store.start_generation(&named.path, &named.directory)?;

        Ok(Self {
            source,
            position,
            new_generation: true,
        })
    }
}

/// A byte offset as an index into the bytes it lies within.
fn as_index(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// Whether the bytes `survey` read still begin with the prefix `source`'s
/// position consumed, the bytes of each purged line zeroed (SEC-31,
/// REC-07).
fn continues(source: &Source, survey: &Survey) -> Result<bool, IngestError> {
    let offset = source.position.offset;
    if survey.len < offset {
        return Ok(false);
    }
    let mut hash = Zeroed::new(&source.purged);
    for window in survey.windows()? {
        let (base, text) = window?;
        if base >= offset {
            break;
        }
        hash.update(&text.as_bytes()[..as_index(offset - base).min(text.len())]);
    }

    Ok(hash.digest() == source.position.prefix)
}

/// Whether the `len` bytes read, which end before `source`'s position,
/// were read before another ingest moved it: the source at `path` now
/// reads on from the prefix its position consumed. A source that cannot
/// be read again, or that no longer holds that prefix, was rewritten:
/// REC-07's.
fn behind(source: &Source, len: u64, path: &Path) -> bool {
    let offset = source.position.offset;

    len < offset
        && read::prefix_digest(path, offset, &source.purged)
            .is_ok_and(|digest| digest == Some(source.position.prefix))
}

/// The position past the lines of `survey`'s source that are equal by
/// content, redacted, to those the newest generation of the source at
/// `path` ingested (REC-07).
fn same_as_before(
    store: &Store,
    path: &str,
    survey: &Survey,
    redactor: &Redactor,
) -> Result<Position, IngestError> {
    let mut earlier = earlier_places(store, path)?.into_iter();
    let mut hash = Zeroed::new(&[]);
    let mut position = Position::start();
    for window in survey.windows()? {
        let (base, text) = window?;
        for line in read::lines_at(&text, base) {
            let Some(placed) = earlier.next() else {
                return Ok(position);
            };
            let was = text_of(store, &placed)?;
            if !repeat::same_content(&redactor.redact_line(line.text).text, &was) {
                return Ok(position);
            }
            let range = as_index(line.offset - base)..as_index(line.end - base);
            hash.update(text.as_bytes().get(range).unwrap_or_default());
            position = Position {
                offset: line.end,
                prefix: hash.digest(),
                lines: position.lines + 1,
                seen: 0,
            };
        }
    }

    Ok(position)
}

/// The places of the lines the newest generation of the source at `path`
/// ingested, in line order: those it skipped as equal to its
/// predecessor's, then its own.
fn earlier_places(store: &Store, path: &str) -> Result<Vec<Placed>, IngestError> {
    let mut places: Vec<Placed> = Vec::new();
    for generation in store.generations(path)? {
        let placed = store.placed(generation.id)?;
        let kept = placed
            .first()
            .map_or(generation.position.lines, |p| p.place.line - 1);
        places.truncate(as_index(kept));
        places.extend(placed);
    }

    Ok(places)
}

/// The redacted line the event `placed` holds, or, for a repeat
/// reference, the event it refers to; empty where purge removed it.
fn text_of(store: &Store, placed: &Placed) -> Result<String, IngestError> {
    let text = |address: Address| -> Result<Option<String>, IngestError> {
        Ok(store
            .event(address)?
            .and_then(|e| e.content)
            .and_then(|c| c["text"].as_str().map(str::to_owned)))
    };
    if placed.kind != EventKind::RepeatReference {
        return Ok(text(placed.address)?.unwrap_or_default());
    }
    let referred = store
        .event(placed.address)?
        .and_then(|e| e.content)
        .and_then(|c| c["repeats"].as_str().map(str::to_owned))
        .and_then(|a| Address::parse(&a).ok())
        .map(|(a, _)| a);

    Ok(referred
        .map(text)
        .transpose()?
        .flatten()
        .unwrap_or_default())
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

/// Records, in the device seat, a prompt match event for each of
/// `prompts`, a completion event for each background-end line in
/// `completions` (REC-28), and a hook
/// observation event for each hook observation the transcript's main
/// run still held, using up the prompt commitments and marking the
/// observations appended in the same transaction (REC-19, PRV-08).
fn record_observed(
    store: &mut Store,
    node: &Node,
    seen: &Seen<'_>,
    prompts: &[(Address, String, Outcome)],
    completions: &[(Address, String)],
    entropy: &mut dyn Entropy,
) -> Result<Recorded, IngestError> {
    let mut recorded = Recorded::default();
    let mut contents = Vec::new();
    let mut used = Vec::new();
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
    for (address, tool_use_id) in completions {
        contents.push((
            EventKind::CompletionEvent,
            json!({"event": address.to_string(), "tool_use_id": tool_use_id}),
        ));
    }
    // Live, the main run's run seat took them (REC-19).
    let pending = seen
        .main
        .filter(|_| seen.live.is_none())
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

mod plan;

#[cfg(test)]
mod tests;
