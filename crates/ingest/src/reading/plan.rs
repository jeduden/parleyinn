//! What an ingest will append, line by line (REC-04): which run each
//! line goes to, what becomes of a repeated line, and what each
//! decision leaves for the caller to audit.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use administration::home::Home;
use administration::node::Node;
use key::random::{Entropy, draw};
use provenance::{Classified, Classifier};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{AddressRange, WriterId};
use record::recall_result;
use redaction::{Redacted, Redactor};
use serde_json::{Value, json};
use store::{HeldContent, NewEvent, Place, Source, Store};

use super::found::{Findings, Found};
use super::{Named, Runs, with_causes};
use crate::completion::{self, Ending};
use crate::held::{self, Text};
use crate::long_text::LongText;
use crate::prompt::{self, Outcome, PromptLine};
use crate::read::{self, Line};
use crate::repeat::{self, Decision, Facts, Owner, Rule};
use crate::run::{Defaults, RunKey};
use crate::{IngestError, Inputs, content, in_time, place_of, turn_end, well_formed};

/// What every window of one ingest is read with.
pub(super) struct Read<'r> {
    pub(super) node: &'r Node,
    pub(super) home: &'r Home,
    pub(super) defaults: &'r Defaults,
    pub(super) redactor: &'r Redactor,
    /// The source's transcript generation.
    pub(super) generation: u64,
    /// The offset of each run's last line in the source.
    pub(super) last_of_run: &'r BTreeMap<RunKey, u64>,
    /// The source's path, and where its long lines are spooled.
    pub(super) path: &'r Path,
    pub(super) spools: &'r Path,
    /// Whether the ingest's deadline has passed (ENG-03).
    pub(super) passed: &'r dyn Fn() -> bool,
}

/// What an ingest will append, line by line, with what reading found.
#[derive(Default)]
pub(super) struct Plan {
    pub(super) events: Vec<NewEvent>,
    pub(super) places: Vec<Place>,
    /// For each event: its writer, whether a segment closes after it (a
    /// turn end, a subagent end or its run's last line), and the byte
    /// offset just past its line.
    pub(super) ends: Vec<(WriterId, bool, u64)>,
    /// Whether an ingest marker holds the line after the last.
    pub(super) hold: bool,
    /// What was found of each line, for the report.
    pub(super) found: Findings,
    /// The positions, lengths and harness UUIDs of those refused copies,
    /// whose bytes the consumed-prefix hash takes as zeros (SEC-31).
    pub(super) refused_places: Vec<Place>,
    /// The line number and end offset of the last line refused, so the
    /// ingest position moves past a refusal no recorded line follows.
    pub(super) refused_to: Option<(u64, u64)>,
    /// Each prompt line's event, by its index, with its `prompt_id` and
    /// what became of the prompt commitment it names (PRV-08).
    pub(super) prompts: Vec<(usize, String, Outcome)>,
    /// Each background-end line's event, by its index, with the tool-use
    /// id its opening field names (REC-28).
    pub(super) completions: Vec<(usize, String)>,
    /// The transcripts of the directory that could not be read to learn
    /// the `uuid`s they hold, by redacted name, with why (I6).
    pub(super) unread: Vec<crate::UnreadSource>,
    /// The redacted text of each long line's event, by its index.
    pub(super) long: BTreeMap<usize, LongText>,
}

impl Plan {
    /// Takes out the lines it planned, once they are appended or refused.
    /// What it could not read, and a hold, are the whole source's and stay.
    pub(super) fn clear(&mut self) {
        self.events.clear();
        self.places.clear();
        self.ends.clear();
        self.refused_places.clear();
        self.refused_to = None;
        self.long.clear();
        self.prompts.clear();
        self.completions.clear();
    }

    /// Notes what the parsed line `parsed`, just added as its own event,
    /// ends when it is a background-end line: the call whose tool-use id
    /// its opening field names, or, when its opening fields do not read,
    /// format drift, described through `redactor` (REC-28, REC-26).
    fn ending(&mut self, parsed: &Value, redactor: &Redactor) {
        match Ending::of(parsed) {
            Some(Ending::Ended(id)) => self.completions.push((self.events.len() - 1, id)),
            Some(Ending::Drift) => {
                let drift = completion::drift(parsed).describe(&|t| redactor.redact_text(t).text);
                self.found.add(self.events.len() - 1, Found::Drift(drift));
            }
            None => {}
        }
    }
}

/// Decides what becomes of each line an ingest reads.
pub(super) struct Planner<'a> {
    named: &'a Named,
    inputs: &'a Inputs,
    held_since: Option<u64>,
    /// The `uuid`s the directory's other transcripts hold, read once a
    /// fork's line needs them.
    siblings: Option<Siblings>,
    /// Harness UUIDs whose event content a purge erased, in any
    /// transcript source of this directory, loaded once for this plan.
    purged: BTreeSet<String>,
    /// The byte lengths of the directory's purged lines that keep no
    /// `uuid`, which no refusal reaches.
    unrefusable: BTreeSet<u64>,
    /// Whether a fork observation names each ingested run's harness
    /// session, by writer.
    forked: BTreeMap<WriterId, bool>,
    /// Whether ingest has read another transcript of the directory,
    /// whose events a line could repeat.
    others: bool,
    /// The prompt commitments, by harness session and `prompt_id`, a
    /// line this ingest read used up.
    used: BTreeSet<(String, String)>,
    /// Whether the MCP server ingests live, its lines witnessed.
    live: bool,
    /// Whether the last line decided, a witnessed one, repeats another
    /// transcript's event and is recorded as its own (REC-04).
    witnessed_repeat: bool,
}

impl<'a> Planner<'a> {
    pub(super) fn new(
        store: &Store,
        named: &'a Named,
        inputs: &'a Inputs,
        source: &Source,
        runs: &Runs<'_>,
    ) -> Result<Self, IngestError> {
        let others = store.shares_directory(&named.directory, &named.path)?;
        let purged = store.purged_lines(&named.directory)?;
        let forked = runs
            .sessions
            .iter()
            .map(|(w, s)| (*w, inputs.forks.contains(s)))
            .collect();

        Ok(Self {
            named,
            inputs,
            held_since: source.held_since,
            siblings: None,
            purged: purged.uuids,
            unrefusable: purged.lengths_without_uuid,
            forked,
            others,
            used: BTreeSet::new(),
            live: runs.live(),
            witnessed_repeat: false,
        })
    }

    /// Plans `lines`, the lines after line `before` of the source, in
    /// order, until one is held, into `plan`. Whether the deadline passed
    /// first, as a fork's line needed the directory's other transcripts:
    /// that line and those after it are left to the next ingest.
    #[expect(
        clippy::too_many_arguments,
        reason = "one window's lines, what every window is read with, and what they are planned with"
    )]
    pub(super) fn plan(
        &mut self,
        store: &mut Store,
        runs: &mut Runs<'_>,
        classifier: &mut Classifier<'_>,
        read: &Read<'_>,
        lines: &[Line<'_>],
        before: u64,
        plan: &mut Plan,
        entropy: &mut dyn Entropy,
    ) -> Result<bool, IngestError> {
        let mut cut = false;
        for (number, line) in (before + 1..).zip(lines) {
            let parsed: Value = serde_json::from_str(line.text).unwrap_or(Value::Null);
            let key = read.defaults.key(&parsed);
            let writer = runs.ensure(store, read.node, read.home, &key, entropy)?;
            self.forked
                .insert(writer, self.inputs.forks.contains(&key.harness_session));
            let classified = classifier.line(line.text);
            let (mut long, redacted) = redacted(line, read)?;
            let class = class_of(&classified);
            let copied = copied(store, class, &redacted.text, long.as_mut())?;
            let decision = if copied == Some(Copied::Recalled) {
                Decision::RecallResultRefused
            } else {
                let text = (redacted.text.as_str(), long.as_mut());
                match self.decide(store, &parsed, &key, text, read.passed) {
                    Err(IngestError::DeadlinePassed) => {
                        cut = true;
                        break;
                    }
                    decided => decided?,
                }
            };
            if decision == Decision::Hold {
                plan.hold = true;
                break;
            }
            let before = plan.events.len();
            if let Some(refused) = refusal(&decision) {
                plan.found.add(before, refused);
                plan.refused_places.push(Place {
                    line: number,
                    offset: line.offset,
                    length: line.end - line.offset,
                    uuid: kept_uuid(&parsed, read.redactor),
                });
                plan.refused_to = Some((number, line.end));
                continue;
            }
            if self.unchecked(line, &parsed, read.redactor) {
                plan.found.add(before, Found::Unchecked);
            }
            if std::mem::take(&mut self.witnessed_repeat) {
                plan.found.add(before, Found::WitnessedRepeat);
            }
            let user = matches!(classified, Classified::Line(Provenance::User, _));
            let referenced = matches!(decision, Decision::Reference { .. });
            if copied.is_some() && !referenced {
                plan.found.add(before, Found::PossibleCopy);
            }
            let prompt = self.prompt(store, &parsed, &key, user, &decision, read)?;
            let last = read.last_of_run.get(&key) == Some(&line.offset);
            let at = Planned {
                writer,
                last,
                generation: read.generation,
                number,
                line,
                parsed: &parsed,
            };
            plan.add(at, classified, redacted, decision, read.redactor, entropy)?;
            if let Some(text) = long.filter(|_| !referenced) {
                plan.long.insert(plan.events.len() - 1, text);
            }
            if let Some((prompt_id, outcome)) = prompt {
                plan.prompts
                    .push((plan.events.len() - 1, prompt_id, outcome));
            }
            if !referenced {
                plan.ending(&parsed, read.redactor);
            }
        }
        plan.unread = self.unread(read.redactor);

        Ok(cut)
    }

    /// What the parsed line `line` of the run `key`, classed `user` when
    /// `user`, does to the prompt commitment its `prompt_id` names, when
    /// it is a prompt line recorded as its own event (PRV-08).
    fn prompt(
        &mut self,
        store: &Store,
        line: &Value,
        key: &RunKey,
        user: bool,
        decision: &Decision,
        read: &Read<'_>,
    ) -> Result<Option<(String, Outcome)>, IngestError> {
        if matches!(decision, Decision::Reference { .. }) {
            return Ok(None);
        }
        let Some(prompt_line) = PromptLine::of(line) else {
            return Ok(None);
        };
        let id = (key.harness_session.clone(), prompt_line.prompt_id.clone());
        let commitment = store.prompt_commitment(&id.0, &id.1)?;
        let redact = |text: &str| read.redactor.redact_text(text).text;
        let outcome = prompt::outcome(
            commitment.as_ref(),
            self.used.contains(&id),
            user,
            &prompt_line,
            &redact,
        );
        if outcome.is_some() {
            self.used.insert(id);
        }

        Ok(outcome.map(|o| (prompt_line.prompt_id, o)))
    }

    /// What becomes of the parsed line `line` of the run `key`, whose
    /// redacted text is `redacted`, or, for a long line, in `long`
    /// (REC-04). Fails with [`IngestError::DeadlinePassed`] rather than
    /// decide by a part of what the other transcripts hold.
    fn decide(
        &mut self,
        store: &Store,
        line: &Value,
        key: &RunKey,
        (redacted, long): (&str, Option<&mut LongText>),
        passed: &dyn Fn() -> bool,
    ) -> Result<Decision, IngestError> {
        let Some(uuid) = line["uuid"].as_str() else {
            return Ok(Decision::Own);
        };
        if self.purged.contains(uuid) {
            return Ok(Decision::Refused);
        }
        if self.live {
            return self.decide_witnessed(store, uuid, key, passed);
        }
        let mut owner = self.owner(store, uuid)?;
        // What the two are compared by, when either is too long to hold.
        let mut compared = redacted.to_owned();
        if let Some((owner, skeletal)) = owner.as_mut() {
            if let Some(long) = long {
                compared = long.comparable()?;
                owner.text = comparable(&owner.text, *skeletal)?;
            } else if *skeletal {
                compared = comparable(redacted, false)?;
            }
        }
        let owner = owner.map(|(owner, _)| owner);
        let fork = self.inputs.forks.contains(&key.harness_session);
        let in_other_transcript =
            fork && owner.is_none() && self.siblings(passed)?.all.contains(uuid);
        let facts = Facts {
            owner,
            harness_fork: fork,
            in_other_transcript,
            held_since: self.held_since,
            now: self.inputs.now_ms,
        };

        Ok(repeat::decide(&facts, &compared))
    }

    /// Whether the recorded line `line`, parsed as `parsed`, may repeat a
    /// purged line no refusal reaches: it keeps no `uuid` and has the
    /// byte length of a purged line of the directory kept without one
    /// (REC-07).
    fn unchecked(&self, line: &Line<'_>, parsed: &Value, redactor: &Redactor) -> bool {
        self.unrefusable.contains(&(line.end - line.offset))
            && kept_uuid(parsed, redactor).is_none()
    }

    /// What becomes of a witnessed line: never a repeat reference
    /// (REC-04). One whose `uuid` another transcript's event holds is its
    /// own event, counted for the caller to audit, and refused when that
    /// event was purged. Before any event holds it, a fork's line is held
    /// for a transcript another MCP server holds a session binding for,
    /// and never for one no server does: it is its own event at once,
    /// counted when another transcript holds its `uuid`.
    fn decide_witnessed(
        &mut self,
        store: &Store,
        uuid: &str,
        key: &RunKey,
        passed: &dyn Fn() -> bool,
    ) -> Result<Decision, IngestError> {
        let named = self.named;
        let held = if self.others {
            store.line_owner(&named.directory, uuid, &named.path)?
        } else {
            None
        };
        if let Some(address) = held {
            let purged = store
                .held_line(address)?
                .is_some_and(|line| matches!(line.content, HeldContent::Erased));
            if purged {
                return Ok(Decision::Refused);
            }
            self.witnessed_repeat = true;
            return Ok(Decision::Own);
        }
        let fork = self.inputs.forks.contains(&key.harness_session);
        let repeated = fork && self.siblings(passed)?.all.contains(uuid);
        let facts = Facts {
            owner: None,
            harness_fork: fork,
            in_other_transcript: repeated && self.siblings(passed)?.served.contains(uuid),
            held_since: self.held_since,
            now: self.inputs.now_ms,
        };
        // No event owns it, so no text is compared.
        let decision = repeat::decide(&facts, "");
        // A fork's line recorded at once, though another transcript
        // holds its `uuid`, is counted for the caller to audit.
        self.witnessed_repeat = repeated && decision == Decision::Own;

        Ok(decision)
    }

    /// The event of another transcript of the directory that first
    /// recorded the line `uuid` names, if an ingested run holds one, and
    /// whether its text is what a long line is compared by.
    fn owner(&self, store: &Store, uuid: &str) -> Result<Option<(Owner, bool)>, IngestError> {
        let named = self.named;
        if !self.others {
            return Ok(None);
        }
        // An event a place names is an ingested run's, and holds its
        // line until purge removes it.
        let found = store
            .line_owner(&named.directory, uuid, &named.path)?
            .map(|address| {
                let fork = self.forked.get(&address.writer).copied();
                store.held_line(address).map(|line| (address, fork, line))
            })
            .transpose()?;
        let Some((address, Some(fork), Some(line))) = found else {
            return Ok(None);
        };
        let text = held::text(address, line.content, self.inputs.longest())?;
        let purged = text.is_none();
        let (text, skeletal) = text.map_or_else(Default::default, |t| (t.text, t.skeletal));

        Ok(Some((
            Owner {
                purged,
                address,
                provenance: line.provenance,
                text,
                harness_fork: fork,
            },
            skeletal,
        )))
    }

    /// What the planner could not read of the directory's other
    /// transcripts, named as the redactor shows them.
    fn unread(&self, redactor: &Redactor) -> Vec<crate::UnreadSource> {
        let Some(siblings) = &self.siblings else {
            return Vec::new();
        };
        siblings
            .unread
            .iter()
            .map(|(path, why)| crate::UnreadSource {
                name: redactor
                    .redact_text(&path.file_stem().unwrap_or_default().to_string_lossy())
                    .text,
                why: why.clone(),
            })
            .collect()
    }

    /// The `uuid`s the directory's other transcripts hold, kept once all
    /// are read; fails when the deadline has `passed` before.
    fn siblings(&mut self, passed: &dyn Fn() -> bool) -> Result<&Siblings, IngestError> {
        let read = match self.siblings.take() {
            Some(read) => read,
            None => sibling_uuids(
                &self.named.directory,
                &self.named.path,
                &self.inputs.served,
                passed,
            )?,
        };

        Ok(self.siblings.insert(read))
    }
}

/// What the report counts a line refused by `decision` as; none for a
/// line recorded or held.
fn refusal(decision: &Decision) -> Option<Found> {
    match decision {
        Decision::Refused => Some(Found::Refused),
        Decision::RecallResultRefused => Some(Found::RecallResultRefused),
        _ => None,
    }
}

/// What a line holds of an event a purge erased, as the envelopes in it
/// tell (SEC-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Copied {
    /// It is a recall result that names one: a copy, never recorded.
    Recalled,
    /// It names one, and is no recall result of it: it may hold a copy,
    /// so it is recorded and its address reported.
    Possibly,
}

/// What a line of `class` holds of the events a purge erased: `text`, its
/// redacted text, or the whole of `long`, of which `text` is only the
/// head. None when no envelope in it names an erased event.
///
/// A long line is one that does not fit in a window of
/// [`read::WINDOW_BYTES`], 8 MiB, not one past the payload threshold. No
/// recall result does: RCL-03 forbids a cap under which one would, and a
/// test beside the cap, `mcp::expand::CAP`, holds it to that. So every
/// recall result is told here in full, and what does come as `long`
/// possibly holds a copy, whatever its class. That never refuses it: it is
/// recorded whole, and its address reported, even where the landmark it
/// quotes was derived after the purge.
fn copied(
    store: &Store,
    class: &Provenance,
    text: &str,
    long: Option<&mut LongText>,
) -> Result<Option<Copied>, IngestError> {
    if let Some(long) = long {
        let erased = |named: &BTreeSet<AddressRange>| Ok(!store.erased_among(named)?.is_empty());
        return Ok(long.names_any(&erased)?.then_some(Copied::Possibly));
    }
    let named = recall_result::named_events(class, text);
    let erased = store.erased_among(&named.iter().map(|n| n.range).collect())?;
    // A landmark derived after a purge says so and holds nothing of it.
    let copied = named.iter().filter(|n| {
        let erased = erased.get(&n.range).copied().unwrap_or_default();
        erased as u64 > n.purged
    });

    Ok(copied
        .map(|n| match n.recalled {
            true => Copied::Recalled,
            false => Copied::Possibly,
        })
        .min())
}

/// The text of `line` redacted, or, of a long one, the whole and the head
/// of it (SEC-05, SEC-08).
fn redacted(line: &Line<'_>, read: &Read<'_>) -> Result<(Option<LongText>, Redacted), IngestError> {
    let Some(long) = &line.long else {
        return Ok((None, read.redactor.redact_line(line.text)));
    };
    let (text, head) = LongText::redact(read.path, read.spools, long, read.redactor)?;

    Ok((Some(text), head))
}

/// The class a line `classified` is recorded under.
fn class_of(classified: &Classified) -> &Provenance {
    match classified {
        Classified::Unparsed(_) => &Provenance::Unparsed,
        Classified::Line(class, _) => class,
    }
}

/// The `uuid`s the transcripts of a directory but one hold.
#[derive(Debug, Default)]
struct Siblings {
    /// Every one.
    all: BTreeSet<String>,
    /// Those of transcripts another MCP server holds a session binding
    /// for.
    served: BTreeSet<String>,
    /// Each directory or transcript that could not be read, with why:
    /// the lines read before a failure stay in the sets above.
    unread: Vec<(PathBuf, String)>,
}

/// Every `uuid` the transcripts in `directory` but `path` hold, and
/// those of the transcripts in `served`. What cannot be read holds none,
/// and is kept in [`Siblings::unread`] for the caller to count (I6, I9).
/// Fails when the deadline has `passed` before all are read, looked at
/// before each transcript and after each of its lines (ENG-03).
fn sibling_uuids(
    directory: &str,
    path: &str,
    served: &BTreeSet<PathBuf>,
    passed: &dyn Fn() -> bool,
) -> Result<Siblings, IngestError> {
    let listing = std::fs::read_dir(directory).map(|e| e.map(|entry| entry.map(|e| e.path())));

    sibling_uuids_of(listing, directory, path, served, passed)
}

/// [`sibling_uuids`] of the entries `listing` gives for `directory`.
fn sibling_uuids_of(
    listing: std::io::Result<impl Iterator<Item = std::io::Result<PathBuf>>>,
    directory: &str,
    path: &str,
    served: &BTreeSet<PathBuf>,
    passed: &dyn Fn() -> bool,
) -> Result<Siblings, IngestError> {
    let mut found = Siblings::default();
    let entries = match listing {
        Ok(entries) => entries,
        Err(e) => {
            found
                .unread
                .push((PathBuf::from(directory), with_causes(&e)));
            return Ok(found);
        }
    };
    let served: BTreeSet<PathBuf> = served.iter().map(|p| canonical(p)).collect();
    for entry in entries {
        let other = match entry {
            Ok(other) => other,
            Err(e) => {
                found
                    .unread
                    .push((PathBuf::from(directory), with_causes(&e)));
                continue;
            }
        };
        if other.to_string_lossy() == path || other.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        in_time(passed)?;
        let bound = served.contains(&canonical(&other));
        match uuids(&other, bound, &mut found, passed) {
            Ok(true) => {}
            Ok(false) => return Err(IngestError::DeadlinePassed),
            Err(e) => found.unread.push((other, with_causes(&e))),
        }
    }

    Ok(found)
}

/// What `text` is compared by, `skeletal` when it is that already.
fn comparable(text: &str, skeletal: bool) -> Result<String, IngestError> {
    let text = Text {
        text: text.to_owned(),
        skeletal,
    };

    Ok(text.comparable()?)
}

/// Adds to `found` each `uuid` the transcript at `path` holds, a line at a
/// time; `bound` when an MCP server holds a session binding for it.
/// Whether it read on to the end: it stops once the deadline has `passed`.
fn uuids(
    path: &Path,
    bound: bool,
    found: &mut Siblings,
    passed: &dyn Fn() -> bool,
) -> std::io::Result<bool> {
    let mut in_time = true;
    read::each_line(path, 0, u64::MAX, &mut |line, _| {
        let parsed: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        if let Some(uuid) = parsed["uuid"].as_str() {
            found.all.insert(uuid.to_owned());
            if bound {
                found.served.insert(uuid.to_owned());
            }
        }
        in_time = !passed();

        in_time
    })
    // A line with no skeleton holds no `uuid` to find, and is counted
    // `unparsed` where it is recorded.
    .map(|_| in_time)
}

/// The line's `uuid`, kept beside its place only when redaction leaves
/// it whole, so a place carries no secret (SEC-08).
fn kept_uuid(parsed: &Value, redactor: &Redactor) -> Option<String> {
    let uuid = parsed["uuid"].as_str()?;

    (redactor.redact_text(uuid).text == uuid).then(|| uuid.to_owned())
}

/// `path` with its links resolved, or as it is when it cannot be.
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// One line a plan takes.
struct Planned<'p, 'a> {
    writer: WriterId,
    /// Whether it is its run's last line.
    last: bool,
    generation: u64,
    number: u64,
    line: &'p Line<'a>,
    parsed: &'p Value,
}

impl Plan {
    /// Adds the line `at`, classed as `classified` and redacted to
    /// `redacted`, as `decision` says.
    fn add(
        &mut self,
        at: Planned<'_, '_>,
        classified: Classified,
        redacted: Redacted,
        decision: Decision,
        redactor: &Redactor,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        let limited = Cell::new(0);
        let describe = |text: &str| {
            let redacted = redactor.redact_text(text);
            limited.set(limited.get() + usize::from(redacted.limited));
            redacted.text
        };
        let mut found = Vec::new();
        let (kind, provenance, drift) = match classified {
            Classified::Unparsed(drift) => {
                found.push(Found::Unparsed);
                (EventKind::UnparsedLine, Provenance::Unparsed, drift)
            }
            Classified::Line(provenance, drift) => (EventKind::TranscriptLine, provenance, drift),
        };
        found.extend(drift.map(|d| Found::Drift(d.describe(&describe))));
        found.extend((0..limited.get()).map(|_| Found::ScanLimited));
        let end = at.last || turn_end(at.parsed) || provenance == Provenance::SubagentResult;
        let mut place = place_of(at.generation, at.number);
        let (kind, provenance, content) = match decision {
            Decision::Reference {
                owner,
                provenance,
                rule,
            } => {
                found.push(Found::Reference);
                if rule == Rule::FirstRecorded {
                    found.push(Found::Chosen(owner.writer, at.writer));
                }
                place["repeats"] = json!(owner.to_string());
                (EventKind::RepeatReference, provenance, place)
            }
            other => {
                found.extend((other == Decision::Conflict).then_some(Found::Conflict));
                found.extend((other == Decision::Released).then_some(Found::Released));
                let content = content(place, &redacted.text, redacted.rules.len());
                let rules = redacted.rules;
                found.extend((!rules.is_empty()).then_some(Found::Redactions(rules)));
                found.extend(redacted.limited.then_some(Found::ScanLimited));
                (kind, provenance, content)
            }
        };
        let before = self.events.len();
        for found in found {
            self.found.add(before, found);
        }
        self.events.push(NewEvent {
            kind,
            provenance,
            content,
            commitment_key: CommitmentKey::from_bytes(draw(entropy).map_err(IngestError::Key)?),
            // Read from the line's own structure, as its class is; the
            // timestamp only when well formed, so it carries no secret.
            transcript_timestamp: at.parsed["timestamp"]
                .as_str()
                .filter(|t| well_formed(t))
                .map(str::to_owned),
        });
        self.places.push(Place {
            line: at.number,
            offset: at.line.offset,
            length: at.line.end - at.line.offset,
            uuid: kept_uuid(at.parsed, redactor),
        });
        self.ends.push((at.writer, end, at.line.end));

        Ok(())
    }
}

#[cfg(test)]
mod tests;
