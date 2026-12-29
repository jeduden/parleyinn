//! The verbs that take a principal act (§9.5): `parinn counter ack`,
//! `parinn configuration accept`, `parinn risk-acceptance` and `parinn
//! capture on`. Each refuses without a terminal before any other check
//! (OWN-12), audits and counts every refusal (OWN-02, I6), records the act
//! in this node's device seat in its personal room (OWN-02) and has the
//! audit log note it (OPS-07).

use std::collections::BTreeSet;
use std::io::Write;

use administration::act::{
    self, Act, Class, FORGEABLE, Gate, OpenRisks, Recorded, Refusal, ResidualRisk,
    accepted_settings, capture_is_on_in, open_residual_risks, permit, standing_risk_acceptance,
};
use administration::home::Home;
use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use key::key_store::Entry;
use key::random::OsEntropy;
use record::digest::Digest;
use record::id::{Address, WriterId};
use serde_json::{Value, json};
use store::Store;

use crate::audit_outbox;
use crate::settings::{InForce, acts_in, in_force, recorded};
use crate::{
    Context, EXIT_FAILURE, EXIT_USAGE, appending_store, failed, json_flag, refused_store, written,
};

/// What `parinn status`, `parinn install` and `parinn uninstall` say while
/// capture is off, with the way back (ADM-02).
pub(crate) const CAPTURE_OFF: &str = "capture: off, so this node's hook handlers and MCP servers \
                                      record none of its runs' events (parinn capture on turns it on)";

/// The same once the home holds no device key, without which no act is
/// recorded and `parinn capture on` fails.
const CAPTURE_OFF_KEYLESS: &str = "capture: off, so this node's hook handlers and MCP servers \
                                   record none of its runs' events (its device key is gone, so \
                                   parinn capture on cannot turn it on)";

/// What a verb says of `ctx`'s home while capture is off, by whether its
/// key store still holds the device key (ADM-02). One that does not read
/// may still hold it.
pub(crate) fn capture_off(ctx: &Context) -> &'static str {
    let held = |home: Home| home.key_store().get(&Entry::device());
    let gone = ctx
        .home()
        .is_ok_and(|home| held(home).is_err_and(|e| e.is_missing()));

    if gone {
        CAPTURE_OFF_KEYLESS
    } else {
        CAPTURE_OFF
    }
}

/// What an act is taken in: the home, its store and node, the acts it
/// recorded, and the settings in force.
pub(crate) struct Taking {
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) node: Node,
    acts: Vec<Recorded>,
    pub(crate) settings: InForce,
    /// Whether the audit log took no note of an act taken here.
    unnoted: bool,
}

/// Opens the home, its store and its node, starting the node when it never
/// has. A refused store is audited and counted (ADM-05).
fn opened(ctx: &Context) -> Result<(Home, Store, Node), String> {
    let home = ctx.home().map_err(|e| e.to_string())?;
    home.create().map_err(|e| e.to_string())?;
    let mut store = appending_store(ctx, &home)
        .map(|store| store.with_transcripts(ingest::read::prefix_digests))
        .map_err(|e| refused_store::start_failure_text(ctx, &e))?;
    let node = crate::open_node(ctx, &home, &mut store, &mut std::io::sink())?;

    Ok((home, store, node))
}

impl Taking {
    /// Opens the home for an act, with the acts it recorded and the
    /// settings in force.
    pub(crate) fn open(ctx: &Context) -> Result<Self, String> {
        let (home, store, node) = opened(ctx)?;
        let acts = act::acts(&store, &node).map_err(|e| e.to_string())?;
        let settings = in_force(ctx, &home, &acts);

        Ok(Self {
            home,
            store,
            node,
            acts,
            settings,
            unnoted: false,
        })
    }

    /// The residual risks open on the node.
    fn open_risks(&self) -> Result<OpenRisks, String> {
        let open = open_residual_risks(&self.store).map_err(|e| e.to_string())?;
        if open.unreadable_joins > 0 {
            let joins = open.unreadable_joins;
            tracing::warn!(joins, "count the seat of each unreadable join as a run");
        }

        Ok(open)
    }

    /// What decides whether `act` is permitted here. Only a widening
    /// act reads the open residual risks. The principal's configuration
    /// or managed policy requires an authenticator (OWN-11); only
    /// managed policy forbids risk acceptance (SEC-22).
    fn gate(&self, ctx: &Context, act: &Act) -> Result<Gate, String> {
        let open = if act.class() == Class::Widening {
            self.open_risks()?
        } else {
            OpenRisks::default()
        };
        let settings = &self.settings.resolved.settings;

        Ok(Gate {
            terminal: ctx.terminal,
            authenticator_required: settings.authenticator_required(),
            managed_policy_failed: self.settings.loaded.managed_policy_failed(),
            risk_acceptance_forbidden: settings.risk_acceptance_forbidden(),
            open,
            standing: standing_risk_acceptance(&self.acts),
        })
    }

    /// Checks that the gate permits `act`: audits and reports the refusal
    /// when it does not, and when what it decides from cannot be read.
    pub(crate) fn permit(
        &self,
        ctx: &Context,
        operation: &'static str,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<(), u8> {
        const UNREAD: &str = "refused: the open residual risks could not be read";
        let gate = self
            .gate(ctx, act)
            .map_err(|e| refused(ctx, operation, UNREAD, &e, stderr))?;
        permit(act, &gate).map_err(|refusal| refuse(ctx, operation, &refusal, stderr))
    }

    /// [`Self::permit`] by the acts and settings of now, for an act that took
    /// long to get ready: meanwhile another process may have withdrawn the
    /// risk acceptance, or changed the settings (OWN-22).
    pub(crate) fn permit_again(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<(), u8> {
        const UNREAD: &str = "refused: the recorded principal acts could not be read";
        self.acts = act::acts(&self.store, &self.node)
            .map_err(|e| refused(ctx, operation, UNREAD, &e.to_string(), stderr))?;
        self.settings = in_force(ctx, &self.home, &self.acts);

        self.permit(ctx, operation, act, stderr)
    }

    /// Takes `act` if the gate permits it, as [`Self::record`] does, or
    /// audits and reports the refusal.
    pub(crate) fn take(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<Address, u8> {
        let writer = self.node.device_writer();

        self.take_in(ctx, operation, writer, act, stderr)
    }

    /// [`take`](Self::take), recording the act in `writer`, the writer of
    /// this node's device seat in the room the act acts on (OWN-02).
    pub(crate) fn take_in(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        writer: WriterId,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<Address, u8> {
        self.permit(ctx, operation, act, stderr)?;
        self.record_in(ctx, operation, writer, act, stderr)
    }

    /// Records the permitted `act` in this node's device seat in its
    /// personal room, as [`Self::record_in`] does.
    pub(crate) fn record(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<Address, u8> {
        let writer = self.node.device_writer();

        self.record_in(ctx, operation, writer, act, stderr)
    }

    /// Records the permitted `act` in `writer` with the audit entry it
    /// owes, then writes what is owed to the audit log. An act the log
    /// takes no note of stands, its entry still owed, and is named on
    /// stderr; the verb finishes what the act began, then fails by
    /// [`Self::all_noted`] (OPS-07).
    fn record_in(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        writer: WriterId,
        act: &Act,
        stderr: &mut dyn Write,
    ) -> Result<Address, u8> {
        let owed = [audit_outbox::owing(operation, act)];
        let (store, node) = (&mut self.store, &self.node);
        let address = act::record_in(store, node, writer, act, &owed, &mut OsEntropy)
            .map_err(|e| failed(operation, &e, stderr))?;
        self.settle(ctx, operation, address, stderr);

        Ok(address)
    }

    /// Writes what is owed to the audit log once the act at `address` is
    /// recorded with its entry: what [`Self::record`] does for each act but
    /// one recorded in a transaction of its own (OPS-07).
    pub(crate) fn settle(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        address: Address,
        stderr: &mut dyn Write,
    ) {
        if let Err(e) = audit_outbox::settle(ctx, &mut self.store) {
            failed(operation, &unnoted(address, e), stderr);
            self.unnoted = true;
        }
    }

    /// Fails when the audit log took no note of an act taken here. Every
    /// verb asks it once its work is done, before it reports success.
    pub(crate) fn all_noted(&self) -> Result<(), u8> {
        if self.unnoted {
            Err(EXIT_FAILURE)
        } else {
            Ok(())
        }
    }
}

/// Says that the act recorded at `act` has no entry in the audit log yet,
/// and why (OPS-07).
pub(crate) fn unnoted(act: impl std::fmt::Display, e: impl std::fmt::Display) -> String {
    format!("the act is recorded at {act}, but the audit log took no note of it: {e}")
}

/// Audits and reports `refusal` of an act under `operation`.
fn refuse(ctx: &Context, operation: &'static str, refusal: &Refusal, stderr: &mut dyn Write) -> u8 {
    refused(
        ctx,
        operation,
        refusal.detail(),
        &refusal.to_string(),
        stderr,
    )
}

/// Audits a refused act with `detail` and reports `why`.
pub(crate) fn refused(
    ctx: &Context,
    operation: &'static str,
    detail: &'static str,
    why: &str,
    stderr: &mut dyn Write,
) -> u8 {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::PrincipalActRefused,
        operation,
        detail,
    };
    if let Err(e) = ctx.audit(&occurrence) {
        let _ = writeln!(stderr, "parinn {operation}: audit the refusal: {e}");
    }

    failed(operation, &why, stderr)
}

/// Refuses an act unless standard input and output are a terminal, the
/// first check of every verb that writes one (OWN-12).
pub(crate) fn at_terminal(
    ctx: &Context,
    operation: &'static str,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    if ctx.terminal {
        Ok(())
    } else {
        Err(refuse(ctx, operation, &Refusal::NoTerminal, stderr))
    }
}

/// `parinn counter ack [--json]`: acknowledges the counters through the
/// audit log's last entry, named by number and hash (OPS-03), a neutral
/// principal act.
pub(crate) fn counter(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "counter ack";
    if args.next().as_deref() != Some("ack") {
        let _ = writeln!(stderr, "parinn counter: want ack");
        return EXIT_USAGE;
    }
    let Some(as_json) = json_flag(OP, args, stderr) else {
        return EXIT_USAGE;
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let through = match Log::new(taking.home.audit()).entries() {
        Ok(entries) => entries.last().map(|e| (e.number, e.hash)),
        Err(e) => return failed(OP, &e, stderr),
    };
    let address = match taking.take(ctx, OP, &Act::CounterAck { through }, stderr) {
        Ok(a) => a,
        Err(code) => return code,
    };
    if let Err(code) = taking.all_noted() {
        return code;
    }
    let line = match (as_json, through) {
        (true, _) => {
            json!({"acknowledged": through.map(|(n, _)| n), "act": address.to_string()}).to_string()
        }
        (false, Some((n, _))) => format!("counters acknowledged through audit entry {n}"),
        (false, None) => "counters acknowledged; the audit log held no entry".to_owned(),
    };

    written(writeln!(stdout, "{line}"), stderr)
}

/// `parinn configuration accept [--json]`: accepts the principal's
/// configuration, recording its digest and settings (ADM-04), a
/// widening principal act.
pub(crate) fn configuration(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "configuration accept";
    if args.next().as_deref() != Some("accept") {
        let _ = writeln!(stderr, "parinn configuration: want accept");
        return EXIT_USAGE;
    }
    let Some(as_json) = json_flag(OP, args, stderr) else {
        return EXIT_USAGE;
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let (digest, act) = match acceptance(&taking, stderr) {
        Ok(accepting) => accepting,
        Err(code) => return code,
    };
    let declared = crate::settings::recorded(&taking.settings.loaded.layers.configuration);
    if let Err(code) = crate::pin::vet_declared(&taking, ctx, OP, &declared, stderr) {
        return code;
    }
    // What the acceptance before this one recorded, read before this one
    // is.
    let before = accepted_settings(&taking.acts)
        .map(|settings| Value::Object(settings.clone()))
        .unwrap_or_default();
    let address = match taking.take(ctx, OP, &act, stderr) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let placed = crate::pin::place_declared(&mut taking, ctx, OP, &declared, &before, stderr)
        .and_then(|n| taking.all_noted().map(|()| n));
    let pinned = match placed {
        Ok(n) => n,
        Err(code) => return code,
    };
    let applying: Vec<&str> = taking
        .settings
        .resolved
        .awaiting_acceptance
        .iter()
        .map(|k| k.name())
        .collect();
    let line = if as_json {
        json!({"digest": digest.to_hex(), "act": address.to_string(), "applying": applying, "pinned": pinned})
            .to_string()
    } else if applying.is_empty() {
        format!(
            "accepted the configuration with digest {}{}",
            digest.to_hex(),
            pinned_note(pinned)
        )
    } else {
        format!(
            "accepted the configuration with digest {}; now applying: {}{}",
            digest.to_hex(),
            applying.join(", "),
            pinned_note(pinned)
        )
    };

    written(writeln!(stdout, "{line}"), stderr)
}

/// What the acceptance says of the configuration pins it added.
pub(crate) fn pinned_note(pinned: usize) -> String {
    if pinned == 0 {
        String::new()
    } else {
        format!("; pinned {pinned}")
    }
}

/// The acceptance of the principal's configuration as it stands, unless
/// a layer fails (exit 2) or there is none. A key managed policy also
/// sets is accepted and stays overridden by managed policy (ADM-04).
fn acceptance(taking: &Taking, stderr: &mut dyn Write) -> Result<(Digest, Act), u8> {
    const OP: &str = "configuration accept";
    let loaded = &taking.settings.loaded;
    if loaded.principal_layer_failed() {
        return Err(crate::invalid_layers(OP, loaded, stderr));
    }
    let Some(digest) = loaded.configuration_digest else {
        let path = taking
            .home
            .root()
            .join(configuration::source::CONFIGURATION);
        let why = format!("no configuration at {} to accept", path.display());
        return Err(failed(OP, &why, stderr));
    };
    let act = Act::ConfigurationAccept {
        digest,
        settings: recorded(&loaded.layers.configuration),
    };

    Ok((digest, act))
}

/// `parinn risk-acceptance show|record|withdraw [--json]` (OWN-22).
pub(crate) fn risk_acceptance(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let verb = args.next();
    let op = match verb.as_deref() {
        Some("show") => "risk-acceptance show",
        Some("record") => "risk-acceptance record",
        Some("withdraw") => "risk-acceptance withdraw",
        _ => {
            let _ = writeln!(
                stderr,
                "parinn risk-acceptance: want show, record or withdraw"
            );
            return EXIT_USAGE;
        }
    };
    let Some(as_json) = json_flag(op, args, stderr) else {
        return EXIT_USAGE;
    };
    match verb.as_deref() {
        Some("show") => show(ctx, as_json, stdout, stderr),
        Some("record") => record_acceptance(ctx, as_json, stdout, stderr),
        _ => withdraw(ctx, as_json, stdout, stderr),
    }
}

/// The ids of `risks`.
fn ids(risks: &BTreeSet<ResidualRisk>) -> Vec<&'static str> {
    risks.iter().map(|r| r.id()).collect()
}

/// `parinn risk-acceptance show`: the residual risks open on this node,
/// the runs leaving them open, and the standing risk acceptance.
/// Read-only; it shows ids and fixed text, no record content.
fn show(ctx: &Context, as_json: bool, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    const OP: &str = "risk-acceptance show";
    let shown = ctx.home().map_err(|e| e.to_string()).and_then(|home| {
        if !home.store().exists() {
            return Ok((OpenRisks::default(), None));
        }
        let store =
            Store::open(&home.store()).map_err(|e| refused_store::failure_text(ctx, OP, &e))?;
        let acts = acts_in(&home, &store)?;
        let open = open_residual_risks(&store).map_err(|e| e.to_string())?;
        Ok((open, standing_risk_acceptance(&acts)))
    });
    let (open, standing) = match shown {
        Ok(s) => s,
        Err(e) => return failed(OP, &e, stderr),
    };
    let text = if as_json {
        let runs: Vec<String> = open.runs.iter().map(ToString::to_string).collect();
        json!({
            "open": ids(&open.risks),
            "runs": runs,
            "unreadable_joins": open.unreadable_joins,
            "accepted": standing.as_ref().map(ids),
        })
        .to_string()
    } else {
        show_text(&open, standing.as_ref())
    };

    written(writeln!(stdout, "{text}"), stderr)
}

/// What `show` prints at a terminal.
fn show_text(open: &OpenRisks, standing: Option<&BTreeSet<ResidualRisk>>) -> String {
    let mut lines = Vec::new();
    if open.risks.is_empty() {
        lines.push("no residual risk is open on this node".to_owned());
    } else {
        lines.push("residual risks open on this node:".to_owned());
        lines.extend(open.risks.iter().map(|r| format!("  {r}")));
        let runs: Vec<String> = open.runs.iter().map(ToString::to_string).collect();
        lines.push(format!(
            "runs leaving them open, as no run records a sandbox state: {}",
            runs.join(", ")
        ));
    }
    if open.unreadable_joins > 0 {
        lines.push(format!(
            "joins that cannot be read back, the seat of each counted as a run: {}; run parinn verify",
            open.unreadable_joins
        ));
    }
    lines.push(match standing {
        None => "no risk acceptance stands".to_owned(),
        Some(r) => format!("the standing risk acceptance names {}", ids(r).join(", ")),
    });

    lines.join("\n")
}

/// `parinn risk-acceptance record`: accepts every residual risk open on
/// the node, naming each and that an unsandboxed agent can forge the
/// acceptance; widening, but exempt from OWN-22's condition.
fn record_acceptance(
    ctx: &Context,
    as_json: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "risk-acceptance record";
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let risks = match taking.open_risks() {
        Ok(open) => open.risks,
        Err(e) => return failed(OP, &e, stderr),
    };
    if risks.is_empty() {
        let line = if as_json {
            json!({"accepted": [], "act": null}).to_string()
        } else {
            "no residual risk is open on this node: nothing to accept".to_owned()
        };
        return written(writeln!(stdout, "{line}"), stderr);
    }
    let act = Act::RiskAcceptanceRecord {
        risks: risks.clone(),
    };
    let address = match taking.take(ctx, OP, &act, stderr) {
        Ok(a) => a,
        Err(code) => return code,
    };
    if let Err(code) = taking.all_noted() {
        return code;
    }
    let text = if as_json {
        json!({"accepted": ids(&risks), "act": address.to_string(), "forgeable": FORGEABLE})
            .to_string()
    } else {
        let mut lines = vec!["accepted these residual risks:".to_owned()];
        lines.extend(risks.iter().map(|r| format!("  {r}")));
        lines.push(format!("and that {FORGEABLE}"));
        lines.join("\n")
    };

    written(writeln!(stdout, "{text}"), stderr)
}

/// `parinn risk-acceptance withdraw`: withdraws the standing risk
/// acceptance, a cut act.
fn withdraw(ctx: &Context, as_json: bool, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    const OP: &str = "risk-acceptance withdraw";
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(t) => t,
        Err(e) => return failed(OP, &e, stderr),
    };
    let address = if standing_risk_acceptance(&taking.acts).is_some() {
        match taking.take(ctx, OP, &Act::RiskAcceptanceWithdraw, stderr) {
            Ok(a) => Some(a),
            Err(code) => return code,
        }
    } else {
        None
    };
    if let Err(code) = taking.all_noted() {
        return code;
    }
    let line = match (as_json, address) {
        (true, a) => json!({"withdrawn": a.is_some(), "act": a.map(|a| a.to_string())}).to_string(),
        (false, Some(_)) => "withdrew the risk acceptance".to_owned(),
        (false, None) => "no risk acceptance stands: nothing to withdraw".to_owned(),
    };

    written(writeln!(stdout, "{line}"), stderr)
}

/// Records the act that turns capture on again with the audit entry it
/// owes, then writes what is owed to the audit log (OPS-07); none while
/// capture is on already. A cut act needs only the terminal (OWN-12), so
/// of the acts recorded this reads only those that turn capture off and
/// on: the lost content of a large one (REC-09) does not keep capture off,
/// though that of a tombstone, which may keep such an act, does.
fn turn_capture_on(ctx: &Context, operation: &'static str) -> Result<Option<Address>, String> {
    let (_, mut store, node) = opened(ctx)?;
    if capture_is_on_in(&store, node.device_writer()).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let act = Act::CaptureOn;
    let owed = [audit_outbox::owing(operation, &act)];
    let address =
        act::record(&mut store, &node, &act, &owed, &mut OsEntropy).map_err(|e| e.to_string())?;
    audit_outbox::settle(ctx, &mut store).map_err(|e| unnoted(address, e))?;

    Ok(Some(address))
}

/// `parinn capture on [--json]`: turns capture on again, a cut act, or
/// records nothing while it is on already (ADM-02). It says what reads the
/// transcripts written while capture was off: the ingest of a harness
/// session still running resumes, and one that started meanwhile, which
/// left no session binding, or ended waits for `parinn ingest`. §9.5's
/// `off` and `pause` are not built: `parinn uninstall` turns capture off.
pub(crate) fn capture(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    const OP: &str = "capture on";
    if args.next().as_deref() != Some("on") {
        let why = "want on; parinn uninstall turns capture off";
        let _ = writeln!(stderr, "parinn capture: {why}");
        return EXIT_USAGE;
    }
    let Some(as_json) = json_flag(OP, args, stderr) else {
        return EXIT_USAGE;
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let address = match turn_capture_on(ctx, OP) {
        Ok(address) => address,
        Err(e) => return failed(OP, &e, stderr),
    };
    let line = match (as_json, address) {
        (true, a) => json!({"capture": "on", "act": a.map(|a| a.to_string())}).to_string(),
        (false, Some(_)) => "capture is on: ingest resumes each transcript where it stopped, \
                             and reads what was written meanwhile; parinn ingest --all reads \
                             those of harness sessions that started or ended meanwhile"
            .to_owned(),
        (false, None) => "capture is on already".to_owned(),
    };

    written(writeln!(stdout, "{line}"), stderr)
}

#[cfg(test)]
mod tests;
