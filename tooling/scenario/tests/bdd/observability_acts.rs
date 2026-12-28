//! The steps of `@OPS-07`: the audit log notes each principal act a verb
//! takes on the node, and a verb whose act it takes no entry for fails
//! naming the act, which stands and which `parinn doctor` names. Each verb runs in the built core,
//! confined, at a terminal (OWN-12).

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use ::record::event::EventKind;
use administration::node::Node;
use audit::entry::{Entry, PRINCIPAL_ACT};
use audit::log::Log;
use cucumber::{given, then, when};
use serde_json::Value;

use crate::World;
use crate::erasure::accept_risks;
use crate::live::store;
use crate::record::{home, last_run, run_core, run_core_at_terminal};

/// The text a pin or a reason carries, and part of the name of the path
/// `parinn ingest --path` names: act content no audit entry holds.
const CONTENT: &str = "content-of-the-act";

/// What the steps keep: how many transcripts they made, and the acts in
/// the record and the audit log's notes of acts before the last verb ran.
#[derive(Debug, Default)]
struct Acts {
    transcripts: usize,
    noted: usize,
    before: Vec<String>,
}

#[given(regex = r"^a node on which every principal act a verb takes is permitted$")]
fn acts_permitted(w: &mut World) -> Result<(), String> {
    crate::administration::agent_runs(w)?;
    accept_risks(w)
}

/// The addresses of the principal acts this node's device seat recorded.
fn recorded(w: &World) -> Result<Vec<String>, String> {
    let store = store(w)?;
    let node = Node::find(&home(w)?, &store).map_err(|e| e.to_string())?;
    let log = store.log(node.device_writer()).map_err(|e| e.to_string())?;

    Ok(log
        .iter()
        .filter(|e| e.link.header.kind == EventKind::PrincipalAct)
        .map(|e| e.link.header.address.to_string())
        .collect())
}

/// The address of a pin added for a verb that changes one. Its act stands
/// while the audit log takes no entry too.
fn pin(w: &mut World) -> Result<String, String> {
    run_core_at_terminal(w, &["pin", "add", "Run the tests"])?;

    recorded(w)?.pop().ok_or_else(|| "no pin was added".into())
}

/// The arguments `verb` takes its act with, once what the act needs is
/// there.
fn arguments(w: &mut World, verb: &str) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = verb.split(' ').skip(1).map(str::to_owned).collect();
    match verb {
        "parinn configuration accept" => {
            crate::administration::configure(w, "node.deployment_mode = 'interactive'\n")?;
        }
        // Only a standing risk acceptance is withdrawn. While the audit log
        // takes no entry the verb fails, but its act stands.
        "parinn risk-acceptance withdraw" => {
            run_core_at_terminal(w, &["risk-acceptance", "record"])?;
        }
        // Capture is turned on only once it is off; an uninstall whose act
        // the audit log takes no entry for fails, but its act stands.
        "parinn capture on" => run_core_at_terminal(w, &["uninstall"])?,
        "parinn ingest --path" => {
            let acts = w.section::<Acts>();
            acts.transcripts += 1;
            let name = format!("{CONTENT}-{}.jsonl", acts.transcripts);
            let path = w.home.join(name);
            fs::write(&path, "{\"type\":\"user\"}\n").map_err(|e| e.to_string())?;
            args.push(path.display().to_string());
        }
        "parinn pin add" => args.push(CONTENT.to_owned()),
        "parinn pin edit" => args.extend([pin(w)?, CONTENT.to_owned()]),
        "parinn pin unpin" => args.push(pin(w)?),
        "parinn quarantine add" => {
            args.extend(["--run", "r-1", "--reason", CONTENT].map(str::to_owned));
        }
        "parinn quarantine release" => {
            run_core_at_terminal(w, &["quarantine", "add", "--run", "r-1"])?;
            args.extend(["--run", "r-1"].map(str::to_owned));
        }
        "parinn repository bind" => {
            let clone = w.home.join("work").join(CONTENT);
            if !clone.exists() {
                crate::lane::make(w, &clone, true)?;
            }
            args.push(clone.display().to_string());
        }
        _ => {}
    }

    Ok(args)
}

/// The acts `parinn doctor --json` says are owed their audit entry, and
/// whether it exited 1.
fn owed(w: &mut World) -> Result<(Vec<String>, bool), String> {
    run_core(w, &["doctor", "--json"], None)?;
    let out = last_run(w)?;
    let shown: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let acts = shown["acts_owed_audit_entry"]
        .as_array()
        .ok_or("doctor shows no list of acts owed their audit entry")?
        .iter()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();

    Ok((acts, out.status.code() == Some(1)))
}

#[then(regex = r#"^"parinn doctor" names no act owed its audit entry$"#)]
fn doctor_names_no_act(w: &mut World) -> Result<(), String> {
    match owed(w)?.0 {
        acts if acts.is_empty() => Ok(()),
        acts => Err(format!("doctor names {}", acts.join(", "))),
    }
}

#[then(regex = r#"^"parinn doctor" exits 1 and names that act as owed its audit entry$"#)]
fn doctor_names_the_act(w: &mut World) -> Result<(), String> {
    let act = act_taken(w)?;
    match owed(w)? {
        (acts, true) if acts.contains(&act) => Ok(()),
        (acts, failed) => Err(format!(
            "doctor names {acts:?}, not {act}, or did not exit 1 ({failed})"
        )),
    }
}

#[when(regex = r#"^the audit log takes entries again and the person runs "parinn rebuild"$"#)]
fn rebuilt_with_the_log_mended(w: &mut World) -> Result<(), String> {
    fs::remove_dir(home(w)?.audit().join("lock")).map_err(|e| e.to_string())?;
    run_core(w, &["rebuild"], None)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }

    Err(format!("parinn rebuild exited {}", out.status))
}

/// The state a kill leaves between the audit log taking the entry and the
/// store striking it off, then the next command that settles it.
#[when(
    regex = r#"^the store still holds that act's entry as owed, as after a kill before it was struck off, and the person runs "parinn ingest"$"#
)]
fn ingested_after_a_kill_before_the_strike_off(w: &mut World) -> Result<(), String> {
    let act = act_taken(w)?;
    let held = notes(w)?
        .into_iter()
        .find(|e| e.act.is_some_and(|a| a.to_string() == act));
    let entry = held.ok_or("the audit log holds no entry of the act")?;
    rusqlite::Connection::open(home(w)?.store())
        .and_then(|store| {
            store.execute(
                "INSERT INTO audit_outbox (act, operation, detail, copy) VALUES (?1, ?2, ?3, 0)",
                [&act, &entry.operation, &entry.detail],
            )
        })
        .map_err(|e| e.to_string())?;
    match owed(w)? {
        (acts, true) if acts == [act.clone()] => {}
        (acts, _) => return Err(format!("doctor names {acts:?}, not {act}")),
    }
    run_core(w, &["ingest", "--all"], None)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }

    Err(format!("parinn ingest exited {}", out.status))
}

#[then(regex = r"^the audit log holds one entry of that act$")]
fn one_entry_of_the_act(w: &mut World) -> Result<(), String> {
    let act = act_taken(w)?;
    let of_act = |e: &&Entry| e.act.is_some_and(|a| a.to_string() == act);
    match notes(w)?.iter().filter(of_act).count() {
        1 => Ok(()),
        n => Err(format!("the audit log holds {n} entries of the act {act}")),
    }
}

/// Takes the act of `verb`, keeping the acts recorded before it.
fn take(w: &mut World, verb: &str) -> Result<(), String> {
    let args = arguments(w, verb)?;
    let before = recorded(w)?;
    let noted = notes(w).map_or(0, |n| n.len());
    let acts = w.section::<Acts>();
    (acts.before, acts.noted) = (before, noted);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    run_core_at_terminal(w, &args)
}

/// The address of the one act the last verb recorded.
fn act_taken(w: &mut World) -> Result<String, String> {
    let now = recorded(w)?;
    let before = &w.section::<Acts>().before;
    let mut new = now.into_iter().filter(|a| !before.contains(a));

    match (new.next(), new.next()) {
        (Some(act), None) => Ok(act),
        (first, _) => Err(format!(
            "the verb recorded {} principal act, not one",
            if first.is_some() {
                "more than one"
            } else {
                "no"
            }
        )),
    }
}

#[when(regex = r#"^the person takes the principal act of "([^"]+)" at a terminal$"#)]
fn takes_the_act(w: &mut World, verb: String) -> Result<(), String> {
    take(w, &verb)?;
    act_taken(w)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }

    Err(format!(
        "{verb} exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout).trim()
    ))
}

/// The audit log's entries of principal acts.
fn notes(w: &World) -> Result<Vec<Entry>, String> {
    let entries = Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;

    Ok(entries
        .into_iter()
        .filter(|e| e.kind == PRINCIPAL_ACT)
        .collect())
}

/// The one entry of a principal act the last verb added to the audit log.
fn new_note(w: &mut World) -> Result<Entry, String> {
    let before = w.section::<Acts>().noted;
    let mut new = notes(w)?.split_off(before);

    match (new.pop(), new.len()) {
        (Some(note), 0) => Ok(note),
        (_, more) => Err(format!("the verb added {more} more or no entry, not one")),
    }
}

#[then(
    regex = r#"^the audit log holds one new entry of a principal act, which names the operation "([^"]+)" and says "([^"]+)"$"#
)]
fn new_note_names(w: &mut World, operation: String, did: String) -> Result<(), String> {
    let note = new_note(w)?;
    if (note.operation.as_str(), note.detail.as_str()) == (operation.as_str(), did.as_str()) {
        return Ok(());
    }

    Err(format!(
        "the new entry of a principal act names {:?} and {:?}",
        note.operation, note.detail
    ))
}

#[then(
    regex = r"^that entry names the act's address, holds none of the act's content and feeds no counter$"
)]
fn note_holds_no_content(w: &mut World) -> Result<(), String> {
    let note = new_note(w)?;
    let act = act_taken(w)?;
    if note.act.map(|a| a.to_string()).as_ref() != Some(&act) {
        return Err(format!("the entry names {:?}, not the act {act}", note.act));
    }
    let line = note.line().map_err(|e| e.to_string())?;
    if note.counter.is_none() && !line.contains(CONTENT) && !line.contains("deployment_mode") {
        return Ok(());
    }

    Err(format!("the entry holds content or a counter: {line}"))
}

#[when(
    regex = r#"^the audit log takes no entry and the person takes the principal act of "([^"]+)" at a terminal$"#
)]
fn takes_the_act_unaudited(w: &mut World, verb: String) -> Result<(), String> {
    // A directory where the log's lock was: the log can be read, as an
    // acknowledgement needs, but takes no entry.
    let lock = home(w)?.audit().join("lock");
    fs::remove_file(&lock).map_err(|e| e.to_string())?;
    fs::create_dir(&lock).map_err(|e| e.to_string())?;
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;

    take(w, &verb)
}

#[then(
    regex = r"^the act stands in the record without an audit entry, and the verb fails naming its address$"
)]
fn fails_naming_the_act(w: &mut World) -> Result<(), String> {
    let act = act_taken(w)?;
    if notes(w)?.len() != w.section::<Acts>().noted {
        return Err("the audit log took an entry of the act".to_owned());
    }
    let out = last_run(w)?;
    let said = String::from_utf8_lossy(&out.stdout);
    let named = format!("the act is recorded at {act}, but the audit log took no note of it");
    if !out.status.success() && said.contains(&named) {
        return Ok(());
    }

    Err(format!(
        "the verb exited {} and did not say {named:?}: {}",
        out.status,
        said.trim()
    ))
}
