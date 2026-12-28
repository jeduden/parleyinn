//! What a line says in the device seat, recorded in the transaction that
//! appends the line, or the line is not recorded either: the prompt match
//! of a prompt line (PRV-08), the completion event of a background-end
//! line (REC-28), and the repeat owner no fork observation chose (REC-04).

use std::collections::BTreeSet;
use std::ops::Range;

use administration::node::Node;
use key::random::Entropy;
use record::event::EventKind;
use record::id::WriterId;
use serde_json::json;
use store::{Following, Follows};

use super::plan::Plan;
use super::{Seen, structural};
use crate::IngestError;
use crate::prompt::Outcome;

/// What an ingest recorded in the device seat with the lines it appended.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Said {
    pub(super) matched: usize,
    pub(super) conflicts: usize,
    pub(super) not_attended: usize,
    /// Each repeat owner chosen, with the run that repeats its lines.
    pub(super) owners: BTreeSet<(WriterId, WriterId)>,
}

impl Said {
    /// Adds what one more transaction recorded.
    pub(super) fn add(&mut self, mut more: Self) {
        self.matched += more.matched;
        self.conflicts += more.conflicts;
        self.not_attended += more.not_attended;
        self.owners.append(&mut more.owners);
    }
}

/// What follows from the events `range` of `plan`, none when nothing
/// does, and the counts of it, once it is recorded. `before` is what this
/// ingest recorded already: it chooses each repeat owner once.
pub(super) fn follows(
    plan: &Plan,
    range: &Range<usize>,
    (seen, node): (&Seen<'_>, &Node),
    before: &Said,
    entropy: &mut dyn Entropy,
) -> Result<(Option<Follows>, Said), IngestError> {
    let mut said = Said::default();
    let mut contents = Vec::new();
    let mut used = Vec::new();
    for (index, prompt_id, outcome) in &plan.prompts {
        if !range.contains(index) {
            continue;
        }
        let attended = seen.observed.attended(seen.session, prompt_id);
        said.matched += usize::from(*outcome == Outcome::Matched);
        said.conflicts += usize::from(*outcome == Outcome::Conflict);
        said.not_attended +=
            usize::from(seen.interactive && *outcome == Outcome::Matched && !attended);
        used.push((seen.session.to_owned(), prompt_id.clone()));
        let content = json!({
            "prompt_id": prompt_id,
            "result": outcome.as_str(),
            "attended": attended,
        });
        contents.push((Some(index - range.start), EventKind::PromptMatch, content));
    }
    for (index, tool_use_id) in &plan.completions {
        if range.contains(index) {
            let content = json!({"tool_use_id": tool_use_id});
            contents.push((
                Some(index - range.start),
                EventKind::CompletionEvent,
                content,
            ));
        }
    }
    for (owner, repeating) in plan.found.chosen(range).difference(&before.owners) {
        said.owners.insert((*owner, *repeating));
        let content = json!({
            "owner": owner.to_string(),
            "repeating": repeating.to_string(),
            "reason": "first recorded on this node",
        });
        contents.push((None, EventKind::RepeatOwner, content));
    }
    if contents.is_empty() {
        return Ok((None, said));
    }
    let events = contents
        .into_iter()
        .map(|(line, kind, content)| {
            let event = structural(kind, content, entropy)?;
            Ok(Following { line, event })
        })
        .collect::<Result<Vec<_>, IngestError>>()?;

    Ok((
        Some(Follows {
            writer: node.device_writer(),
            events,
            used,
        }),
        said,
    ))
}

#[cfg(test)]
mod tests;
