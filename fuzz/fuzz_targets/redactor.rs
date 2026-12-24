//! ENG-07, SEC-08: the redactor on hostile transcript lines. The input
//! is redacted as a line and as text, after the harness account
//! identifiers are learnt from it; the redactor must never panic, no AWS
//! access key may survive a line's redaction, and a line redacted a few
//! bytes at a time, as a long one is (SEC-05), must read as it does
//! redacted whole.
#![no_main]

use std::io::Cursor;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use redaction::Redactor;
use redaction::account::HarnessAccountIdentifiers;
use redaction::stream::Chunking;

/// The rule set and `patterns`, each of which must compile: one left out
/// would go unfuzzed.
fn compiled(patterns: &[&str]) -> Redactor {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_owned()).collect();
    match Redactor::new(&patterns) {
        Ok((redactor, refused)) if refused.is_empty() => redactor,
        Ok((_, refused)) => panic!("a pattern does not compile: {refused:?}"),
        Err(e) => panic!("the rule set does not compile: {e}"),
    }
}

/// The rule set and one principal's pattern, compiled once per process.
fn base() -> &'static Redactor {
    static BASE: OnceLock<Redactor> = OnceLock::new();
    BASE.get_or_init(|| compiled(&["ACME-[0-9]{8}"]))
}

/// The rule set and a principal's patterns, compiled once per process: three
/// whose matches may be longer than any buffer, two of which look around, and
/// one whose matches leave stretches those match in turn.
fn far() -> &'static Redactor {
    static FAR: OnceLock<Redactor> = OnceLock::new();
    FAR.get_or_init(|| {
        compiled(&[
            r"BEGIN[\s\S]*?END",
            r"\bx[^_]*?\b_",
            r"\W[^x]*\B\z",
            "ACME-[0-9]{8}",
        ])
    })
}

/// Buffers so small that most lines are longer.
const SMALL: Chunking = Chunking {
    chunk: 16,
    overlap: 48,
};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let mut ids = HarnessAccountIdentifiers::default();
    ids.learn(text);
    let Ok(redactor) = base().with_identifiers(&ids) else {
        return;
    };
    let line = redactor.redact_line(text);
    let again = redactor.redact_text(&line.text);
    assert!(
        again.rules.iter().all(|r| r != "aws_access_key"),
        "an AWS access key survived redaction: {:?}",
        line.text
    );
    let _ = redactor.redact_text(text);
    for redactor in [&redactor, far()] {
        let line = redactor.redact_line(text);
        let mut sink = Vec::new();
        let streamed = redactor.redact_stream(&mut Cursor::new(data), &mut sink, SMALL);
        let Ok(streamed) = streamed else {
            panic!("a line in memory is read and written: {streamed:?}");
        };
        // Only the search for a match longer than a buffer may reach the
        // scan limit where that of a line held whole does not.
        if streamed.limited {
            continue;
        }
        assert!(!line.limited, "past the scan limit: {:?}", line.text);
        assert_eq!(String::from_utf8_lossy(&sink), line.text);
        assert_eq!(streamed.rules, line.rules);
    }
});
