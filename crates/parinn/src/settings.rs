//! The settings layers as a command reads them (ADM-04): where each is,
//! the settings the last accepted configuration set, read from the
//! record (I10), and the audit entries for a layer that fails or a key
//! that is ignored (I6).

use std::path::PathBuf;

use administration::AdminError;
use administration::act::{Recorded, accepted_settings, acts, capture_is_on, capture_is_on_in};
use administration::home::Home;
use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use configuration::key::{Kind as ValueKind, key};
use configuration::layer::LayerValues;
use configuration::source::{CONFIGURATION, repository_configuration};
use configuration::{
    IgnoredKey, Loaded, Reason, Resolved, Settings, SettingsLayer, Sources, Value, load,
};
use key::certificate::{SeatCertificate, SeatKind};
use serde_json::{Map, json};
use store::Store;

use crate::Context;

/// The settings layers as read, and resolved.
#[derive(Debug)]
pub(crate) struct InForce {
    pub loaded: Loaded,
    pub resolved: Resolved,
}

/// Where the settings layers are for `home`, run from the context's
/// working directory.
pub(crate) fn sources(ctx: &Context, home: &Home) -> Sources {
    Sources {
        configuration: home.root().join(CONFIGURATION),
        repository: ctx
            .working_dir
            .as_deref()
            .and_then(repository_configuration),
        managed: ctx.managed_policy.clone(),
        running: ctx.os_user,
    }
}

/// The principal acts this node recorded; none before its first start
/// finished: no store, a store with no seat, or a start still staged.
pub(crate) fn recorded_acts(home: &Home) -> Result<Vec<Recorded>, String> {
    opened_acts(home).map(|(_, acts)| acts)
}

/// `home`'s store, opened when it exists, with the principal acts it
/// holds, as [`recorded_acts`] reads them.
pub(crate) fn opened_acts(home: &Home) -> Result<(Option<Store>, Vec<Recorded>), String> {
    if !home.store().exists() {
        return Ok((None, Vec::new()));
    }
    let store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    let acts = acts_in(home, &store)?;

    Ok((Some(store), acts))
}

/// The principal acts `store`, `home`'s open store, holds; none before
/// the node's first start finished.
pub(crate) fn acts_in(home: &Home, store: &Store) -> Result<Vec<Recorded>, String> {
    if home.staged().exists() || store.seats().map_err(|e| e.to_string())?.is_empty() {
        return Ok(Vec::new());
    }
    let node = Node::find(home, store).map_err(|e| e.to_string())?;

    acts(store, &node).map_err(|e| e.to_string())
}

/// Whether capture is on in `home`, whose open store is `store`, by what
/// [`acts_in`] read there (ADM-02). Where the acts do not read, as when
/// the content of a large one is lost, the acts [`capture_is_on_in`] needs
/// of the node's device seat may still. Without its device key, as once
/// `parinn uninstall --remove device-key` ran, a home does not say which
/// device seat is the node's current one, so any that last turned capture
/// off keeps it off.
///
/// # Errors
///
/// Fails with why when those do not read either, so that whether capture
/// is on is not known (I6).
pub(crate) fn capture_is_on_by(
    read: &Result<Vec<Recorded>, String>,
    home: &Home,
    store: &Store,
) -> Result<bool, String> {
    if let Ok(acts) = read {
        return Ok(capture_is_on(acts));
    }
    let on = match Node::find(home, store) {
        Ok(node) => capture_is_on_in(store, node.device_writer()),
        Err(_) => on_by_every_device_seat(store),
    };

    on.map_err(|e| e.to_string())
}

/// Whether capture is on in `ctx`'s home, read without changing it, for a
/// verb that needs neither the home nor its store (ADM-02): on before
/// there is a store, which would hold the act that turned it off.
///
/// # Errors
///
/// Fails with why when the home, its store or the acts in it do not read,
/// for the verb to say (I6).
pub(crate) fn capture_is_on_in_home(ctx: &Context) -> Result<bool, String> {
    let home = ctx.home().map_err(|e| e.to_string())?;
    if !home.store().exists() {
        return Ok(true);
    }
    let store = Store::open_read_only_made(&home.store()).map_err(|e| e.to_string())?;

    store.map_or(Ok(true), |store| {
        capture_is_on_by(&acts_in(&home, &store), &home, &store)
    })
}

/// The audit entry for a failure to read whether capture is on, under
/// `operation`, which goes on without knowing it (ADM-02, I6).
pub(crate) fn capture_unread(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::CaptureUnread,
        operation,
        detail: "whether capture is on could not be read",
    }
}

/// Whether no device seat of `store` last turned capture off. Every device
/// seat counts: without the device key the home does not say which room is
/// its personal room either, and one of another node could so only keep
/// capture off, never turn it on. It fails on a seat whose certificate does
/// not read, which may be a device seat's.
pub(crate) fn on_by_every_device_seat(store: &Store) -> Result<bool, AdminError> {
    let mut on = true;
    for seat in store.seats()? {
        if SeatCertificate::from_value(&seat.certificate)?.seat_kind == SeatKind::Device {
            on &= capture_is_on_in(store, seat.writer)?;
        }
    }

    Ok(on)
}

/// The settings the last accepted configuration set, each still a
/// settings key of a kind it takes; none before the first acceptance.
pub(crate) fn accepted(acts: &[Recorded]) -> LayerValues {
    accepted_settings(acts)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((key(name)?, Value::from_json(value)?)))
        .collect()
}

/// The settings layers in force for `home`, given its principal acts.
pub(crate) fn in_force(ctx: &Context, home: &Home, acts: &[Recorded]) -> InForce {
    in_force_from(&sources(ctx, home), acts)
}

/// The settings layers in force as read from `sources`, given the
/// principal acts the record holds.
pub(crate) fn in_force_from(sources: &Sources, acts: &[Recorded]) -> InForce {
    in_force_loaded(load(sources), acts)
}

/// The settings layers in force as `loaded` holds them, given the
/// principal acts the record holds.
pub(crate) fn in_force_loaded(loaded: Loaded, acts: &[Recorded]) -> InForce {
    let resolved = configuration::resolve(&loaded.layers, &accepted(acts));

    InForce { loaded, resolved }
}

/// What a configuration acceptance records of `layer`: every key it
/// sets, as JSON, a trust policy key left out.
pub(crate) fn recorded(layer: &LayerValues) -> serde_json::Value {
    let settings: Map<String, serde_json::Value> = layer
        .iter()
        .filter(|(k, _)| k.trust_policy().is_none())
        .map(|(k, v)| (k.name().to_owned(), v.to_json()))
        .collect();

    serde_json::Value::Object(settings)
}

/// Each setting in force, by settings key, as `parinn status --json`
/// shows it. A list shows how many entries it holds and any other text
/// than a listed choice only that it is set, so a redaction pattern or a configuration pin's text
/// reaches no output.
pub(crate) fn shown(settings: &Settings) -> serde_json::Value {
    let shown: Map<String, serde_json::Value> = settings
        .iter()
        .map(|(k, v)| {
            let value = match (k.spec().kind, v) {
                (ValueKind::Text { .. }, _) => json!({"set": true}),
                (_, Value::Texts(items)) => json!({"entries": items.len()}),
                _ => v.to_json(),
            };
            (k.name().to_owned(), value)
        })
        .collect();

    serde_json::Value::Object(shown)
}

/// The audit entry for each layer that failed and each key ignored,
/// under `operation`.
pub(crate) fn occurrences<'a>(operation: &'static str, f: &'a InForce) -> Vec<Occurrence<'a>> {
    let failed = f.loaded.failures.iter().map(|failure| {
        let (counter, detail) = match failure.layer {
            SettingsLayer::Configuration => (Counter::SettingsLayerInvalid, "configuration failed"),
            SettingsLayer::RepositoryConfiguration => (
                Counter::SettingsLayerInvalid,
                "repository configuration failed",
            ),
            SettingsLayer::ManagedPolicy => (
                Counter::ManagedPolicyInvalid,
                "managed policy is writable by the principal or invalid; \
                 no B1 to B3 component starts and no widening act is taken",
            ),
        };
        Occurrence::Degraded {
            kind: Kind::Rejected,
            counter,
            operation,
            detail,
        }
    });
    let ignored = f.resolved.ignored.iter().map(|i| ignored(operation, i));

    failed.chain(ignored).collect()
}

/// The audit entry for an accepted configuration that cannot be read,
/// under `operation`, as what records goes on without it (I6, I9).
pub(crate) fn unread(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::SettingsLayerInvalid,
        operation,
        detail: "accepted configuration not read",
    }
}

/// The audit entry for one ignored key.
fn ignored<'a>(operation: &'static str, i: &'a IgnoredKey) -> Occurrence<'a> {
    let (counter, detail, key) = match (i.reason, i.key.trust_policy()) {
        (Reason::TrustPolicy, Some(class)) => (
            Counter::TrustPolicyKeyIgnored,
            match i.layer {
                SettingsLayer::Configuration => "configuration: rejected trust override for",
                SettingsLayer::RepositoryConfiguration => {
                    "repository configuration: rejected trust override for"
                }
                SettingsLayer::ManagedPolicy => "managed policy: rejected trust override for",
            },
            class,
        ),
        (Reason::ManagedPolicyOnly, _) => (
            Counter::ConfigurationKeyIgnored,
            "ignored configuration key only managed policy sets",
            i.key.name(),
        ),
        _ => (
            Counter::RepositoryConfigurationKeyIgnored,
            "repository configuration attempted to loosen",
            i.key.name(),
        ),
    };

    Occurrence::Keyed {
        kind: Kind::Rejected,
        counter,
        operation,
        detail,
        key,
    }
}

/// Audits every layer that failed and every key ignored, as a command
/// that records goes on (I9); returns what the audit log refused, for
/// the command to say.
pub(crate) fn audit(ctx: &Context, operation: &'static str, f: &InForce) -> Vec<String> {
    occurrences(operation, f)
        .iter()
        .filter_map(|o| ctx.audit(o).err().map(|e| e.to_string()))
        .collect()
}

/// Audits every key ignored, as `parinn status` does before it reads the
/// counters; returns what the audit log refused.
pub(crate) fn audit_ignored(ctx: &Context, operation: &'static str, f: &InForce) -> Vec<String> {
    f.resolved
        .ignored
        .iter()
        .filter_map(|i| ctx.audit(&ignored(operation, i)).err())
        .map(|e| e.to_string())
        .collect()
}

/// The managed policy path a build reads: the documented one, or in a
/// development build the one `PARINN_TEST_MANAGED_POLICY` names.
#[must_use]
pub fn managed_policy(dev_override: Option<std::ffi::OsString>) -> PathBuf {
    dev_override
        .filter(|p| cfg!(debug_assertions) && !p.is_empty())
        .map_or_else(
            || PathBuf::from(configuration::source::MANAGED_POLICY),
            PathBuf::from,
        )
}

/// Where this OS's harness keeps its managed settings.
#[cfg(target_os = "macos")]
const HARNESS_MANAGED: &str = "/Library/Application Support/ClaudeCode/managed-settings.json";
/// Where this OS's harness keeps its managed settings.
#[cfg(target_os = "windows")]
const HARNESS_MANAGED: &str = r"C:\Program Files\ClaudeCode\managed-settings.json";
/// Where this OS's harness keeps its managed settings.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const HARNESS_MANAGED: &str = "/etc/claude-code/managed-settings.json";

/// The harness's managed settings path a build reads: this OS's
/// documented one, or in a development build the one
/// `PARINN_TEST_HARNESS_MANAGED` names (ADM-03).
#[must_use]
pub fn harness_managed(dev_override: Option<std::ffi::OsString>) -> PathBuf {
    dev_override
        .filter(|p| cfg!(debug_assertions) && !p.is_empty())
        .map_or_else(|| PathBuf::from(HARNESS_MANAGED), PathBuf::from)
}

#[cfg(test)]
pub(crate) mod tests;
