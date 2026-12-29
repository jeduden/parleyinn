//! The command line.

use std::fmt;
use std::num::ParseIntError;
use std::path::PathBuf;
use std::time::Duration;

pub const USAGE: &str = "usage: watch-program --checkout DIR --report FILE \
[--restrict-to REPORT] [--timeout SECS] [--env NAME]... -- COMMAND...";

/// How long a check may run when no time is given.
const TIMEOUT: Duration = Duration::from_secs(3600);

/// Why a command line was not understood.
#[derive(Debug)]
pub struct UsageError {
    why: String,
    source: Option<ParseIntError>,
}

impl<T: Into<String>> From<T> for UsageError {
    fn from(why: T) -> Self {
        let (why, source) = (why.into(), None);
        Self { why, source }
    }
}

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for UsageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_ref().map(|e| e as _)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub checkout: PathBuf,
    pub report: PathBuf,
    /// The report of an earlier watched run, to lock the check to.
    pub restrict_to: Option<PathBuf>,
    pub timeout: Duration,
    pub env: Vec<String>,
    pub command: Vec<String>,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, UsageError> {
        let mut args = args.into_iter();
        let (mut checkout, mut report, mut restrict_to) = (None, None, None);
        let (mut timeout, mut env) = (TIMEOUT, Vec::new());
        while let Some(flag) = args.next() {
            if flag == "--" {
                break;
            }
            let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
            match flag.as_str() {
                "--checkout" => checkout = Some(PathBuf::from(value)),
                "--report" => report = Some(PathBuf::from(value)),
                "--env" => env.push(value),
                "--restrict-to" => restrict_to = Some(PathBuf::from(value)),
                "--timeout" => {
                    let seconds = value.parse().map_err(|source| UsageError {
                        why: format!("not a number of seconds: {value}"),
                        source: Some(source),
                    })?;
                    timeout = Duration::from_secs(seconds);
                }
                _ => return Err(format!("unknown option {flag}").into()),
            }
        }
        let command: Vec<String> = args.collect();
        if command.is_empty() {
            return Err("no command to run".into());
        }
        Ok(Self {
            checkout: checkout.ok_or("no --checkout")?,
            report: report.ok_or("no --report")?,
            restrict_to,
            timeout,
            env,
            command,
        })
    }
}

#[cfg(test)]
mod tests;
