//! The steps of SRS §5.3, pins (PIN). `@PIN-01` runs the rows M2's first
//! phase reaches: a principal's `parinn pin add` at a terminal makes a
//! qualifying pin, and a repository's `.parinn.toml` makes none. Its
//! other rows wait for the configuration pins (ADM-04) and the MCP
//! tool `pin_candidate_propose` (PIN-02). `@PIN-02` runs whole: an
//! agent's proposal is a pin candidate, never a pin. `@PIN-06` runs
//! whole too, its intent set by `parinn intent set`.

use std::fs;

use ::record::id::Address;
use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::World;
use crate::record::{home, last_run, run_core, run_core_at_terminal};
use crate::record_search::{call_tool, last_reply};
use crate::restore::last_block;

/// The store, node and principal acts of this scenario's home.
fn recorded_acts(
    w: &World,
) -> Result<
    (
        store::Store,
        administration::node::Node,
        Vec<administration::act::Recorded>,
    ),
    String,
> {
    let home = home(w)?;
    let store = store::Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = administration::node::Node::find(&home, &store).map_err(|e| e.to_string())?;
    let acts = administration::act::acts(&store, &node).map_err(|e| e.to_string())?;

    Ok((store, node, acts))
}

/// The pins this scenario's home records.
fn pins(w: &World) -> Result<Vec<administration::pin::Pin>, String> {
    recorded_acts(w).map(|(_, _, acts)| administration::pin::pins(&acts))
}

/// How many of the pins this scenario's home records qualify, as the
/// build of a restore block asks it.
fn qualifying(w: &World) -> Result<usize, String> {
    let (store, node, acts) = recorded_acts(w)?;

    administration::pin::qualifying(&store, &node, &acts)
        .map(|pins| pins.len())
        .map_err(|e| e.to_string())
}

#[when(regex = r#"^the person runs "parinn pin add" with the text "([^"]*)"$"#)]
fn person_adds_a_pin(w: &mut World, text: String) -> Result<(), String> {
    run_core_at_terminal(w, &["pin", "add", &text])?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "parinn pin add exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

/// Sets the intent of the principal's personal room, the one room a node
/// has from its start, and returns the room's id.
fn set_intent(w: &mut World, text: &str) -> Result<String, String> {
    // Start the node, so its personal room is there to name.
    run_core_at_terminal(w, &["pin", "list"])?;
    let (_, node, _) = recorded_acts(w)?;
    let room = node.personal_room().to_string();
    succeeds(w, &["intent", "set", &room, text])?;

    Ok(room)
}

#[when(regex = r#"^the person runs "parinn intent set" with the text "([^"]*)"$"#)]
fn person_sets_an_intent(w: &mut World, text: String) -> Result<(), String> {
    set_intent(w, &text).map(drop)
}

#[when(regex = r#"^the repository's "\.parinn\.toml" declares a pin with the text "([^"]*)"$"#)]
fn repository_declares_a_pin(w: &mut World, text: String) -> Result<(), String> {
    let git = w.home.join(".git");
    fs::create_dir_all(&git).map_err(|e| format!("{}: {e}", git.display()))?;
    let path = w.home.join(".parinn.toml");
    fs::write(&path, format!("[[pin]]\ntext = {text:?}\n"))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    // Start the node, so the record is there to read.
    run_core_at_terminal(w, &["pin", "list"])
}

#[when(
    regex = r#"^the person's configuration declares a pin and a widening principal act recorded its digest with the text "([^"]*)"$"#
)]
fn configuration_declares_an_accepted_pin(w: &mut World, text: String) -> Result<(), String> {
    let toml = format!("[configuration_pin.no-main]\ntext = {text:?}\ntype = \"constraint\"\n");
    crate::administration::configure(w, &toml)?;
    run_core_at_terminal(w, &["configuration", "accept"])?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "parinn configuration accept exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

#[then(regex = r"^the qualifying pin count is (\d+)$")]
fn qualifying_pin_count(w: &mut World, want: usize) -> Result<(), String> {
    let got = qualifying(w)?;
    if got == want {
        return Ok(());
    }
    Err(format!("{got} qualifying pins, wanting {want}"))
}

/// The pin candidates the device seat recorded: each event's address,
/// provenance class and content.
fn stored_candidates(w: &World) -> Result<Vec<(String, String, Value)>, String> {
    let home = home(w)?;
    let store = store::Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = administration::node::Node::find(&home, &store).map_err(|e| e.to_string())?;
    let log = store.log(node.device_writer()).map_err(|e| e.to_string())?;

    Ok(log
        .into_iter()
        .filter(|s| s.link.header.kind == ::record::event::EventKind::PinCandidate)
        .filter_map(|s| {
            let header = &s.link.header;
            Some((
                header.address.to_string(),
                header.provenance.name(),
                s.content?,
            ))
        })
        .collect())
}

fn propose(w: &mut World, arguments: Value) -> Result<(), String> {
    call_tool(w, "pin_candidate_propose", arguments).map(drop)
}

#[when(
    regex = r#"^the agent calls the MCP tool "pin_candidate_propose" with text "([^"]*)" and type "([^"]*)"$"#
)]
fn agent_proposes(w: &mut World, text: String, pin_type: String) -> Result<(), String> {
    propose(w, json!({"text": text, "type": pin_type}))
}

#[when(
    regex = r#"^a harness skill calls the MCP tool "pin_candidate_propose" with the text "([^"]*)"$"#
)]
fn skill_proposes(w: &mut World, text: String) -> Result<(), String> {
    propose(w, json!({"text": text}))
}

#[then(
    regex = r"^what the tool returns gives a pin candidate id and states that only the agent's principal can confirm it$"
)]
fn tool_returns_an_id(w: &mut World) -> Result<(), String> {
    let reply = last_reply(w)?;
    let id = reply
        .text
        .strip_prefix("Pin candidate ")
        .and_then(|rest| rest.split(' ').next())
        .ok_or_else(|| format!("no candidate id in {:?}", reply.text))?;
    let stored = stored_candidates(w)?;
    if reply.is_error || !stored.iter().any(|(address, ..)| address == id) {
        return Err(format!("{:?} names no stored candidate", reply.text));
    }
    if !reply.text.contains("Only your principal can confirm it") {
        return Err(format!("{:?} does not say who confirms", reply.text));
    }

    Ok(())
}

#[then(
    regex = r#"^the pin candidate is stored as proposed pin text, not a pin, with provenance "assistant" and no pin author$"#
)]
fn candidate_is_proposed_text(w: &mut World) -> Result<(), String> {
    let stored = stored_candidates(w)?;
    let [(_, provenance, content)] = stored.as_slice() else {
        return Err(format!("{} candidates stored, wanting one", stored.len()));
    };
    if provenance != "assistant" || content.get("author").is_some() || content["text"].is_null() {
        return Err(format!("stored as {provenance} {content}"));
    }

    Ok(())
}

#[then(regex = r"^no MCP tool confirms a pin candidate or makes any pin restore$")]
fn no_tool_confirms(w: &mut World) -> Result<(), String> {
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    run_core(w, &["mcp"], Some(input.as_bytes()))?;
    let out = String::from_utf8_lossy(&last_run(w)?.stdout).into_owned();
    let listed: Value = out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|r| r["id"] == 2)
        .ok_or("tools/list answered nothing")?;
    let tools = listed["result"]["tools"].as_array().ok_or("no tools")?;
    let offending: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .filter(|n| n.contains("confirm") || n.contains("pin_add") || n.contains("restore"))
        .collect();
    if !offending.is_empty() {
        return Err(format!("tools that confirm or restore: {offending:?}"));
    }
    if qualifying(w)? != 0 {
        return Err("a pin restores".to_owned());
    }

    Ok(())
}

#[then(
    regex = r#"^"parinn pin list" lists the pin candidate with provenance "assistant", marked untrusted$"#
)]
fn pin_list_shows_the_candidate(w: &mut World) -> Result<(), String> {
    run_core_at_terminal(w, &["pin", "list"])?;
    let out = last_run(w)?;
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success()
        && shown.contains("candidate ")
        && shown.contains(" assistant untrusted: ")
    {
        return Ok(());
    }
    Err(format!("parinn pin list exited {}: {shown}", out.status))
}

/// The pin `@PIN-04` edits: the address its creating event has, which
/// the scenario calls A1·10, and the text it was added with.
#[derive(Default)]
struct Edited {
    address: String,
    first: String,
}

/// Adds `text` as a pin of type `constraint` and returns the pin's
/// address.
pub(crate) fn pinned(w: &mut World, text: &str) -> Result<String, String> {
    let shown = succeeds(w, &["pin", "add", text])?;

    shown
        .trim()
        .strip_prefix("pinned at ")
        .map(str::to_owned)
        .ok_or_else(|| format!("no address in {shown:?}"))
}

/// Edits the pin at `address` to `text` and returns the address of its new
/// version's act.
pub(crate) fn edit_pin(w: &mut World, address: &str, text: &str) -> Result<String, String> {
    succeeds(w, &["pin", "edit", address, text])?;
    let (pin, _) = Address::parse(address).map_err(|e| e.to_string())?;
    pins(w)?
        .iter()
        .find(|p| Address::new(p.writer, p.seq) == pin)
        .map(|p| Address::new(p.writer, p.current).to_string())
        .ok_or_else(|| format!("the pin list holds no pin at {address}"))
}

/// Runs `parinn` with `args` at a terminal, fails unless it exits 0, and
/// returns what the terminal shows.
pub(crate) fn succeeds(w: &mut World, args: &[&str]) -> Result<String, String> {
    run_core_at_terminal(w, args)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(format!(
        "parinn {args:?} exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

#[given(regex = r#"^a qualifying pin "([^"]*)" created at address A1·10$"#)]
fn a_qualifying_pin(w: &mut World, text: String) -> Result<(), String> {
    let address = pinned(w, &text)?;
    let edited = w.section::<Edited>();
    edited.address = address;
    edited.first = text;
    qualifying_pin_count(w, 1)
}

#[when(regex = r#"^the person runs "parinn pin edit" to change the pin to "([^"]*)"$"#)]
fn person_edits_the_pin(w: &mut World, text: String) -> Result<(), String> {
    let address = w.section::<Edited>().address.clone();
    succeeds(w, &["pin", "edit", &address, &text]).map(drop)
}

/// The versions of the one pin, in order.
fn versions(w: &World) -> Result<Vec<String>, String> {
    match pins(w)?.as_slice() {
        [pin] => Ok(pin.versions().map(str::to_owned).collect()),
        other => Err(format!("{} pins, wanting one", other.len())),
    }
}

#[then(regex = r"^the record gains an edit event adding version 2 of the pin created at A1·10$")]
fn an_edit_event_adds_version_two(w: &mut World) -> Result<(), String> {
    let address = w.section::<Edited>().address.clone();
    let (_, _, acts) = recorded_acts(w)?;
    let edits: Vec<_> = acts.iter().filter(|a| a.name == "pin_edit").collect();
    let [edit] = edits.as_slice() else {
        return Err(format!("{} edit events, wanting one", edits.len()));
    };
    let count = versions(w)?.len();
    if edit.content["pin"] != address.as_str() || count != 2 {
        return Err(format!("{} leaves {count} versions", edit.content));
    }

    Ok(())
}

#[then(regex = r"^the event at A1·10 and its pin text are unchanged$")]
fn the_creating_event_is_unchanged(w: &mut World) -> Result<(), String> {
    let Edited { address, first } = std::mem::take(w.section::<Edited>());
    let (address_read, _) = Address::parse(&address).map_err(|e| e.to_string())?;
    let (_, _, acts) = recorded_acts(w)?;
    let at = acts.iter().find(|a| a.seq == address_read.seq);
    let unchanged = at.is_some_and(|a| a.name == "pin_add" && a.content["text"] == first.as_str());
    let edited = w.section::<Edited>();
    edited.address = address;
    edited.first = first;
    if unchanged {
        succeeds(w, &["verify"]).map(drop)
    } else {
        Err("the creating event changed".to_owned())
    }
}

#[then(
    regex = r"^version 2's author is the seat that ran the edit, version 1 keeps its own author, and the pin's author stays version 1's$"
)]
fn versions_keep_their_authors(w: &mut World) -> Result<(), String> {
    let address = w.section::<Edited>().address.clone();
    let (first, _) = Address::parse(&address).map_err(|e| e.to_string())?;
    let (store, node, acts) = recorded_acts(w)?;
    // Both versions' events are in the writer of the one seat that ran
    // the two acts, this node's device seat.
    let log = store.log(node.device_writer()).map_err(|e| e.to_string())?;
    let edit = acts
        .iter()
        .find(|a| a.name == "pin_edit")
        .ok_or("no edit")?;
    let authored = |seq| log.iter().any(|s| s.link.header.address.seq == seq);
    if first.writer != node.device_writer() || !authored(first.seq) || !authored(edit.seq) {
        return Err("a version's event is not the device seat's".to_owned());
    }
    match administration::pin::pins(&acts).as_slice() {
        [pin] if pin.seq == first.seq => Ok(()),
        other => Err(format!("the pin is no longer version 1's: {other:?}")),
    }
}

#[then(
    regex = r"^version 2 keeps the pin's type and priority, and changing either takes an unpin and a new pin$"
)]
fn version_two_keeps_type_and_priority(w: &mut World) -> Result<(), String> {
    let address = w.section::<Edited>().address.clone();
    let flags = [
        ["--type", "preference"],
        ["--priority", "3"],
        ["--room", "x"],
    ];
    for flag in flags {
        run_core_at_terminal(w, &["pin", "edit", &address, flag[0], flag[1], "other"])?;
        let status = last_run(w)?.status;
        if status.code() != Some(2) {
            return Err(format!("pin edit {flag:?} exited {status}"));
        }
    }
    match pins(w)?.as_slice() {
        [pin] if pin.pin_type == "constraint" && pin.priority == 1 => Ok(()),
        other => Err(format!("type or priority changed: {other:?}")),
    }
}

#[then(
    regex = r#"^version 1 stays readable, and "parinn rebuild" reproduces the one qualifying pin at version 2, "([^"]*)"$"#
)]
fn rebuild_reproduces_version_two(w: &mut World, second: String) -> Result<(), String> {
    succeeds(w, &["rebuild"])?;
    let first = w.section::<Edited>().first.clone();
    let shown = succeeds(w, &["pin", "list", "--json"])?;
    let listed: Value = serde_json::from_str(&shown).map_err(|e| e.to_string())?;
    let pin = &listed["pins"][0];
    if pin["versions"] != json!([first, second]) || pin["text"] != second.as_str() {
        return Err(format!("pin list shows {pin}"));
    }
    qualifying_pin_count(w, 1)
}

/// The pin types a step lists, each quoted.
fn listed_types(listed: &str) -> Vec<&str> {
    listed.split('"').skip(1).step_by(2).collect()
}

/// The text of the one pin of `pin_type` `@PIN-06` adds.
fn text_of(pin_type: &str) -> String {
    format!("Keep this {pin_type} for the CSV export; word for word.")
}

#[given(
    regex = r#"^one pin of each type (".+"), each written from the device seat of the run's principal$"#
)]
fn one_pin_of_each_type(w: &mut World, listed: String) -> Result<(), String> {
    let types = listed_types(&listed);
    for pin_type in &types {
        succeeds(w, &["pin", "add", "--type", pin_type, &text_of(pin_type)])?;
    }
    let (_, node, acts) = recorded_acts(w)?;
    let written: Vec<(String, String)> = administration::pin::pins(&acts)
        .into_iter()
        .filter(|p| p.writer == node.device_writer())
        .map(|p| (p.pin_type, p.text))
        .collect();
    let wanted: Vec<(String, String)> = types
        .iter()
        .map(|t| ((*t).to_owned(), text_of(t)))
        .collect();
    if written == wanted {
        return Ok(());
    }
    Err(format!("the device seat wrote {written:?}"))
}

/// The room is the principal's personal one, where every run of theirs
/// has a seat.
#[given(
    regex = r#"^a room of the run whose owner set an intent, stored as its pin of type "intent"$"#
)]
fn an_intent_its_owner_set(w: &mut World) -> Result<(), String> {
    let room = set_intent(w, &text_of("intent"))?;
    match administration::pin::intent_of(&pins(w)?, &room) {
        Some(intent) if intent.text == text_of("intent") => Ok(()),
        other => Err(format!("the room's intent is {other:?}")),
    }
}

#[then(regex = r#"^the restore block includes the ("[^"]+", "[^"]+" and "[^"]+") pins verbatim$"#)]
fn restore_block_includes(w: &mut World, listed: String) -> Result<(), String> {
    let block = last_block(w)?;
    for pin_type in listed_types(&listed) {
        let line = format!("\n- [{pin_type}] {}\n", text_of(pin_type));
        if !block.contains(&line) {
            return Err(format!("no {pin_type} pin in the restore block {block:?}"));
        }
    }

    Ok(())
}

#[then(regex = r#"^the restore block includes no ("[^"]+", "[^"]+" or "[^"]+") pin$"#)]
fn restore_block_includes_no(w: &mut World, listed: String) -> Result<(), String> {
    let block = last_block(w)?;
    for pin_type in listed_types(&listed) {
        if block.contains(&text_of(pin_type)) || block.contains(&format!("[{pin_type}]")) {
            return Err(format!("a {pin_type} pin in the restore block {block:?}"));
        }
    }

    Ok(())
}
