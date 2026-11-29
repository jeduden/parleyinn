//! The flags of `parinn result-receipt`: each takes a value, none
//! repeats, and a few verbs take positional words first.

use std::collections::BTreeMap;

use super::Failure;

/// The command line after its verb.
#[derive(Debug, Default)]
pub(crate) struct Flags {
    positional: Vec<String>,
    named: BTreeMap<String, String>,
}

impl Flags {
    /// The flags among `allowed` and exactly `positional` words.
    ///
    /// # Errors
    ///
    /// Names the flag or word that is unknown, repeated, valueless or
    /// missing.
    pub(crate) fn parse(
        args: impl Iterator<Item = String>,
        allowed: &[&str],
        positional: usize,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args;
        while let Some(arg) = args.next() {
            let Some(name) = arg.strip_prefix("--") else {
                out.positional.push(arg);
                continue;
            };
            if !allowed.contains(&name) {
                return Err(format!("unknown flag {arg:?}"));
            }
            let value = args.next().ok_or_else(|| format!("{arg} wants a value"))?;
            if out.named.insert(name.to_owned(), value).is_some() {
                return Err(format!("{arg} is given twice"));
            }
        }
        if out.positional.len() != positional {
            return Err(format!(
                "want {positional} argument(s), got {}",
                out.positional.len()
            ));
        }

        Ok(out)
    }

    /// The flag's value, when given.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.named.get(name).map(String::as_str)
    }

    /// The flag's value.
    pub(crate) fn required(&self, name: &str) -> Result<&str, Failure> {
        self.get(name)
            .ok_or_else(|| Failure::Usage(format!("--{name} is required")))
    }

    /// The flag's value, a Git object id: 40 or 64 lowercase hex digits.
    pub(crate) fn object(&self, name: &str) -> Result<&str, Failure> {
        let value = self.required(name)?;
        let hex = value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if hex && matches!(value.len(), 40 | 64) {
            Ok(value)
        } else {
            Err(Failure::Usage(format!(
                "--{name} is not a Git object id (40 or 64 lowercase hex digits)"
            )))
        }
    }

    /// The `n`th positional word.
    pub(crate) fn positional(&self, n: usize) -> Result<&str, Failure> {
        self.positional
            .get(n)
            .map(String::as_str)
            .ok_or_else(|| Failure::Usage("a receipt file is required".to_owned()))
    }
}

#[cfg(test)]
mod tests;
