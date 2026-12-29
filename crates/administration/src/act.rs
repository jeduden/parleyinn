//! Principal acts at the CLI (OWN-02, OWN-11, OWN-12, OWN-22): each an
//! `operator` event naming its class and its principal surface, in the
//! writer of this node's device seat in its personal room or, for a
//! pin's acts and an ask for a run's join, in the room it acts on.
//!
//! - Every verb that writes one refuses unless its standard input and
//!   output are a terminal, before any other check (OWN-12).
//! - A widening act is refused while managed policy requires an
//!   authenticator, as presence proofs come later (SEC-22), and while
//!   managed policy fails, since what it would require is unknown.
//! - A widening act but the risk acceptance itself is refused unless
//!   the standing risk acceptance names every residual risk a run on
//!   the node leaves open (OWN-22). No run records a sandbox state yet,
//!   so every run counts as unsandboxed and leaves every risk open.
//!
//! Before PRV-10 ships nothing signs an act: its principal surface
//! tells it from a room act (OWN-02).

use std::collections::BTreeSet;
use std::fmt;

use key::certificate::{SeatCertificate, SeatKind};
use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::Digest;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Map, Value, json};
use store::{NewEvent, Owing, Store};

use crate::node::Node;
use crate::purge::{self, kept::KeptActs};
use crate::quarantine::{self, Selector};
use crate::role::Role;
use crate::{AdminError, join};

/// The principal surface every act here is taken at: the CLI at a
/// terminal (OWN-02).
pub const PRINCIPAL_SURFACE: &str = "cli";

/// The act that turns capture off, and the one that turns it on again
/// (ADM-02).
const CAPTURE_OFF: &str = "capture_off";
const CAPTURE_ON: &str = "capture_on";

/// The risk every risk acceptance names besides the open ones (OWN-22).
pub const FORGEABLE: &str = "an unsandboxed agent can forge this risk acceptance itself";

/// A principal act's class (OWN-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Cut,
    Neutral,
    Widening,
}

impl Class {
    /// Its name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Neutral => "neutral",
            Self::Widening => "widening",
        }
    }
}

/// The class of the act named `name`: a principal act no requirement
/// names is widening (OWN-11), and so is a quarantine by its name alone:
/// what it removes decides its class, which the act states (SEC-12).
#[must_use]
pub fn class_of(name: &str) -> Class {
    match name {
        "counter_ack" | crate::pin::UNPIN_VERDICT => Class::Neutral,
        "risk_acceptance_withdraw" | CAPTURE_ON => Class::Cut,
        _ => Class::Widening,
    }
}

/// The class of the recorded act named `name` that holds `content`. A
/// quarantine states its own, and one that does not say it is widening
/// counts as cut: only an act taken as widening may remove anything from
/// a restore block (SEC-12).
pub(crate) fn recorded_class(name: &str, content: &Value) -> Class {
    let stated = content.get("class").and_then(Value::as_str);
    if name == quarantine::ADD && stated != Some(Class::Widening.as_str()) {
        Class::Cut
    } else {
        class_of(name)
    }
}

/// One of the residual risks of §6.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResidualRisk {
    R1,
    R2,
    R3,
    R4,
    R5,
    R6,
    R7,
    R8,
}

/// Every residual risk, in order.
pub const RESIDUAL_RISKS: [ResidualRisk; 8] = [
    ResidualRisk::R1,
    ResidualRisk::R2,
    ResidualRisk::R3,
    ResidualRisk::R4,
    ResidualRisk::R5,
    ResidualRisk::R6,
    ResidualRisk::R7,
    ResidualRisk::R8,
];

impl ResidualRisk {
    /// Its id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::R1 => "R1",
            Self::R2 => "R2",
            Self::R3 => "R3",
            Self::R4 => "R4",
            Self::R5 => "R5",
            Self::R6 => "R6",
            Self::R7 => "R7",
            Self::R8 => "R8",
        }
    }

    /// What it is, in §6.1's words, shortened.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::R1 => "the agent types into the harness's own prompt to approve itself",
            Self::R2 => {
                "the agent edits the harness's settings or hooks, or replaces ParleyInn's executables"
            }
            Self::R3 => {
                "the agent writes to, deletes or rolls back the home, or signs with its keys"
            }
            Self::R4 => {
                "the agent shows a harmless screen while a widening act waits for confirmation"
            }
            Self::R5 => "the agent reads every room from the store, unenveloped",
            Self::R6 => "the agent uses cut acts against other agents",
            Self::R7 => "the agent confirms widening acts at a terminal",
            Self::R8 => {
                "the agent appends to a harness transcript or runs a hook handler with its own input"
            }
        }
    }

    /// The risk `id` names.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        RESIDUAL_RISKS.into_iter().find(|r| r.id() == id)
    }
}

impl fmt::Display for ResidualRisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.id(), self.text())
    }
}

/// A principal act this node's CLI takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Acknowledge the counters through the audit entry `through` names
    /// by number and hash, the log's last when the act was taken; none
    /// when the log held no entry (OPS-03). Neutral.
    CounterAck { through: Option<(u64, Digest)> },
    /// Accept the principal's configuration whose text has `digest`,
    /// recording the settings it sets (ADM-04); widening.
    ConfigurationAccept { digest: Digest, settings: Value },
    /// Accept the residual risks `risks` (OWN-22); widening, but exempt
    /// from OWN-22's condition.
    RiskAcceptanceRecord { risks: BTreeSet<ResidualRisk> },
    /// Withdraw the risk acceptance; a cut act.
    RiskAcceptanceWithdraw,
    /// Bind a repository's identity by hand, or rebind it after a change
    /// (LANE-02): `identity` holds the commit it binds to as
    /// `repository`, or a provisional one as `repository_provisional`.
    /// Widening. It names the worktree by a keyed digest, never a path: the
    /// act replicates.
    RepositoryBind { identity: Value },
    /// Quarantine what `selector` selects, for `reason` (SEC-12): an act
    /// of class `class`, widening when it removes a pin, a pin version or
    /// a landmark from a restore block, else cut. A cut one names in
    /// `seen`, for each other room with a pin it matches a version of, the
    /// newest version of those pins when it was recorded: no event cites
    /// the chain head of a writer in another room, so nothing else tells
    /// which versions came after it.
    QuarantineAdd {
        selector: Selector,
        reason: String,
        class: Class,
        seen: Vec<Address>,
    },
    /// Release the quarantine `selector` added (SEC-12); widening.
    QuarantineRelease { selector: Selector },
    /// Purge the content of `ranges`, each `<writer>:<first>-<last>`,
    /// stating `reason` if the principal gave one (ADM-07); widening.
    /// `scope` names what chose the ranges, when it was no range.
    Purge {
        ranges: Vec<String>,
        scope: Option<String>,
        reason: Option<String>,
    },
    /// Reinstate from a backup's copy the events of `ranges`, each
    /// `<writer>:<first>-<last>`, which count as received (ADM-06);
    /// widening.
    BackupRestore { ranges: Vec<String> },
    /// Ingest the transcript the principal named on `parinn ingest
    /// --path` from outside the transcript roots (REC-22, SEC-18);
    /// widening. It names the resolved path by its digest, never the
    /// path: the act replicates.
    IngestPath { path_digest: Digest },
    /// Add a pin: `text`, verbatim, of `pin_type` and `priority` to the
    /// room `room` (PIN-01, PIN-03). Widening: it adds to what restores.
    PinAdd {
        room: String,
        pin_type: String,
        priority: u64,
        text: String,
    },
    /// Add a version to the pin whose creating event is at `pin`: `text`,
    /// verbatim (PIN-04). Widening, as adding the pin was.
    PinEdit { pin: Address, text: String },
    /// Unpin the pin whose creating event is at `pin` (PIN-01), a pin of
    /// any type but `verdict`. Widening: it is the principal's own pin
    /// from its own device seat (OWN-12).
    PinUnpin { pin: Address },
    /// Unpin the verdict pin whose creating event is at `pin`. Neutral
    /// (OWN-11, OWN-12).
    VerdictUnpin { pin: Address },
    /// Ask for a run to join the room `room` (LANE-23): the run whose
    /// run seat in the personal room is `personal_room_seat`, that seat
    /// alone, and the subagents that join under its join. Widening, and it
    /// says it covers them and the branches the room names later. It
    /// assigns the seat the run joins with the contributor role; a
    /// subagent's seat has that seat's role, with no assignment of its own
    /// (LANE-16).
    JoinAsk {
        room: RoomId,
        personal_room_seat: SeatId,
    },
    /// Turn capture off on this node (ADM-02): `parinn uninstall` records
    /// it before it removes the hook registrations. It stops this node
    /// recording its own runs' events, so it is widening whatever verb
    /// carries it (OWN-11).
    CaptureOff,
    /// Turn capture on again on this node (ADM-02); a cut act (OWN-11).
    CaptureOn,
}

impl Act {
    /// Its name in the record.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::CounterAck { .. } => "counter_ack",
            Self::ConfigurationAccept { .. } => "configuration_accept",
            Self::RiskAcceptanceRecord { .. } => "risk_acceptance_record",
            Self::RiskAcceptanceWithdraw => "risk_acceptance_withdraw",
            Self::RepositoryBind { .. } => "repository_bind",
            Self::QuarantineAdd { .. } => quarantine::ADD,
            Self::QuarantineRelease { .. } => quarantine::RELEASE,
            Self::Purge { .. } => purge::ACT,
            Self::BackupRestore { .. } => "backup_restore",
            Self::IngestPath { .. } => "ingest_path",
            Self::PinAdd { .. } => crate::pin::ADD,
            Self::PinEdit { .. } => crate::pin::EDIT,
            Self::PinUnpin { .. } => crate::pin::UNPIN,
            Self::VerdictUnpin { .. } => crate::pin::UNPIN_VERDICT,
            Self::JoinAsk { .. } => join::ASK,
            Self::CaptureOff => CAPTURE_OFF,
            Self::CaptureOn => CAPTURE_ON,
        }
    }

    /// Its class (OWN-11).
    #[must_use]
    pub fn class(&self) -> Class {
        match self {
            Self::QuarantineAdd { class, .. } => *class,
            _ => class_of(self.name()),
        }
    }

    /// Its event's content: its name, class and principal surface, and
    /// what it acts with.
    #[must_use]
    pub fn content(&self) -> Value {
        let mut content = Map::new();
        content.insert("act".into(), json!(self.name()));
        content.insert("class".into(), json!(self.class().as_str()));
        content.insert("principal_surface".into(), json!(PRINCIPAL_SURFACE));
        match self {
            Self::CounterAck { through } => {
                content.insert("audit_entry".into(), json!(through.map(|(n, _)| n)));
                if let Some((_, hash)) = through {
                    content.insert("audit_hash".into(), json!(hash.to_hex()));
                }
            }
            Self::ConfigurationAccept { digest, settings } => {
                content.insert("digest".into(), json!(digest.to_hex()));
                content.insert("settings".into(), settings.clone());
            }
            Self::RiskAcceptanceRecord { risks } => {
                let ids: Vec<&str> = risks.iter().map(|r| r.id()).collect();
                content.insert("risks".into(), json!(ids));
                content.insert("forgeable".into(), json!(FORGEABLE));
            }
            Self::RiskAcceptanceWithdraw | Self::CaptureOff | Self::CaptureOn => {}
            Self::RepositoryBind { identity } => {
                content.extend(identity.as_object().cloned().unwrap_or_default());
            }
            Self::QuarantineAdd {
                selector,
                reason,
                class,
                seen,
            } => {
                content.insert("selector".into(), selector.to_value());
                content.insert("reason".into(), json!(reason));
                content.extend(seen_field(*class, seen));
            }
            Self::QuarantineRelease { selector } => {
                content.insert("selector".into(), selector.to_value());
            }
            Self::Purge {
                ranges,
                scope,
                reason,
            } => {
                content.insert("ranges".into(), json!(ranges));
                if let Some(scope) = scope {
                    content.insert("scope".into(), json!(scope));
                }
                if let Some(reason) = reason {
                    content.insert("reason".into(), json!(reason));
                }
            }
            Self::BackupRestore { ranges } => {
                content.insert("ranges".into(), json!(ranges));
            }
            Self::IngestPath { path_digest } => {
                content.insert("path_digest".into(), json!(path_digest.to_hex()));
            }
            Self::PinAdd {
                room,
                pin_type,
                priority,
                text,
            } => {
                content.insert("room".into(), json!(room));
                content.insert("pin_type".into(), json!(pin_type));
                content.insert("priority".into(), json!(priority));
                content.insert("text".into(), json!(text));
            }
            Self::PinEdit { pin, text } => {
                content.insert("pin".into(), json!(pin.to_string()));
                content.insert("text".into(), json!(text));
            }
            Self::PinUnpin { pin } | Self::VerdictUnpin { pin } => {
                content.insert("pin".into(), json!(pin.to_string()));
            }
            Self::JoinAsk {
                room,
                personal_room_seat,
            } => content.extend(ask_fields(*room, *personal_room_seat)),
        }

        Value::Object(content)
    }
}

/// What an ask for the run of `seat`, its run seat in the personal room,
/// to join `room` names. The role is the one the owner's act gives the
/// seat (LANE-16), recorded here so that it derives from the record once
/// room acts are checked against roles (M7).
fn ask_fields(room: RoomId, seat: SeatId) -> [(String, Value); 4] {
    [
        ("room".to_owned(), json!(room.to_string())),
        (join::PERSONAL_ROOM_SEAT.to_owned(), json!(seat.to_string())),
        ("role".to_owned(), json!(Role::Contributor.as_str())),
        ("covers".to_owned(), json!(join::COVERS)),
    ]
}

/// The field that names `seen`, the last versions a cut quarantine had
/// seen in other rooms. It is there when it had seen none too, so that one
/// lost is told; a widening one spares no version, so it has none.
fn seen_field(class: Class, seen: &[Address]) -> Option<(String, Value)> {
    let named: Vec<String> = seen.iter().map(ToString::to_string).collect();

    (class == Class::Cut).then(|| (quarantine::SEEN.to_owned(), json!(named)))
}

/// A principal act as the record holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// The writer that holds it: with `seq`, its address.
    pub writer: WriterId,
    pub seq: Seq,
    pub name: String,
    pub class: Class,
    pub content: Value,
}

/// The principal acts in the writer of `node`'s device seat in its
/// personal room, in seq order.
///
/// # Errors
///
/// Fails when the store does.
pub fn acts(store: &Store, node: &Node) -> Result<Vec<Recorded>, AdminError> {
    let devices = quarantine::device_writers(store, node.personal_room())?;

    acts_in(
        store,
        &KeptActs::read(store, &devices)?,
        node.device_writer(),
    )
}

/// The principal acts in `writer`, in seq order, a purged one holding
/// what `kept` holds of it (ADM-07).
///
/// # Errors
///
/// Fails when the store does.
pub fn acts_in(
    store: &Store,
    kept: &KeptActs,
    writer: WriterId,
) -> Result<Vec<Recorded>, AdminError> {
    Ok(recorded(writer, kept.acts(store, writer)?))
}

/// The principal acts of `writer` whose contents, each with its seq, are
/// `held`, in the same order. A content that names no act is none.
fn recorded(writer: WriterId, held: Vec<(Seq, Value)>) -> Vec<Recorded> {
    held.into_iter()
        .filter_map(|(seq, content)| {
            let name = content.get("act")?.as_str()?.to_owned();
            Some(Recorded {
                writer,
                seq,
                class: recorded_class(&name, &content),
                name,
                content,
            })
        })
        .collect()
}

/// The last act named `name` among `acts`.
fn last<'a>(acts: &'a [Recorded], name: &str) -> Option<&'a Recorded> {
    acts.iter().rev().find(|a| a.name == name)
}

/// The audit entry the counters were last acknowledged through, by
/// number and hash; none when they never were, or when the log held no
/// entry then.
#[must_use]
pub fn acknowledged(acts: &[Recorded]) -> Option<(u64, Digest)> {
    let content = &last(acts, "counter_ack")?.content;
    let number = content.get("audit_entry")?.as_u64()?;
    let hash = Digest::from_hex(content.get("audit_hash")?.as_str()?).ok()?;

    Some((number, hash))
}

/// The settings the last accepted configuration set, as recorded.
#[must_use]
pub fn accepted_settings(acts: &[Recorded]) -> Option<&Map<String, Value>> {
    last(acts, "configuration_accept")?
        .content
        .get("settings")?
        .as_object()
}

/// The residual risks the standing risk acceptance names: the last one
/// recorded, unless a withdrawal followed it.
#[must_use]
pub fn standing_risk_acceptance(acts: &[Recorded]) -> Option<BTreeSet<ResidualRisk>> {
    let recorded = last(acts, "risk_acceptance_record")?;
    let withdrawn = last(acts, "risk_acceptance_withdraw").is_some_and(|w| w.seq > recorded.seq);
    if withdrawn {
        return None;
    }

    Some(
        recorded
            .content
            .get("risks")?
            .as_array()?
            .iter()
            .filter_map(|r| ResidualRisk::parse(r.as_str()?))
            .collect(),
    )
}

/// Whether capture is on by `acts`, one device seat's: until the act that
/// turns it off, and again from the one that turns it on (ADM-02, OWN-11).
#[must_use]
pub fn capture_is_on(acts: &[Recorded]) -> bool {
    let taken = |name| last(acts, name).map(|act| act.seq);

    taken(CAPTURE_OFF) <= taken(CAPTURE_ON)
}

/// [`capture_is_on`] by the acts in `device`, a device seat's writer, read
/// from `store` alone: a running MCP server asks it often, and a home whose
/// device key `parinn uninstall` removed still has its answer. The acts
/// that turn capture off and on are short enough that the log itself holds
/// them whole, wherever their content is kept (REC-09), so content lost
/// from the payload store does not hide it.
///
/// # Errors
///
/// Fails when the store does.
pub fn capture_is_on_in(store: &Store, device: WriterId) -> Result<bool, AdminError> {
    let acts = KeptActs::read(store, &[device])?.acts_in_log(store, device)?;

    Ok(capture_is_on(&recorded(device, acts)))
}

/// The residual risks the runs on the node leave open, and those runs,
/// each named by the writer of the seat that records it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenRisks {
    pub risks: BTreeSet<ResidualRisk>,
    pub runs: Vec<WriterId>,
    /// How many joins cannot be read back. The seat of each counts as a
    /// run's own, for the caller to tell (I6).
    pub unreadable_joins: usize,
}

/// The residual risks open on the node. No run records a sandbox state
/// yet (OQ-40), so each run counts as unsandboxed and leaves every risk
/// open (OWN-22); a run is recorded by its run seat in the personal room,
/// an ingest seat included. A seat it joined another room with adds no
/// run, once its join reads as one of a run counted here; any other seat
/// counts as a run's, so no join closes a risk.
///
/// # Errors
///
/// Fails when the store does or a seat's certificate does not read.
pub fn open_residual_risks(store: &Store) -> Result<OpenRisks, AdminError> {
    let mut seats = Vec::new();
    for seat in store.seats()? {
        if SeatCertificate::from_value(&seat.certificate)?.seat_kind == SeatKind::Run {
            seats.push(seat);
        }
    }
    let (joined, unreadable_joins) = join::joined_by_runs_among(store, &seats)?;
    let runs: Vec<WriterId> = seats
        .iter()
        .map(|s| s.writer)
        .filter(|writer| !joined.contains(writer))
        .collect();
    let risks = if runs.is_empty() {
        BTreeSet::new()
    } else {
        RESIDUAL_RISKS.into_iter().collect()
    };

    Ok(OpenRisks {
        risks,
        runs,
        unreadable_joins,
    })
}

/// What decides whether an act is permitted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gate {
    /// Whether standard input and output are both a terminal.
    pub terminal: bool,
    /// Whether managed policy requires an authenticator for widening
    /// acts (SEC-22).
    pub authenticator_required: bool,
    /// Whether managed policy fails, so what it requires is unknown.
    pub managed_policy_failed: bool,
    /// Whether managed policy forbids risk acceptance.
    pub risk_acceptance_forbidden: bool,
    pub open: OpenRisks,
    pub standing: Option<BTreeSet<ResidualRisk>>,
}

/// Why an act was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Standard input or output is not a terminal (OWN-12).
    NoTerminal,
    /// An authenticator is required, and presence proofs come later
    /// (SEC-22).
    AuthenticatorRequired,
    /// Managed policy fails, so a widening act cannot know what it
    /// requires (ADM-04).
    ManagedPolicyInvalid,
    /// Managed policy forbids risk acceptance (SEC-22).
    RiskAcceptanceForbidden,
    /// Runs leave residual risks open that no standing risk acceptance
    /// names (OWN-22).
    OpenRisks {
        risks: BTreeSet<ResidualRisk>,
        runs: Vec<WriterId>,
    },
}

impl Refusal {
    /// The audit entry's detail.
    #[must_use]
    pub fn detail(&self) -> &'static str {
        match self {
            Self::NoTerminal => "refused: no terminal on standard input and output",
            Self::AuthenticatorRequired => "refused: an authenticator is required",
            Self::ManagedPolicyInvalid => "refused: managed policy is invalid",
            Self::RiskAcceptanceForbidden => "refused: managed policy forbids risk acceptance",
            Self::OpenRisks { .. } => "refused: residual risks open with no risk acceptance",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTerminal => f.write_str(
                "refused: a principal act needs a terminal on standard input and output (OWN-12)",
            ),
            Self::AuthenticatorRequired => f.write_str(
                "refused: an authenticator is required for widening acts, and presence proofs \
                 are not supported yet (SEC-22)",
            ),
            Self::ManagedPolicyInvalid => f.write_str(
                "refused: managed policy is invalid, so no widening act is taken (ADM-04)",
            ),
            Self::RiskAcceptanceForbidden => {
                f.write_str("refused: managed policy forbids risk acceptance (SEC-22)")
            }
            Self::OpenRisks { risks, runs } => {
                let risks: String = risks.iter().map(|r| format!("  {r}\n")).collect();
                let runs: Vec<String> = runs.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "refused: these residual risks are open and no risk acceptance names them \
                     (OWN-22); record one with parinn risk-acceptance record:\n{risks}\
                     runs leaving them open, as no run records a sandbox state: {}",
                    runs.join(", ")
                )
            }
        }
    }
}

/// Whether `gate` permits `act`.
///
/// # Errors
///
/// Fails with the first refusal that applies, the terminal checked
/// first.
pub fn permit(act: &Act, gate: &Gate) -> Result<(), Refusal> {
    if !gate.terminal {
        return Err(Refusal::NoTerminal);
    }
    if act.class() != Class::Widening {
        return Ok(());
    }
    if gate.managed_policy_failed {
        return Err(Refusal::ManagedPolicyInvalid);
    }
    if gate.authenticator_required {
        return Err(Refusal::AuthenticatorRequired);
    }
    if let Act::RiskAcceptanceRecord { .. } = act {
        if gate.risk_acceptance_forbidden {
            return Err(Refusal::RiskAcceptanceForbidden);
        }
        return Ok(());
    }
    let covered = gate.standing.clone().unwrap_or_default();
    let uncovered: BTreeSet<ResidualRisk> = gate.open.risks.difference(&covered).copied().collect();
    if uncovered.is_empty() {
        Ok(())
    } else {
        Err(Refusal::OpenRisks {
            risks: uncovered,
            runs: gate.open.runs.clone(),
        })
    }
}

/// The event that records `act`: an `operator` principal act.
///
/// # Errors
///
/// Fails when no commitment key can be drawn.
pub fn event(act: &Act, entropy: &mut dyn Entropy) -> Result<NewEvent, AdminError> {
    Ok(NewEvent {
        kind: EventKind::PrincipalAct,
        provenance: Provenance::Operator,
        content: act.content(),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    })
}

/// Records `act` in the writer of `node`'s device seat in its personal
/// room, as [`record_in`] does.
///
/// # Errors
///
/// Fails when no commitment key can be drawn or the store fails.
pub fn record(
    store: &mut Store,
    node: &Node,
    act: &Act,
    owed: &[Owing],
    entropy: &mut dyn Entropy,
) -> Result<Address, AdminError> {
    record_in(store, node, node.device_writer(), act, owed, entropy)
}

/// Records `act` in `writer`, the writer of `node`'s device seat in the
/// room the act acts on (OWN-02), with each audit entry of `owed` it owes
/// the audit log, in one transaction (OPS-07).
///
/// # Errors
///
/// As [`record`], and when `writer` is the writer of no device seat of
/// `node`: no other seat holds an act of its principal (I8).
pub fn record_in(
    store: &mut Store,
    node: &Node,
    writer: WriterId,
    act: &Act,
    owed: &[Owing],
    entropy: &mut dyn Entropy,
) -> Result<Address, AdminError> {
    let seat = store.seat(writer)?;
    if !seat.is_some_and(|s| node.this().certified(&s, SeatKind::Device)) {
        return Err(AdminError::Node(
            "a principal act is recorded only in the writer of one of this node's device seats",
        ));
    }
    let event = event(act, entropy)?;

    store
        .append_owing(writer, &event, owed)?
        .ok_or(AdminError::Node("the store recorded no principal act"))
}

#[cfg(test)]
mod tests;
