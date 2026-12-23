//! The store of kept passes: whether an earlier pass answers a check,
//! what of an execution is kept, and when a check is stopped (ENG-48).
//! It is laid out by entry digest, so another check entry starts empty,
//! and two processes can share it.

use std::path::PathBuf;

use crate::files::{Read, remove, write};
use crate::kept::{self, Entries, Pass};
use crate::log::{self, Counted, Event, NotKept, Refusal, Stop};
use crate::{Digest, Error, Finder, InputList};

/// A check, by its entry digest and whether its entry declares that its
/// pass may be reused (ENG-42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check {
    pub entry: Digest,
    pub declares_reuse: bool,
}

/// How a watched check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Passed,
    Failed,
    /// It timed out or was killed (ENG-48 sets those apart from a
    /// failure).
    NoAnswer,
}

/// A watched execution of a check.
#[derive(Debug, Clone)]
pub struct Execution {
    /// The input list the execution's report gives.
    pub list: InputList,
    pub answer: Answer,
    /// What the watch program found not to store.
    pub reasons: Vec<String>,
    /// Whether a restricted check of `list` passed. A restricted check
    /// that fails is no answer and is not told to the store.
    pub restricted_passed: bool,
    /// The run a reused pass names.
    pub run: String,
    /// The tree the check ran on.
    pub tree: String,
}

/// How to answer a check.
#[derive(Debug, PartialEq, Eq)]
pub enum Lookup {
    /// Every fact of this pass's input list holds.
    Reused(Pass),
    /// Run a restricted check of this input list first.
    Restricted(InputList),
    /// Run the check watched.
    Watched(Refusal),
}

/// What became of an execution handed to the store.
#[derive(Debug, PartialEq, Eq)]
pub enum Keeping {
    Kept,
    NotKept(Vec<NotKept>),
    /// The check gave a pass and a failure for the same facts, and is
    /// not reused again under its entry.
    Stopped(Stop),
}

/// The kept passes under one folder.
#[derive(Debug)]
pub struct Store {
    root: PathBuf,
}

/// One check's part of the store.
struct Entry<'a> {
    store: &'a Store,
    digest: Digest,
}

impl Store {
    /// The store under `root`, which is created when first written.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Whether an earlier pass answers `check` as `finder` finds it,
    /// and otherwise how to run it.
    ///
    /// # Errors
    ///
    /// Fails when the store or the finder cannot be used. The check then
    /// runs watched.
    pub fn lookup(&self, check: &Check, finder: &dyn Finder) -> Result<Lookup, Error> {
        let entry = self.entry(check);
        if !check.declares_reuse {
            return entry.refuse(Refusal::Undeclared);
        }
        if entry.stopped()? {
            return entry.refuse(Refusal::Stopped);
        }
        entry.answer(finder)
    }

    /// Keeps what a watched execution of `check` gave: its pass, or
    /// the memory of its failure.
    ///
    /// # Errors
    ///
    /// Fails when the store or the finder cannot be used.
    pub fn keep(
        &self,
        check: &Check,
        execution: &Execution,
        finder: &dyn Finder,
    ) -> Result<Keeping, Error> {
        let entry = self.entry(check);
        if !check.declares_reuse {
            return entry.not_kept(vec![NotKept::Undeclared]);
        }
        if entry.stopped()? {
            return entry.not_kept(vec![NotKept::Stopped]);
        }
        match execution.answer {
            Answer::Passed => entry.passed(execution, finder),
            Answer::Failed => entry.failed(execution, finder),
            Answer::NoAnswer => entry.no_pass(execution, NotKept::NoAnswer),
        }
    }

    /// Everything counted, oldest first, `None` for a line that cannot
    /// be read.
    ///
    /// # Errors
    ///
    /// Fails when the log cannot be read.
    pub fn counts(&self) -> Result<Vec<Option<Counted>>, Error> {
        log::read(&self.log())
    }

    fn log(&self) -> PathBuf {
        self.root.join("counts.log")
    }

    fn entry(&self, check: &Check) -> Entry<'_> {
        Entry {
            store: self,
            digest: check.entry,
        }
    }
}

impl Entry<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.store.root.join(self.digest.to_string()).join(name)
    }

    fn count(&self, event: Event) -> Result<(), Error> {
        let counted = Counted {
            entry: self.digest,
            event,
        };
        log::append(&self.store.log(), &counted)
    }

    fn refuse(&self, refusal: Refusal) -> Result<Lookup, Error> {
        self.count(Event::Refused(refusal))?;
        Ok(Lookup::Watched(refusal))
    }

    fn not_kept(&self, reasons: Vec<NotKept>) -> Result<Keeping, Error> {
        for reason in &reasons {
            self.count(Event::NotKept(reason.clone()))?;
        }
        Ok(Keeping::NotKept(reasons))
    }

    fn stopped(&self) -> Result<bool, Error> {
        let marker = self.path("stopped");
        marker.try_exists().map_err(Error::at(&marker))
    }

    fn stop(&self, stop: Stop) -> Result<(), Error> {
        write(&self.path("stopped"), b"")?;
        self.count(Event::Stopped(stop))
    }

    /// Counts each corrupt one of `entries` and gives the others.
    fn readable<T>(&self, entries: Entries<T>) -> Result<(Vec<T>, bool), Error> {
        for _ in 0..entries.corrupt {
            self.count(Event::Corrupt)?;
        }
        Ok((entries.found, entries.corrupt > 0))
    }

    /// Whether `finder` finds every fact of a remembered failure, and
    /// whether one could not be read.
    fn failure_on(&self, finder: &dyn Finder) -> Result<(bool, bool), Error> {
        let (failures, corrupt) = self.readable(kept::read_failures(&self.path("failures"))?)?;
        for failure in failures {
            if failure.holds(finder).map_err(Error::Find)? {
                return Ok((true, corrupt));
            }
        }
        Ok((false, corrupt))
    }

    /// Looks through the kept input lists for a pass whose facts hold,
    /// and failing that for a list only file contents differ from.
    fn answer(&self, finder: &dyn Finder) -> Result<Lookup, Error> {
        let (held, unread) = self.failure_on(finder)?;
        if unread {
            return self.refuse(Refusal::Corrupt);
        }
        let folder = self.path("lists");
        let (slots, mut corrupt) = self.readable(kept::read_slots(&folder)?)?;
        let none = slots.is_empty();
        let mut restricted = None;
        for slot in slots.into_iter().take(kept::LISTS) {
            let now = InputList::found(&slot.list.names(), finder).map_err(Error::Find)?;
            match kept::read_pass(&self.path("passes"), now.digest()) {
                Read::Found(pass) => return self.reuse(pass, held),
                Read::Corrupt => {
                    self.count(Event::Corrupt)?;
                    corrupt = true;
                }
                Read::Missing => {}
            }
            if restricted.is_none() && slot.list.differs_in_contents_only(&now) {
                restricted = Some(slot.list);
            }
        }
        match restricted {
            Some(list) => self.restrict(list),
            None if corrupt => self.refuse(Refusal::Corrupt),
            None if none => self.refuse(Refusal::NothingKept),
            None => self.refuse(Refusal::FactsDiffer),
        }
    }

    fn reuse(&self, pass: Pass, failure_held: bool) -> Result<Lookup, Error> {
        if failure_held {
            self.stop(Stop::BothHold)?;
            return self.refuse(Refusal::Stopped);
        }
        kept::use_list(&self.path("lists"), &pass.facts)?;
        Ok(Lookup::Reused(pass))
    }

    fn restrict(&self, list: InputList) -> Result<Lookup, Error> {
        kept::use_list(&self.path("lists"), &list)?;
        self.count(Event::Refused(Refusal::ContentsDiffer))?;
        Ok(Lookup::Restricted(list))
    }

    /// Writes the pass before looking for a failure, as [`Self::failed`]
    /// writes the failure before looking for a pass: of two processes,
    /// at least one then sees both.
    fn passed(&self, execution: &Execution, finder: &dyn Finder) -> Result<Keeping, Error> {
        let mut reasons: Vec<_> = execution
            .reasons
            .iter()
            .cloned()
            .map(NotKept::Watch)
            .collect();
        if !execution.restricted_passed {
            reasons.push(NotKept::NoRestrictedPass);
        }
        if reasons.is_empty() {
            self.write_pass(execution)?;
        }
        let (held, unread) = self.failure_on(finder)?;
        if held {
            self.stop(Stop::PassAfterFailure)?;
            return Ok(Keeping::Stopped(Stop::PassAfterFailure));
        }
        if unread {
            self.withdraw(execution, &mut reasons)?;
        }
        if reasons.is_empty() {
            return Ok(Keeping::Kept);
        }
        self.not_kept(reasons)
    }

    /// Takes back the pass just written, where a remembered failure
    /// that cannot be read may be about it.
    fn withdraw(&self, execution: &Execution, reasons: &mut Vec<NotKept>) -> Result<(), Error> {
        if reasons.is_empty() {
            let name = execution.list.digest().to_string();
            remove(&self.path("passes").join(name))?;
        }
        reasons.push(NotKept::Corrupt);
        Ok(())
    }

    fn write_pass(&self, execution: &Execution) -> Result<(), Error> {
        let pass = Pass {
            run: execution.run.clone(),
            tree: execution.tree.clone(),
            input_list: execution.list.digest(),
            facts: execution.list.clone(),
        };
        kept::write_pass(&self.path("passes"), &pass)?;
        kept::use_list(&self.path("lists"), &execution.list)
    }

    fn failed(&self, execution: &Execution, finder: &dyn Finder) -> Result<Keeping, Error> {
        // An empty list holds on every tree, so it remembers nothing.
        if execution.list != InputList::default() {
            kept::write_failure(&self.path("failures"), &execution.list)?;
        }
        let (passes, _) = self.readable(kept::read_passes(&self.path("passes"))?)?;
        for pass in passes {
            if pass.facts.holds(finder).map_err(Error::Find)? {
                self.stop(Stop::FailureAfterPass)?;
                return Ok(Keeping::Stopped(Stop::FailureAfterPass));
            }
        }
        self.no_pass(execution, NotKept::Failed)
    }

    /// Counts an execution that gave no pass: `why`, then each watch reason.
    fn no_pass(&self, execution: &Execution, why: NotKept) -> Result<Keeping, Error> {
        let watched = execution.reasons.iter().cloned().map(NotKept::Watch);
        self.not_kept([why].into_iter().chain(watched).collect())
    }
}

#[cfg(test)]
mod tests;
