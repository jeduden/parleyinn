//! The `parinn doctor` and `parinn status` commands and the counts they show.

use super::*;
use administration::recovery_key::{self, KeptRecoveryKey};

/// What the home's audit log gives.
pub(crate) struct Audited {
    /// Its counts, their rise counted after the entry the counters were
    /// last acknowledged through.
    counts: Counts,
    /// How many entries it holds.
    entries: u64,
    /// How many of them note each principal act (OPS-07).
    acts: BTreeMap<Address, usize>,
}

/// How many of `entries` note each principal act.
fn noted(entries: &[Entry]) -> BTreeMap<Address, usize> {
    let mut noted = BTreeMap::new();
    for act in entries.iter().filter_map(|e| e.act) {
        *noted.entry(act).or_default() += 1;
    }

    noted
}

/// What the home's audit log gives; else the exit code, its failure
/// reported: 3 for a broken chain.
pub(crate) fn audit_counts(
    command: &str,
    home: &Home,
    acknowledged: Option<(u64, record::digest::Digest)>,
    stderr: &mut dyn Write,
) -> Result<Audited, u8> {
    match Log::new(home.audit()).entries() {
        Ok(entries) => Ok(Audited {
            counts: counts(&entries, acknowledged),
            entries: entries.len() as u64,
            acts: noted(&entries),
        }),
        Err(e @ AuditError::Broken { .. }) => {
            let why = event::inline(&e.to_string());
            let _ = writeln!(stderr, "parinn {command}: {why}");
            Err(EXIT_INTEGRITY)
        }
        Err(e) => Err(failed(command, &event::inline(&e.to_string()), stderr)),
    }
}

/// What `home`'s audit log gives, the counters last acknowledged by a
/// neutral principal act the record holds (OWN-11); none before the home
/// exists.
pub(crate) fn home_counts(
    command: &str,
    home: &Home,
    acts: &[act_record::Recorded],
    stderr: &mut dyn Write,
) -> Result<Option<Audited>, u8> {
    if !home.root().exists() {
        return Ok(None);
    }

    audit_counts(command, home, act_record::acknowledged(acts), stderr).map(Some)
}

/// `parinn doctor [--fix] [--json]`: read-only unless `--fix` is given,
/// which first makes a loose home owner-only, showing each change before
/// it makes it (ADM-10). It reports the executable each installed
/// command resolves to and exits 1 when one is not the installed one
/// (ADM-17), while a counter rose since the counters were last
/// acknowledged, naming each, while the recovery key the node keeps
/// is not the one its device key's key event commits to (OPS-03), and
/// while a principal act recorded since then lacks its audit entry,
/// naming each (OPS-07). It exits 3 on a refused store (ADM-05).
pub(crate) fn doctor(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let (mut as_json, mut fix) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            "--fix" => fix = true,
            _ => {
                let _ = writeln!(stderr, "parinn doctor: unknown flag {arg:?}");
                return EXIT_USAGE;
            }
        }
    }
    let commands = installed::check(ctx);
    if let Err(code) = loose_modes(ctx, fix, as_json, &commands, stdout, stderr) {
        return code;
    }
    let home = match ctx.home() {
        Ok(home) => home,
        Err(e) => return doctor_failed(&e, stderr),
    };
    // A refused store is told from one that cannot be read, as `status`
    // tells it (ADM-05).
    if let Err(e) = Store::open_read_only_made(&home.store())
        && refused_store::is_refusal(&e)
    {
        return store_failed(ctx, "doctor", &e, stderr);
    }
    let (_, acts, recovery_key) = match opened(&home) {
        Ok(opened) => opened,
        Err(e) => return doctor_failed(&e, stderr),
    };
    let audited = match home_counts("doctor", &home, &acts, stderr) {
        Ok(audited) => audited,
        Err(code) => return code,
    };
    let unnoted: Vec<String> = audited
        .iter()
        .flat_map(|a| act_record::unnoted(&acts, &a.acts))
        .map(|address| address.to_string())
        .collect();
    let counts = audited.map(|a| a.counts);
    let mut failures = commands.failures();
    failures.extend(recovery_key.as_ref().and_then(recovery_key_status::finding));
    failures.extend(unnoted_finding(&unnoted));
    let code = if counts.as_ref().is_some_and(Counts::risen) || !failures.is_empty() {
        EXIT_FAILURE
    } else {
        EXIT_OK
    };
    let risen = counts.map(|c| c.since_ack);
    let text = if as_json {
        json!({
            "risen": risen.unwrap_or_default(),
            "commands": commands.json(),
            "recovery_key": recovery_key.as_ref().map(recovery_key_status::name),
            "unnoted_acts": unnoted,
        })
        .to_string()
    } else {
        let mut lines = commands.lines();
        lines.push(counted_text(&home, risen));
        lines.join("\n")
    };
    for why in failures {
        let _ = writeln!(stderr, "parinn doctor: {why}");
    }

    match written(writeln!(stdout, "{text}"), stderr) {
        EXIT_OK => code,
        other => other,
    }
}

/// What `doctor` says of the counters: each in `risen`, which rose since
/// they were last acknowledged; none before `home` exists.
fn counted_text(home: &Home, risen: Option<BTreeMap<String, u64>>) -> String {
    match risen {
        None => format!(
            "no home at {} yet: nothing to diagnose",
            event::inline(&home.root().to_string_lossy())
        ),
        Some(r) if r.is_empty() => {
            "no counter rose since the counters were last acknowledged".to_owned()
        }
        Some(r) => r
            .iter()
            .map(|(name, n)| {
                format!("counter {name} rose by {n} since the counters were last acknowledged")
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// What `doctor` says of the principal acts at `unnoted`, which lack
/// their audit entry (OPS-07); none when there are none.
fn unnoted_finding(unnoted: &[String]) -> Option<String> {
    let acts = match unnoted.len() {
        0 => return None,
        1 => "1 principal act lacks its audit entry".to_owned(),
        n => format!("{n} principal acts lack their audit entry"),
    };

    Some(format!(
        "{acts}, as when its command was stopped before it finished; the record holds: {}",
        purge::listed(unnoted)
    ))
}

/// A home's store, opened when it exists, the principal acts it holds
/// and what the recovery key's entry holds (OPS-03).
pub(crate) type Opened = (
    Option<Store>,
    Vec<act_record::Recorded>,
    Option<KeptRecoveryKey>,
);

/// What `status` and `doctor` read of `home`'s record and key store; no
/// act and no recovery key while no start of the node has finished.
pub(crate) fn opened(home: &Home) -> Result<Opened, String> {
    let (store, acts) = settings::opened_acts(home)?;
    let kept = store
        .as_ref()
        .map_or(Ok(None), |store| recovery_key::check(home, store))
        .map_err(|e| e.to_string())?;

    Ok((store, acts, kept))
}

/// Reports why `doctor` failed, a file name in it escaped.
fn doctor_failed(e: &dyn std::fmt::Display, stderr: &mut dyn Write) -> u8 {
    failed("doctor", &event::inline(&e.to_string()), stderr)
}

/// What `parinn doctor` does about directories and files of the home
/// that other OS users can reach, before it reads anything they hold;
/// else the exit code. Without `fix` it names each change and makes
/// none. With `fix` it shows each, then makes it. A home that holds no
/// store is changed by neither: it may be a directory `PARINN_HOME`
/// names by mistake.
fn loose_modes(
    ctx: &Context,
    fix: bool,
    as_json: bool,
    commands: &installed::Report,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    let read = ctx.located_home().and_then(|home| {
        let changes = home.loose_modes()?;
        if !changes.is_empty() {
            home.check_home_id(ctx.home_id.as_deref())?;
        }
        Ok((home, changes))
    });
    let (home, changes) = read.map_err(|e| doctor_failed(&e, stderr))?;
    if changes.is_empty() {
        return Ok(());
    }
    if !home.holds_store() {
        if let Err(e) = home.check() {
            doctor_failed(&e, stderr);
        }
        let why = format!(
            "{} holds no store.db, so `parinn doctor --fix` changes nothing there",
            home.root().display()
        );
        return Err(doctor_failed(&why, stderr));
    }
    if !fix {
        let mut shown: Vec<String> = changes
            .iter()
            .map(|c| event::inline(&c.to_string()))
            .collect();
        let text = if as_json {
            json!({"changes": shown, "commands": commands.json()}).to_string()
        } else {
            shown.extend(commands.lines());
            shown.join("\n")
        };
        let _ = written(writeln!(stdout, "{text}"), stderr);
        let why = "the home lets other OS users in; nothing is changed, `parinn doctor --fix` \
                   makes each change";
        for failure in commands.failures() {
            let _ = writeln!(stderr, "parinn doctor: {failure}");
        }
        return Err(failed("doctor", &why, stderr));
    }
    for change in changes {
        // With `--json`, stdout stays the one JSON value of the diagnosis.
        let out: &mut dyn Write = if as_json { &mut *stderr } else { &mut *stdout };
        let line = event::inline(&change.to_string());
        let shown = writeln!(out, "{line}").and_then(|()| out.flush());
        match written(shown, stderr) {
            EXIT_OK => {}
            code => return Err(code),
        }
        change.apply().map_err(|e| doctor_failed(&e, stderr))?;
    }

    Ok(())
}

/// What `parinn status` shows.
pub(crate) struct Status {
    home: String,
    /// The store's path and size, once the home exists.
    store: Option<(String, Option<u64>)>,
    /// The schema version of the store, once it is made.
    schema_version: Option<u32>,
    /// The audit log's path and number of entries, once the home exists.
    audit: Option<(String, u64)>,
    /// Each counter's total and rise since the last acknowledgement.
    counters: Vec<(String, u64, u64)>,
    deployment_mode: String,
    awaiting_acceptance: Vec<String>,
    /// Each setting in force, as [`settings::shown`] shows it.
    settings: Value,
    /// Why managed policy is refused, when it is.
    managed_policy: Option<String>,
    /// The key store the home's keys are kept in (SEC-10).
    keys: KeyStoreKind,
    /// What the recovery key's entry holds, once the node started
    /// (OPS-03).
    recovery_key: Option<KeptRecoveryKey>,
    /// Where the node identity is read from (REC-24).
    identity: IdentitySource,
    /// The store's open and refused segments, once there is a store.
    segments: Option<segments::SegmentsStatus>,
    /// The transcript sources held or lost, once there is a store.
    sources: Option<sources::SourcesStatus>,
    /// How many session bindings an MCP server took and did not take
    /// (REC-13, REC-19), once any `SessionStart` was observed.
    bindings: Option<(u64, u64)>,
}

impl Status {
    fn json(&self) -> String {
        let counters: BTreeMap<&String, Value> = self
            .counters
            .iter()
            .map(|(name, total, since)| (name, json!({"total": total, "since_ack": since})))
            .collect();
        let mut status = json!({
            "home": self.home,
            "store": self.store.as_ref().map(|(p, b)| {
                json!({"path": p, "bytes": b, "schema_version": self.schema_version})
            }),
            "audit": self.audit.as_ref().map(|(p, n)| json!({"path": p, "entries": n})),
            "counters": counters,
            "deployment_mode": self.deployment_mode,
            "awaiting_acceptance": self.awaiting_acceptance,
            "settings": self.settings,
            "managed_policy": {"refused": self.managed_policy},
            "keys": {
                "store": self.keys.as_str(),
                "readable_by_agents": self.keys.readable_by_agents(),
                "where": self.keys.describe(),
                "recovery_key": self.recovery_key.as_ref().map(recovery_key_status::name),
            },
            "node_identity": identity_status::json(&self.identity),
            "fork_detection": identity_status::fork_detection_json(),
            "segments": self.segments.as_ref().map(segments::SegmentsStatus::json),
            "transcript_sources": self.sources.as_ref().map(sources::SourcesStatus::json),
        });
        // Named once any session binding was observed.
        if let Some((taken, untaken)) = self.bindings {
            status["mcp_server"] = json!({"bindings_taken": taken, "bindings_untaken": untaken});
        }

        status.to_string()
    }

    fn text(&self) -> String {
        let mut lines = Vec::new();
        match (&self.store, &self.audit) {
            (Some((store, bytes)), Some((audit, entries))) => {
                let size = bytes.map_or("none yet".to_owned(), |b| {
                    let schema = self
                        .schema_version
                        .map_or(String::new(), |v| format!(", schema version {v}"));
                    format!("{b} bytes{schema}")
                });
                lines.push(format!("home: {}", self.home));
                lines.push(format!("store: {store} ({size})"));
                lines.push(format!("audit log: {audit} ({entries} entries)"));
            }
            _ => lines.push(format!("home: {} (none yet)", self.home)),
        }
        let counters: Vec<String> = self
            .counters
            .iter()
            .map(|(name, total, since)| format!("{name} {total} ({since} since acknowledged)"))
            .collect();
        if self.store.is_some() {
            let counters = if counters.is_empty() {
                "none".to_owned()
            } else {
                counters.join(", ")
            };
            lines.push(format!("counters: {counters}"));
        }
        lines.push(format!("deployment mode: {}", self.deployment_mode));
        if !self.awaiting_acceptance.is_empty() {
            lines.push(format!(
                "awaiting acceptance (parinn configuration accept): {}",
                self.awaiting_acceptance.join(", ")
            ));
        }
        if let Some(why) = &self.managed_policy {
            lines.push(format!("managed policy refused: {why}"));
        }
        lines.push(format!("keys: {}", self.keys.describe()));
        lines.extend(self.recovery_key.as_ref().map(recovery_key_status::line));
        lines.push(identity_status::node_identity_line(&self.identity));
        lines.push(identity_status::FORK_DETECTION_LINE.to_owned());
        lines.extend(
            self.segments
                .iter()
                .flat_map(segments::SegmentsStatus::lines),
        );
        lines.extend(self.sources.iter().flat_map(sources::SourcesStatus::lines));
        lines.extend(
            self.bindings
                .map(|(taken, untaken)| binding_line(taken, untaken)),
        );

        lines.join("\n")
    }
}

/// What `parinn status` says of the MCP server: whether session bindings
/// are taken (REC-13, REC-19).
pub(crate) fn binding_line(taken: u64, untaken: u64) -> String {
    match (taken, untaken) {
        (0, untaken) => {
            format!("MCP server: none has taken a session binding on this node ({untaken} untaken)")
        }
        (taken, 0) => format!("MCP server: took {taken} session bindings"),
        (taken, untaken) => {
            format!("MCP server: took {taken} session bindings, {untaken} untaken")
        }
    }
}

/// `parinn status [--json]`: the home, the store, the audit log, the
/// non-zero counters and the settings in force (ADM-11, which phase 15
/// completes). Each key it ignores in a settings layer is audited
/// and counted (ADM-04, SEC-11). It exits 2 while the configuration or the repository
/// configuration fails validation (ADM-04).
pub(crate) fn status(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let Some(as_json) = json_flag("status", args, stderr) else {
        return EXIT_USAGE;
    };
    let home = match ctx.home() {
        Ok(home) => home,
        Err(e) => return failed("status", &e, stderr),
    };
    // The store's version is read first, and nothing in a refused store
    // is opened for writing (ADM-05).
    let segments = match segments::read(&home) {
        Ok(s) => s,
        Err(e) => return store_failed(ctx, "status", &e, stderr),
    };
    let (mut store, acts, recovery_key) = match opened(&home) {
        Ok(opened) => opened,
        Err(e) => return failed("status", &e, stderr),
    };
    let in_force = settings::in_force(ctx, &home, &acts);
    if in_force.loaded.principal_layer_failed() {
        return invalid_layers("status", &in_force.loaded, stderr);
    }
    for e in settings::audit_ignored(ctx, "status", &in_force) {
        let _ = writeln!(stderr, "parinn status: {e}");
    }
    // Each start marker left behind and each session binding left
    // untaken is counted before the counters are read (NFR-02, REC-19).
    if home.root().exists() {
        hook_handlers::count_unfinished(&home, (ctx.clock)(), None);
    }
    if let Some(store) = store.as_mut() {
        count_untaken_bindings(ctx, &home, store);
    }
    let counted = match home_counts("status", &home, &acts, stderr) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let refused = segments.as_ref().is_some_and(|s| !s.unsupported.is_empty());
    let mut status = status_of(&home, counted, &in_force);
    status.recovery_key = recovery_key;
    status.schema_version = segments.as_ref().map(|s| s.schema_version);
    status.segments = segments;
    status.bindings = store
        .as_ref()
        .and_then(|store| store.binding_counts().ok())
        .filter(|(taken, untaken)| taken + untaken > 0);
    status.sources = match sources::read(&home) {
        Ok(s) => s,
        Err(e) => return store_failed(ctx, "status", &e, stderr),
    };
    let text = if as_json {
        status.json()
    } else {
        status.text()
    };

    // A refused segment is named and exits 3 (ADM-05).
    match written(writeln!(stdout, "{text}"), stderr) {
        EXIT_OK if refused => EXIT_INTEGRITY,
        other => other,
    }
}

/// The status of `home`, given its audit log's counts.
pub(crate) fn status_of(
    home: &Home,
    audited: Option<Audited>,
    in_force: &settings::InForce,
) -> Status {
    let (store, audit) = (home.store(), home.audit());
    let mut status = Status {
        home: home.root().display().to_string(),
        store: None,
        schema_version: None,
        audit: None,
        counters: Vec::new(),
        deployment_mode: in_force.resolved.settings.deployment_mode().to_owned(),
        awaiting_acceptance: in_force
            .resolved
            .awaiting_acceptance
            .iter()
            .map(|k| k.name().to_owned())
            .collect(),
        settings: settings::shown(&in_force.resolved.settings),
        managed_policy: in_force
            .loaded
            .failures
            .iter()
            .find(|f| f.layer == SettingsLayer::ManagedPolicy)
            .map(ToString::to_string),
        keys: home.key_store().kind(),
        recovery_key: None,
        identity: home.identity().clone(),
        segments: None,
        sources: None,
        bindings: None,
    };
    if let Some(Audited {
        counts, entries, ..
    }) = audited
    {
        let bytes = fs::metadata(&store).ok().map(|m| m.len());
        status.store = Some((store.display().to_string(), bytes));
        status.audit = Some((audit.display().to_string(), entries));
        status.counters = counts
            .total
            .iter()
            .map(|(name, total)| {
                let since = counts.since_ack.get(name).copied().unwrap_or(0);
                (name.clone(), *total, since)
            })
            .collect();
    }

    status
}

/// `s` as a JSON string literal.
pub(crate) fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');

    out
}
