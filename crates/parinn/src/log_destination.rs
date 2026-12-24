//! Where a command's structured log goes (OPS-05): the home's log file, or
//! stderr where `structured_log.destination` says so. A hook handler logs to
//! the log file whatever the setting, and writes nothing to stderr
//! (§9.1).

use std::ffi::OsString;

use administration::home::Home;

use crate::LogSettings;

/// The structured log of the command `command` names: as
/// [`structured_log`](crate::structured_log), going to stderr where the
/// settings say so, unless the command is a hook handler's.
#[must_use]
pub fn command_structured_log(
    command: Option<&str>,
    parinn_home: Option<OsString>,
    home: Option<OsString>,
    home_id: Option<OsString>,
    settings: LogSettings,
    clock: fn() -> u64,
) -> structured_log::StructuredLog {
    let may_use_stderr = command != Some("hook");
    crate::log_where(parinn_home, home, home_id, settings, clock, may_use_stderr)
}

/// `work` as another thread runs it, logging where this one does.
pub(crate) fn carried<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let log = tracing::dispatcher::get_default(Clone::clone);
    move || tracing::dispatcher::with_default(&log, work)
}

/// Whether `structured_log.destination` of `home` says stderr: managed policy
/// over the principal's configuration, a repository's never. The key
/// awaits no acceptance, so what the layers say is in force.
pub(crate) fn set_to_stderr(home: &Home, settings: &LogSettings) -> bool {
    let loaded = configuration::load(&configuration::Sources {
        configuration: home.root().join(configuration::source::CONFIGURATION),
        repository: None,
        managed: settings.managed.clone(),
        running: settings.os_user,
    });
    let destination = configuration::key::key("structured_log.destination").and_then(|k| {
        let managed = loaded.layers.managed.get(&k);
        managed.or_else(|| loaded.layers.configuration.get(&k))
    });
    matches!(destination, Some(configuration::Value::Text(t)) if t == "stderr")
}

#[cfg(test)]
pub(crate) mod tests;
