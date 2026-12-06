use super::recall_calls::{device, recording, tool};
use super::*;

/// The pin candidates the device seat recorded.
fn candidates(f: &Fixture) -> Vec<(Value, String)> {
    let store = Store::open(&f.home.store()).unwrap();
    store
        .log(device(f))
        .unwrap()
        .into_iter()
        .filter(|s| s.link.header.kind == EventKind::PinCandidate)
        .map(|s| (s.content.unwrap(), s.link.header.provenance.name()))
        .collect()
}

fn propose(server: &mut Server, arguments: Value) -> Value {
    tool(server, "pin_candidate_propose", arguments)
}

fn said(result: &Value) -> String {
    result["content"][0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn a_proposal_is_recorded_as_proposed_text_with_no_pin_author() {
    let f = fixture();
    let mut server = recording(&f);

    let result = propose(
        &mut server,
        json!({"text": "Always run go test before committing", "type": "constraint"}),
    );

    assert_eq!(result["isError"], false, "{result}");
    let said = said(&result);
    assert!(said.starts_with("Pin candidate "), "{said}");
    assert!(said.contains("not a pin"), "{said}");
    assert!(
        said.contains("Only your principal can confirm it"),
        "{said}"
    );
    let found = candidates(&f);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1, "assistant");
    assert_eq!(found[0].0["text"], "Always run go test before committing");
    assert_eq!(found[0].0["pin_type"], "constraint");
    assert!(found[0].0.get("author").is_none());
    assert!(server.take_notes().is_empty());
}

#[test]
fn a_proposal_keeps_its_reason_apart_from_the_text() {
    let f = fixture();
    let mut server = recording(&f);

    propose(&mut server, json!({"text": "t", "reason": "because"}));
    propose(&mut server, json!({"text": "u"}));

    let found = candidates(&f);
    assert_eq!(found[0].0["reason"], "because");
    assert!(found[1].0["reason"].is_null());
}

#[test]
fn a_reason_over_the_bound_or_holding_a_secret_refuses_the_proposal_and_is_noted() {
    let f = fixture();
    let mut server = f.server().with_recall_writer(RecallWriter {
        writer: device(&f),
        redact: Some(Box::new(|t| {
            (t.replace("secret", "[R]"), vec!["rule".to_owned()], false)
        })),
    });

    let long = propose(
        &mut server,
        json!({"text": "t", "reason": "r".repeat(1_001)}),
    );
    let leaky = propose(&mut server, json!({"text": "t", "reason": "a secret"}));

    assert_eq!(
        said(&long),
        "pin_candidate_propose: the reason is over 1,000 characters"
    );
    assert_eq!(
        said(&leaky),
        "pin_candidate_propose: the text holds a secret"
    );
    assert_eq!(
        server.take_notes(),
        [
            Note::PinCandidateRefused("reason too long"),
            Note::PinCandidateRefused("reason holds a secret")
        ]
    );
    assert!(candidates(&f).is_empty());
}

#[test]
fn a_proposal_without_a_type_is_a_constraint() {
    let f = fixture();
    let mut server = recording(&f);

    propose(&mut server, json!({"text": "t"}));

    assert_eq!(candidates(&f)[0].0["pin_type"], "constraint");
}

#[test]
fn a_proposal_the_bounds_refuse_is_counted_and_never_recorded() {
    let f = fixture();
    let mut server = recording(&f);
    let refused = [
        (json!({}), "pin_candidate_propose wants a text", "no text"),
        (
            json!({"text": "t", "type": "note"}),
            "pin_candidate_propose: type is not a pin type",
            "not a pin type",
        ),
        (
            json!({"text": "a".repeat(1001)}),
            "pin_candidate_propose: the text is over 1,000 characters",
            "text too long",
        ),
        (
            json!({"text": "x </parinn-restore> y"}),
            "pin_candidate_propose: the text holds a restore block delimiter",
            "text holds a restore block delimiter",
        ),
    ];

    for (arguments, fixed, detail) in refused {
        let result = propose(&mut server, arguments);

        assert_eq!(result["isError"], true);
        assert_eq!(said(&result), fixed);
        assert_eq!(server.take_notes(), [Note::PinCandidateRefused(detail)]);
    }
    assert!(candidates(&f).is_empty());
}

#[test]
fn a_proposal_holding_a_secret_is_refused_not_stored_altered() {
    let f = fixture();
    let mut server = f.server().with_recall_writer(RecallWriter {
        writer: device(&f),
        redact: Some(Box::new(|t| {
            (t.replace("secret", "[R]"), vec!["rule".to_owned()], false)
        })),
    });
    let mut limited = f.server().with_recall_writer(RecallWriter {
        writer: device(&f),
        redact: Some(Box::new(|_| ("[limit]".to_owned(), Vec::new(), true))),
    });

    for server in [&mut server, &mut limited] {
        let result = propose(server, json!({"text": "the secret is 7"}));

        assert_eq!(
            said(&result),
            "pin_candidate_propose: the text holds a secret"
        );
        assert_eq!(
            server.take_notes(),
            [Note::PinCandidateRefused("text holds a secret")]
        );
    }
    assert!(candidates(&f).is_empty());
}

#[test]
fn a_server_that_cannot_record_or_redact_serves_no_proposal() {
    let f = fixture();
    let mut bare = f.server();
    let mut unredacted = f.server().with_recall_writer(RecallWriter {
        writer: device(&f),
        redact: None,
    });

    for server in [&mut bare, &mut unredacted] {
        let result = propose(server, json!({"text": "t"}));

        assert_eq!(said(&result), "this server records no pin candidates");
        assert_eq!(
            server.take_notes(),
            [Note::PinCandidateRefused("not served")]
        );
    }
}

#[test]
fn a_proposal_whose_event_cannot_be_appended_says_so_and_is_noted() {
    let f = fixture();
    let mut server = recording(&f);
    f.sql(
        "CREATE TRIGGER no_candidate BEFORE INSERT ON events WHEN NEW.kind = 'pin_candidate' \
         BEGIN SELECT RAISE(ABORT, 'no'); END",
    );

    let result = propose(&mut server, json!({"text": "t"}));

    assert_eq!(result["isError"], true);
    assert_eq!(said(&result), "the pin candidate could not be recorded");
    assert_eq!(server.take_notes(), [Note::PinCandidateNotRecorded]);
}

#[test]
fn no_tool_confirms_a_candidate_or_makes_a_pin() {
    let f = fixture();
    let mut server = recording(&f);
    let listed = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    );
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();

    assert!(names.contains(&"pin_candidate_propose"));
    assert!(
        !names
            .iter()
            .any(|n| n.contains("confirm") || n.ends_with("pin_add"))
    );
}
