//! ENG-07, REC-13: the transcript parser on hostile transcripts. Each
//! input is a transcript: every line is checked against the recorded
//! shapes and classed, as ingest and the MCP server read it, in a
//! session whose ancestry is observed so the `user` path runs too, and
//! is searched for the events its envelopes name, as ingest and a purge
//! do (SEC-31), as a line of the class it got and as one ParleyInn's own
//! MCP server returned. The parser must never panic, and every line gets
//! exactly one outcome.
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use provenance::{Classified, Classifier, Session};
use record::event::Provenance;
use record::recall_result;
use redaction::Redactor;
use transcript::shape::Shapes;

/// The supported shapes and the rule set, built once per process.
fn parts() -> Option<&'static (Shapes, Redactor)> {
    static PARTS: OnceLock<Option<(Shapes, Redactor)>> = OnceLock::new();
    PARTS
        .get_or_init(|| {
            let (redactor, _) = Redactor::new(&[]).ok()?;
            Some((Shapes::supported(), redactor))
        })
        .as_ref()
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Some((shapes, redactor)) = parts() else {
        return;
    };
    let session = Session {
        ancestry_observed: true,
        nested: false,
    };
    let mut classifier = Classifier::new(shapes, session, redactor);
    let own = recall_result::OWN_SERVER_NAMES.map(|server| Provenance::Mcp(server.to_owned()));
    for line in text.split('\n') {
        let class = match classifier.line(line) {
            Classified::Unparsed(_) => Provenance::Unparsed,
            Classified::Line(class, _) => class,
        };
        for class in own.iter().chain([&class]) {
            let _ = recall_result::named_events(class, line);
        }
    }
});
