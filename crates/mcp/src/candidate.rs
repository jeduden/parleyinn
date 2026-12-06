//! `pin_candidate_propose` (PIN-02): text an agent proposes is recorded as
//! a pin candidate, an `assistant` event of the device seat's writer with
//! no pin author. It is never a pin: no tool confirms it, and none makes
//! a pin restore (I2). The text is kept verbatim, so text a redaction
//! would change, over a pin's bounds or holding a restore block delimiter
//! is refused, counted and never stored (SEC-08, PIN-03, INJ-08, I6).

use administration::pin;
use key::random::{OsEntropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::{Value, json};
use store::NewEvent;

use crate::{Note, Server};

/// The type a candidate takes when the call names none.
const DEFAULT_TYPE: &str = "constraint";

const WANTS_TEXT: &str = "pin_candidate_propose wants a text";
const BAD_TYPE: &str = "pin_candidate_propose: type is not a pin type";
const TOO_LONG: &str = "pin_candidate_propose: the text is over 1,000 characters";
const DELIMITER: &str = "pin_candidate_propose: the text holds a restore block delimiter";
const REASON_LONG: &str = "pin_candidate_propose: the reason is over 1,000 characters";
const SECRET: &str = "pin_candidate_propose: the text holds a secret";
const NOT_SERVED: &str = "this server records no pin candidates";
const NOT_RECORDED: &str = "the pin candidate could not be recorded";

impl Server {
    /// Records the candidate `arguments` propose under `run`, and answers
    /// with its id and who can confirm it; the answer is an error when
    /// nothing was recorded.
    pub(crate) fn pin_candidate_propose(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> (String, bool) {
        match self.propose(arguments, run) {
            Ok(id) => (
                format!(
                    "Pin candidate {id} is recorded as proposed text, not a pin. \
Only your principal can confirm it, at a terminal; nothing it says restores until then."
                ),
                false,
            ),
            Err((fixed, detail)) => {
                self.notes.borrow_mut().push(detail);

                (fixed.to_owned(), true)
            }
        }
    }

    fn propose(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> Result<String, (&'static str, Note)> {
        let refused = |fixed, detail| (fixed, Note::PinCandidateRefused(detail));
        let text = arguments["text"]
            .as_str()
            .ok_or_else(|| refused(WANTS_TEXT, "no text"))?;
        let pin_type = arguments["type"].as_str().unwrap_or(DEFAULT_TYPE);
        if !pin::is_type(pin_type) {
            return Err(refused(BAD_TYPE, "not a pin type"));
        }
        match pin::check_text(text) {
            Err(pin::TextRefusal::TooLong) => return Err(refused(TOO_LONG, "text too long")),
            Err(pin::TextRefusal::Delimiter) => {
                return Err(refused(DELIMITER, "text holds a restore block delimiter"));
            }
            Ok(()) => {}
        }
        let writer = self.recall_writer.as_ref();
        let Some((writer, redact)) = writer.and_then(|w| Some((w.writer, w.redact.as_deref()?)))
        else {
            return Err(refused(NOT_SERVED, "not served"));
        };
        let (redacted, _, limited) = redact(text);
        if limited || redacted != text {
            return Err(refused(SECRET, "text holds a secret"));
        }
        // The reason is the agent's own words about why: refused whole,
        // never cut or altered, when over the bound or holding a secret.
        let reason = arguments["reason"].as_str();
        if reason.is_some_and(|r| r.chars().count() > pin::MAX_CHARS) {
            return Err(refused(REASON_LONG, "reason too long"));
        }
        if reason.is_some_and(|r| {
            let (redacted, _, limited) = redact(r);
            limited || redacted != r
        }) {
            return Err(refused(SECRET, "reason holds a secret"));
        }
        let content = json!({
            "text": text,
            "pin_type": pin_type,
            "reason": reason,
            "run": run,
        });
        let appended = candidate_event(content)
            .and_then(|event| self.store.append(writer, &[event]).ok())
            .and_then(|addresses| addresses.into_iter().next());

        appended
            .map(|address| address.to_string())
            .ok_or((NOT_RECORDED, Note::PinCandidateNotRecorded))
    }
}

/// The pin candidate event of `content`, under a key of its own.
fn candidate_event(content: Value) -> Option<NewEvent> {
    let key = draw(&mut OsEntropy).ok()?;

    Some(NewEvent {
        kind: EventKind::PinCandidate,
        provenance: Provenance::Assistant,
        content,
        commitment_key: CommitmentKey::from_bytes(key),
        transcript_timestamp: None,
    })
}
