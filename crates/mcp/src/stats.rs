//! `stat_list` and `landmark_list` (§9.2, RCL-01). The record holds no
//! landmark before M3 records them, so that one answers an envelope with
//! no item. `stat_list` answers an envelope marked structural: counts
//! derived from the record within the recall scope, no content.

use std::collections::{BTreeMap, BTreeSet};

use administration::{AdminError, join};
use envelope::Envelope;
use serde_json::Value;

use crate::refusal::{Refusal, unread};
use crate::scope::{self, RecallScope};
use crate::{Served, Server, Unread};

const BAD_TIER: &str = "the tier is not a short word";

/// `arguments` with the scope `room` when they name none and the server
/// serves no run: a call with no run is served in no other scope. The
/// server chose it, not the caller, so it is not noted as an extension.
pub(crate) fn unbound_default(mut arguments: Value, run: Option<&str>) -> (Value, bool) {
    let chosen = run.is_none() && arguments["scope"].is_null();
    if chosen {
        arguments["scope"] = serde_json::json!("room");
    }

    (arguments, chosen)
}

impl Server {
    /// `landmark_list`: the landmark blocks of the scope, in the
    /// envelope; none are recorded yet.
    pub(crate) fn landmark_list(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> Result<Served, Refusal> {
        match &arguments["tier"] {
            Value::Null => {}
            Value::String(tier)
                if tier.len() <= 16 && tier.bytes().all(|b| b.is_ascii_alphanumeric()) => {}
            _ => return Err(BAD_TIER.into()),
        }
        let scope = self.scope_of(arguments, run, "landmark_list")?;
        self.note_extended("landmark_list", &scope);
        self.quarantine()?;

        Ok(Served {
            envelope: Envelope::default(),
            scope: Some(scope.name),
        })
    }

    /// `stat_list`: the counts within the scope the call names, in an
    /// envelope marked structural. A call that names no scope is served
    /// in the calling run, or in the personal room while the server
    /// serves no run.
    pub(crate) fn stat_list(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> Result<Served, Refusal> {
        let (arguments, chosen) = unbound_default(arguments.clone(), run);
        let scope = self.scope_of(&arguments, run, "stat_list")?;
        if !chosen {
            self.note_extended("stat_list", &scope);
        }
        let counts = self
            .store
            .stats(&scope.reach())
            .map_err(unread(Unread::Record))?;
        let runs = match scope.name {
            RecallScope::Run => u64::from(run.is_some()),
            _ => self.count_runs(&scope).map_err(unread(Unread::Record))?,
        };
        self.quarantine()?;

        Ok(Served {
            envelope: Envelope {
                structural: Some(vec![
                    ("events", counts.events),
                    ("runs", runs),
                    ("compactions", counts.compactions),
                    ("recalls", counts.recalls),
                ]),
                ..Envelope::default()
            },
            scope: Some(scope.name),
        })
    }

    /// How many runs have a seat `scope` reaches: one ingest recorded
    /// them in, or one they joined a room with (LANE-23). A join of any
    /// run's that adds it no seat is kept for the call's note (I6).
    fn count_runs(&self, scope: &scope::Scope) -> Result<u64, AdminError> {
        let mut found = BTreeSet::new();
        let mut names = BTreeMap::new();
        for run in self.store.ingested_runs()? {
            if let Some(seat) = self.store.seat(run.writer)? {
                if scope.covers(run.writer, seat.room) {
                    found.insert(run.run_name());
                }
                names.insert(seat.seat, run.run_name());
            }
        }
        let seats = names.keys().copied().collect();
        let (joined, left_out) = join::joined_seats(&self.store, self.node, &seats)?;
        self.joins_left_out.borrow_mut().extend(left_out);
        for joined in joined {
            if scope.covers(joined.writer, joined.room) {
                found.extend(names.get(&joined.personal_room_seat).cloned());
            }
        }

        Ok(found.len() as u64)
    }
}
