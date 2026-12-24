use administration::act::acts;
use administration::home::Home;
use administration::node::Node;
use configuration::source::OsUser;
use record::id::Address;
use serde_json::Value;
use store::Store;

use crate::act::{CAPTURE_OFF, CAPTURE_OFF_KEYLESS, capture_off};
use crate::settings::tests::{UNREADABLE_ACTS, ctx_of};
use crate::tests::unread_acts::{lose_payloads, with_a_large_act};
use crate::tests::{DEV, Process, audited, recorded, store_sql};
use crate::{Context, EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

mod noted;

fn json(out: &str) -> Value {
    serde_json::from_str(out).unwrap()
}

/// A process whose node has ingested one run, which leaves every
/// residual risk open.
fn with_a_run() -> Process {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    p
}

/// Ingests another run, which audits the keys the settings layers
/// ignore.
fn ingest_again(p: &Process) {
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("b\n")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
}

/// The counters each refusal audited, in order.
fn refusals(p: &Process) -> Vec<(String, String)> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("principal_act_refused"))
        .map(|e| (e.operation, e.detail))
        .collect()
}

/// What `parinn capture` says to any verb but `on`.
const WANT_ON: &str = "parinn capture: want on; parinn uninstall turns capture off\n";

#[test]
fn each_verb_wants_its_subcommand_and_takes_only_json() {
    for (args, why) in [
        (
            &["configuration"][..],
            "parinn configuration: want accept\n",
        ),
        (
            &["configuration", "show"],
            "parinn configuration: want accept\n",
        ),
        (
            &["configuration", "accept", "--yes"],
            "parinn configuration accept: unknown flag \"--yes\"\n",
        ),
        (
            &["risk-acceptance"],
            "parinn risk-acceptance: want show, record or withdraw\n",
        ),
        (
            &["risk-acceptance", "grant"],
            "parinn risk-acceptance: want show, record or withdraw\n",
        ),
        (
            &["risk-acceptance", "record", "--all"],
            "parinn risk-acceptance record: unknown flag \"--all\"\n",
        ),
        (&["capture"], WANT_ON),
        (&["capture", "off"], WANT_ON),
        (&["capture", "pause"], WANT_ON),
        (
            &["capture", "on", "--yes"],
            "parinn capture on: unknown flag \"--yes\"\n",
        ),
    ] {
        assert_eq!(
            Process::new().invoke(args, &DEV),
            (EXIT_USAGE, String::new(), why.into()),
            "{args:?}"
        );
    }
}

#[test]
fn every_act_refuses_without_a_terminal_before_any_other_check_and_audits_it() {
    for args in [
        &["configuration", "accept"][..],
        &["risk-acceptance", "record"],
        &["risk-acceptance", "withdraw"],
        &["capture", "on"],
    ] {
        let mut p = Process::new();
        p.terminal = false;
        // A configuration that fails validation is not reached.
        p.configure("recal.max_k = 1\n");
        let (code, out, err) = p.invoke(args, &DEV);
        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{args:?}");
        assert!(
            err.contains("refused: a principal act needs a terminal"),
            "{err}"
        );
        assert_eq!(refusals(&p).len(), 1, "{args:?}");
        assert!(!p.parinn_home().join("store.db").exists());
    }
}

#[test]
fn configuration_accept_needs_a_configuration() {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.starts_with("parinn configuration accept: no configuration at "),
        "{err}"
    );
    assert!(err.ends_with("config.toml to accept\n"), "{err}");
}

#[test]
fn configuration_accept_exits_2_on_an_invalid_layer_naming_key_and_problem() {
    let p = Process::new();
    p.configure("recall.max_k = 500\n");
    let (code, out, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!((code, out.as_str()), (EXIT_USAGE, ""));
    assert!(
        err.ends_with("config.toml: key \"recall.max_k\": out of range: want 1 to 200\n"),
        "{err}"
    );
}

#[test]
fn configuration_accept_records_the_digest_and_settings_and_they_apply() {
    let p = Process::new();
    p.configure("node.deployment_mode = 'interactive'\nrecall.max_k = 10\n");
    let (_, before, _) = p.invoke(&["status"], &DEV);
    assert!(before.contains("deployment mode: automation\n"), "{before}");
    assert!(
        before.contains("awaiting acceptance (parinn configuration accept): node.deployment_mode"),
        "{before}"
    );

    let (code, out, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.starts_with("accepted the configuration with digest "),
        "{out}"
    );
    assert!(
        out.ends_with("; now applying: node.deployment_mode\n"),
        "{out}"
    );
    let acts = recorded(&p);
    let act = acts.last().unwrap();
    assert_eq!(act["act"], "configuration_accept");
    assert_eq!(act["class"], "widening");
    assert_eq!(
        act["settings"],
        serde_json::json!({"node.deployment_mode": "interactive", "recall.max_k": 10})
    );
    let (_, after, _) = p.invoke(&["status", "--json"], &DEV);
    let after = json(&after);
    assert_eq!(after["deployment_mode"], "interactive");
    assert_eq!(after["awaiting_acceptance"], serde_json::json!([]));

    let (code, out, _) = p.invoke(&["configuration", "accept", "--json"], &DEV);
    assert_eq!(code, EXIT_OK);
    assert_eq!(json(&out)["applying"], serde_json::json!([]));
    let (_, text, _) = p.invoke(&["configuration", "accept"], &DEV);
    assert!(!text.contains("now applying"), "{text}");
}

#[test]
fn configuration_accept_leaves_what_managed_policy_sets_to_managed_policy() {
    let p = Process::new();
    p.configure("node.deployment_mode = 'interactive'\nrecall.max_k = 10\n");
    p.manage("node.deployment_mode = 'automation'\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(refusals(&p).is_empty());
    let (_, after, _) = p.invoke(&["status", "--json"], &DEV);
    assert_eq!(json(&after)["deployment_mode"], "automation");
}

#[test]
fn a_widening_act_is_refused_while_managed_policy_requires_an_authenticator() {
    let p = Process::new();
    p.configure("recall.max_k = 10\n");
    p.manage("authenticator.required = true\n");
    for args in [
        &["configuration", "accept"][..],
        &["risk-acceptance", "record"],
    ] {
        let (code, _, err) = p.invoke(args, &DEV);
        if args[0] == "risk-acceptance" {
            // No run leaves a risk open, so nothing is to be accepted.
            assert_eq!(code, EXIT_OK, "{err}");
            continue;
        }
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains("an authenticator is required"), "{err}");
    }
    let q = with_a_run();
    q.manage("authenticator.required = true\n");
    let (code, _, err) = q.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("an authenticator is required"), "{err}");
    assert_eq!(
        refusals(&p),
        [(
            "configuration accept".to_owned(),
            "refused: an authenticator is required".to_owned()
        )]
    );
}

#[test]
fn a_widening_act_is_refused_while_the_principal_s_configuration_requires_an_authenticator() {
    let p = with_a_run();
    p.configure("authenticator.required = true\n");

    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("an authenticator is required"), "{err}");
    assert_eq!(
        refusals(&p),
        [(
            "risk-acceptance record".to_owned(),
            "refused: an authenticator is required".to_owned()
        )]
    );
}

#[test]
fn a_repository_can_neither_require_an_authenticator_nor_forbid_risk_acceptance() {
    let p = with_a_run();
    p.repository("authenticator.required = true\nrisk_acceptance.forbidden = true\n");
    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    p.configure("recall.max_k = 10\n");
    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    assert!(refusals(&p).is_empty());
    ingest_again(&p);
    let ignored: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("repository_configuration_key_ignored"))
        .map(|e| e.detail)
        .collect();
    assert!(
        ignored.contains(
            &"repository configuration attempted to loosen authenticator.required".to_owned()
        ),
        "{ignored:?}"
    );
}

#[test]
fn the_principal_s_configuration_cannot_forbid_risk_acceptance() {
    let p = with_a_run();
    p.configure("risk_acceptance.forbidden = true\n");

    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    ingest_again(&p);
    let ignored: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("configuration_key_ignored"))
        .map(|e| e.detail)
        .collect();
    assert!(
        ignored.contains(
            &"ignored configuration key only managed policy sets risk_acceptance.forbidden"
                .to_owned()
        ),
        "{ignored:?}"
    );
}

#[test]
fn a_widening_act_is_refused_while_managed_policy_is_invalid() {
    let mut p = Process::new();
    p.configure("recall.max_k = 10\n");
    p.manage("kernel.memory_mib = 64\n");
    // As another OS user's file, it passes; the running OS user owns
    // it, so it could have written it.
    p.os_user = OsUser::Known(u32::MAX);
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, EXIT_OK);
    let mine = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(p.dir.path()).unwrap());
    p.os_user = OsUser::Known(mine);
    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused: managed policy is invalid"), "{err}");
    let (_, status, _) = p.invoke(&["status"], &DEV);
    assert!(
        status.contains("managed policy refused: managed policy "),
        "{status}"
    );
}

#[test]
fn managed_policy_is_refused_where_the_os_has_no_modes_to_check() {
    let mut p = Process::new();
    p.configure("recall.max_k = 10\n");
    p.manage("kernel.memory_mib = 64\n");
    p.os_user = OsUser::Unchecked;

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused: managed policy is invalid"), "{err}");
    let (_, status, _) = p.invoke(&["status"], &DEV);
    assert!(
        status.contains("cannot be checked on this OS yet"),
        "{status}"
    );
}

#[test]
fn managed_policy_is_refused_while_the_running_os_user_is_unknown() {
    let mut p = Process::new();
    p.configure("recall.max_k = 10\n");
    p.manage("kernel.memory_mib = 64\n");
    p.os_user = OsUser::Unknown;

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused: managed policy is invalid"), "{err}");
    let (_, status, _) = p.invoke(&["status"], &DEV);
    assert!(
        status.contains("the running OS user cannot be learnt"),
        "{status}"
    );
}

/// Each recorded act's name and class, in order.
fn classes(p: &Process) -> Vec<String> {
    recorded(p)
        .iter()
        .map(|a| {
            format!(
                "{} {}",
                a["act"].as_str().unwrap(),
                a["class"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn a_widening_act_is_refused_while_a_run_leaves_risks_open_until_they_are_accepted() {
    let p = with_a_run();
    p.configure("recall.max_k = 10\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("these residual risks are open"), "{err}");
    for id in ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"] {
        assert!(err.contains(&format!("  {id}: the agent ")), "{id}: {err}");
    }
    assert!(
        err.contains("runs leaving them open, as no run records a sandbox state: "),
        "{err}"
    );
    assert_eq!(refusals(&p).len(), 1);

    let (code, out, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.starts_with("accepted these residual risks:\n  R1: "),
        "{out}"
    );
    assert!(out.ends_with("and that an unsandboxed agent can forge this risk acceptance itself\n"));
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, EXIT_OK);

    let (code, out, _) = p.invoke(&["risk-acceptance", "withdraw"], &DEV);
    assert_eq!(
        (code, out.as_str()),
        (EXIT_OK, "withdrew the risk acceptance\n")
    );
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, EXIT_FAILURE);
    assert_eq!(
        classes(&p),
        [
            "risk_acceptance_record widening",
            "configuration_accept widening",
            "risk_acceptance_withdraw cut",
        ]
    );
}

#[test]
fn risk_acceptance_record_is_refused_where_managed_policy_forbids_it() {
    let p = with_a_run();
    p.manage("risk_acceptance.forbidden = true\n");
    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("managed policy forbids risk acceptance"),
        "{err}"
    );
    assert_eq!(
        refusals(&p),
        [(
            "risk-acceptance record".to_owned(),
            "refused: managed policy forbids risk acceptance".to_owned()
        )]
    );
}

#[test]
fn risk_acceptance_record_with_no_open_risk_records_nothing() {
    let p = Process::new();
    assert_eq!(
        p.invoke(&["risk-acceptance", "record"], &DEV),
        (
            EXIT_OK,
            "no residual risk is open on this node: nothing to accept\n".into(),
            String::new()
        )
    );
    let (_, out, _) = p.invoke(&["risk-acceptance", "record", "--json"], &DEV);
    assert_eq!(json(&out), serde_json::json!({"accepted": [], "act": null}));
    assert!(recorded(&p).is_empty());
}

#[test]
fn risk_acceptance_withdraw_with_none_standing_records_nothing() {
    let p = Process::new();
    assert_eq!(
        p.invoke(&["risk-acceptance", "withdraw"], &DEV).1,
        "no risk acceptance stands: nothing to withdraw\n"
    );
    let (_, out, _) = p.invoke(&["risk-acceptance", "withdraw", "--json"], &DEV);
    assert_eq!(
        json(&out),
        serde_json::json!({"withdrawn": false, "act": null})
    );
}

#[test]
fn risk_acceptance_show_names_the_open_risks_the_runs_and_the_acceptance() {
    let fresh = Process::new();
    assert_eq!(
        fresh.invoke(&["risk-acceptance", "show"], &DEV),
        (
            EXIT_OK,
            "no residual risk is open on this node\nno risk acceptance stands\n".into(),
            String::new()
        )
    );
    let p = with_a_run();
    let (_, out, _) = p.invoke(&["risk-acceptance", "show"], &DEV);
    assert!(
        out.starts_with("residual risks open on this node:\n  R1: "),
        "{out}"
    );
    assert!(out.ends_with("no risk acceptance stands\n"), "{out}");
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let (_, out, _) = p.invoke(&["risk-acceptance", "show", "--json"], &DEV);
    let v = json(&out);
    assert_eq!(v["open"].as_array().unwrap().len(), 8);
    assert_eq!(v["runs"].as_array().unwrap().len(), 1);
    assert_eq!(v["accepted"].as_array().unwrap().len(), 8);
    let (_, out, _) = p.invoke(&["risk-acceptance", "show"], &DEV);
    assert!(
        out.ends_with("the standing risk acceptance names R1, R2, R3, R4, R5, R6, R7, R8\n"),
        "{out}"
    );
    let (_, out, _) = p.invoke(&["risk-acceptance", "record", "--json"], &DEV);
    assert_eq!(json(&out)["accepted"].as_array().unwrap().len(), 8);
    let (_, out, _) = p.invoke(&["risk-acceptance", "withdraw", "--json"], &DEV);
    assert_eq!(json(&out)["withdrawn"], true);
}

#[test]
fn risk_acceptance_show_runs_without_a_terminal() {
    let mut p = with_a_run();
    p.terminal = false;
    assert_eq!(p.invoke(&["risk-acceptance", "show"], &DEV).0, EXIT_OK);
}

#[test]
fn a_verb_reports_a_home_it_cannot_open() {
    let p = Process::new();
    std::fs::create_dir_all(p.parinn_home()).unwrap();
    crate::tests::set_mode(&p.parinn_home(), 0o750);
    for args in [
        &["configuration", "accept"][..],
        &["risk-acceptance", "record"],
        &["risk-acceptance", "withdraw"],
        &["risk-acceptance", "show"],
        &["counter", "ack"],
        &["capture", "on"],
    ] {
        let (code, out, err) = p.invoke(args, &DEV);
        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{args:?}");
        assert!(err.contains("mode 0750 lets other OS users in"), "{err}");
    }
}

/// Makes the store refuse every principal act whose content holds
/// `holding`, as a store that fails mid-act would.
fn refuse_acts(p: &Process, holding: &str) {
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(&format!(
        "CREATE TRIGGER refuse BEFORE INSERT ON events \
         WHEN NEW.kind = 'principal_act' AND NEW.content LIKE '%{holding}%' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;"
    ))
    .unwrap();
}

#[test]
fn a_store_that_takes_no_act_fails_the_verb() {
    let p = with_a_run();
    refuse_acts(&p, "counter_ack");
    let (code, _, err) = p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused by the test"), "{err}");

    let q = with_a_run();
    assert_eq!(q.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    refuse_acts(&q, "withdraw");
    let (code, _, err) = q.invoke(&["risk-acceptance", "withdraw"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused by the test"), "{err}");

    let r = with_capture_off();
    refuse_acts(&r, "capture_on");
    let (code, out, err) = r.invoke(&["capture", "on"], &DEV);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("refused by the test"), "{err}");
    let noted: Vec<_> = noted::notes(&r).into_iter().map(|(op, _)| op).collect();
    assert_eq!(
        noted,
        ["uninstall"],
        "the log notes no act the record lacks"
    );
}

#[test]
fn a_run_seat_whose_certificate_does_not_read_fails_risk_acceptance() {
    let p = with_a_run();
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute(
        "UPDATE seats SET certificate = '{}' WHERE certificate NOT LIKE '%\"device\"%'",
        [],
    )
    .unwrap();
    drop(conn);
    for args in [
        &["risk-acceptance", "record"][..],
        &["risk-acceptance", "show"],
    ] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(
            err.starts_with(&format!("parinn {} {}: ", args[0], args[1])),
            "{err}"
        );
    }
    p.configure("recall.max_k = 10\n");
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, EXIT_FAILURE);
}

#[test]
fn cut_and_neutral_acts_need_no_open_residual_risks() {
    let p = with_a_run();
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute(
        "UPDATE seats SET certificate = '{}' WHERE certificate NOT LIKE '%\"device\"%'",
        [],
    )
    .unwrap();
    drop(conn);
    for args in [&["counter", "ack"][..], &["risk-acceptance", "withdraw"]] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_OK, "{args:?}: {err}");
    }
}

/// A process whose node turned capture off, as `parinn uninstall` does.
fn with_capture_off() -> Process {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["uninstall"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    p
}

#[test]
fn capture_on_turns_capture_on_again_by_a_cut_act() {
    let p = with_capture_off();

    assert_eq!(
        p.invoke(&["capture", "on"], &DEV),
        (
            EXIT_OK,
            "capture is on: ingest resumes each transcript where it stopped, \
             and reads what was written meanwhile; parinn ingest --all reads \
             those of harness sessions that started or ended meanwhile\n"
                .into(),
            String::new()
        )
    );
    assert_eq!(classes(&p), ["capture_off widening", "capture_on cut"]);
}

/// REC-09: the way back reads only the acts that turn capture off and on,
/// so a large one whose content is lost does not keep capture off.
#[test]
fn capture_on_turns_capture_on_where_the_content_of_a_large_act_is_lost() {
    let p = with_a_large_act();
    assert_eq!(p.invoke(&["uninstall"], &DEV).0, EXIT_OK);
    lose_payloads(&p);

    let (code, _, err) = p.invoke(&["capture", "on"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let (_, again, _) = p.invoke(&["capture", "on"], &DEV);
    assert_eq!(again, "capture is on already\n");
}

#[test]
fn capture_on_as_json_names_the_act_it_recorded() {
    let p = with_capture_off();

    let (code, out, err) = p.invoke(&["capture", "on", "--json"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let act = acts(&store, &Node::find(&home, &store).unwrap())
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(act.name, "capture_on");
    assert_eq!(
        json(&out),
        serde_json::json!({
            "act": Address::new(act.writer, act.seq).to_string(),
            "capture": "on",
        })
    );
}

#[test]
fn capture_on_while_capture_is_on_records_nothing_and_says_so() {
    let p = Process::new();

    assert_eq!(
        p.invoke(&["capture", "on"], &DEV),
        (EXIT_OK, "capture is on already\n".into(), String::new())
    );
    let (_, out, _) = p.invoke(&["capture", "on", "--json"], &DEV);
    assert_eq!(
        json(&out),
        serde_json::json!({"act": null, "capture": "on"})
    );
    assert!(recorded(&p).is_empty());
}

/// A cut act needs only the terminal (OWN-12): a run that leaves every
/// residual risk open refuses what is widening, and never the way back.
#[test]
fn capture_on_is_permitted_while_a_run_leaves_risks_open() {
    let p = with_capture_off();
    ingest_again(&p);
    assert_eq!(p.invoke(&["uninstall"], &DEV).0, EXIT_FAILURE);

    let (code, _, err) = p.invoke(&["capture", "on"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(classes(&p), ["capture_off widening", "capture_on cut"]);
}

/// `parinn status` says that capture is off and names the way back, until
/// `parinn capture on` (ADM-02).
#[test]
fn status_says_whether_capture_is_on_and_which_command_turns_it_on() {
    let p = with_capture_off();
    let capture = || json(&p.invoke(&["status", "--json"], &DEV).1)["capture"].clone();

    let (_, off, _) = p.invoke(&["status"], &DEV);
    assert!(
        off.contains(
            "\ncapture: off, so this node's hook handlers and MCP servers record none of its \
             runs' events (parinn capture on turns it on)\n"
        ),
        "{off}"
    );
    assert_eq!(capture(), "off");

    p.invoke(&["capture", "on"], &DEV);
    let (_, on, _) = p.invoke(&["status"], &DEV);
    assert!(on.contains("\ncapture: on\n"), "{on}");
    assert_eq!(capture(), "on");
}

/// ADM-02: what keeps status from showing the rest, as the device key
/// `parinn uninstall` removed or a configuration that fails validation,
/// does not keep it from saying that capture is off.
#[test]
fn a_status_that_fails_still_says_that_capture_is_off() {
    let keyless = Process::new();
    let remove = ["uninstall", "--remove", "device-key"];
    assert_eq!(keyless.invoke(&remove, &DEV).0, EXIT_OK);
    let misconfigured = with_capture_off();
    misconfigured.configure("recal.max_k = 10\n");

    let gone = "its device key is gone, so parinn capture on cannot turn it on";
    let way_back = "parinn capture on turns it on";
    for (p, code, how) in [
        (&keyless, EXIT_FAILURE, gone),
        (&misconfigured, EXIT_USAGE, way_back),
    ] {
        for args in [&["status"][..], &["status", "--json"]] {
            let (failed, out, err) = p.invoke(args, &DEV);

            assert_eq!((failed, out.as_str()), (code, ""), "{args:?}: {err}");
            let said: Vec<&str> = err.lines().collect();
            let [why, off] = said[..] else {
                panic!("why it failed, then that capture is off: {err}");
            };
            assert!(why.starts_with("parinn status: "), "{why}");
            assert_eq!(
                off,
                format!(
                    "parinn status: capture: off, so this node's hook handlers and MCP servers \
                     record none of its runs' events ({how})"
                )
            );
        }
    }
}

/// ADM-02: only a device key that is gone keeps `parinn capture on` from
/// working for good, never one that does not read now, nor a home that does
/// not open.
#[test]
fn capture_off_names_the_way_back_unless_the_device_key_is_gone() {
    let p = with_capture_off();
    let key = p.parinn_home().join("keys/device.key");
    let said = || capture_off(&ctx_of(&p));
    assert_eq!(said(), CAPTURE_OFF);

    std::fs::write(&key, "no key").unwrap();
    assert_eq!(said(), CAPTURE_OFF, "it does not read");

    std::fs::remove_file(&key).unwrap();
    assert_eq!(said(), CAPTURE_OFF_KEYLESS);

    let no_home = Context {
        parinn_home: None,
        home: None,
        ..ctx_of(&p)
    };
    assert_eq!(capture_off(&no_home), CAPTURE_OFF, "no home");
}

/// I6: a status that fails and cannot read whether capture is on either
/// says so and counts it.
#[test]
fn a_status_that_fails_says_and_counts_that_whether_capture_is_on_does_not_read() {
    let p = with_capture_off();
    store_sql(
        &p,
        "UPDATE events SET content = CAST(x'ff' AS TEXT) WHERE kind = 'principal_act'",
    );

    let (code, out, err) = p.invoke(&["status"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    let said: Vec<&str> = err.lines().collect();
    let [_, unread] = said[..] else {
        panic!("why it failed, then that capture does not read: {err}");
    };
    let start = "parinn status: whether capture is on could not be read: ";
    assert!(unread.starts_with(start), "{unread}");
    let audited = audited(&p);
    let counted = audited
        .iter()
        .filter(|e| e.counter.as_deref() == Some("capture_unread"));
    assert_eq!(counted.count(), 1);
}

/// I6: whether capture is on does not read, so nothing tells whether an act
/// is needed: `parinn capture on` says why and records none.
#[test]
fn capture_on_fails_and_records_nothing_where_the_acts_do_not_read() {
    let p = Process::new();
    assert_eq!(p.invoke(&["uninstall"], &DEV).0, EXIT_OK);
    store_sql(&p, UNREADABLE_ACTS[2]);
    let events = || -> i64 {
        let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    };
    let before = events();

    let (code, out, err) = p.invoke(&["capture", "on"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("invalid utf-8"), "{err}");
    assert_eq!(events(), before);
}

/// ADM-02: without the device key no act is recorded, so `parinn capture
/// on` fails and capture stays off.
#[test]
fn capture_on_fails_and_changes_nothing_once_the_device_key_is_gone() {
    let p = Process::new();
    let remove = ["uninstall", "--remove", "device-key"];
    assert_eq!(p.invoke(&remove, &DEV).0, EXIT_OK);
    let events = || -> i64 {
        let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    };
    let before = events();

    let (code, out, err) = p.invoke(&["capture", "on"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("device key"), "{err}");
    assert_eq!(events(), before);
    assert!(!p.parinn_home().join("keys/device.key").exists());
    let (_, _, status) = p.invoke(&["status"], &DEV);
    assert!(status.contains("capture: off, "), "{status}");
}

#[test]
fn a_status_that_fails_while_capture_is_on_says_nothing_of_it() {
    let p = with_a_run();
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();

    let (code, _, err) = p.invoke(&["status"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(!err.contains("capture"), "{err}");
}

#[test]
fn a_widening_act_is_refused_and_counted_when_the_open_risks_cannot_be_read() {
    let p = with_a_run();
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    let run = "UPDATE seats SET certificate = '{}' WHERE certificate NOT LIKE '%\"device\"%'";
    conn.execute(run, []).unwrap();
    drop(conn);

    let (code, _, err) = p.invoke(&["pin", "add", "text"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(err.lines().count(), 1, "{err}");
    let detail = "refused: the open residual risks could not be read";
    let refused = ("pin add".to_owned(), detail.to_owned());
    assert_eq!(refusals(&p), [refused]);
}

/// OWN-22, I6: an act asked for again is decided by the acts of now, or
/// refused.
#[test]
fn a_widening_act_is_refused_and_counted_when_the_acts_cannot_be_read_again() {
    let p = with_a_run();
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let act = super::Act::BackupRestore { ranges: Vec::new() };

    let (code, err) = p.with_context(&DEV, |ctx| {
        let (mut taking, mut err) = (super::Taking::open(ctx).unwrap(), Vec::new());
        assert_eq!(taking.permit_again(ctx, "test", &act, &mut err), Ok(()));
        let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
        conn.execute(
            "UPDATE events SET content = '{' WHERE content LIKE '%risk%'",
            [],
        )
        .unwrap();
        let again = taking.permit_again(ctx, "test", &act, &mut err);
        (again, String::from_utf8(err).unwrap())
    });

    assert_eq!(code, Err(EXIT_FAILURE));
    assert_eq!(err.lines().count(), 1, "{err}");
    let detail = "refused: the recorded principal acts could not be read";
    let refused = ("test".to_owned(), detail.to_owned());
    assert_eq!(refusals(&p), [refused]);
}

#[test]
fn a_refusal_the_audit_log_cannot_take_is_still_reported() {
    let mut p = Process::new();
    p.terminal = false;
    let blocked = p.parinn_home().join("audit/audit-000001.jsonl");
    std::fs::create_dir_all(&blocked).unwrap();
    for dir in [p.parinn_home(), p.parinn_home().join("audit"), blocked] {
        crate::tests::set_mode(&dir, 0o700);
    }
    let (code, _, err) = p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("parinn counter ack: audit the refusal: "),
        "{err}"
    );
    assert!(err.contains("needs a terminal"), "{err}");
}
