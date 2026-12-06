//! The steps of SRS §5.3, pins (PIN). `@PIN-01` runs the rows M2's first
//! phase reaches: a principal's `parinn pin add` at a terminal makes a
//! qualifying pin, and a repository's `.parinn.toml` makes none. Its
//! other rows wait for the configuration pins (ADM-04) and the MCP
//! tool `pin_candidate_propose` (PIN-02). `@PIN-02` runs whole: an
//! agent's proposal is a pin candidate, never a pin.

use std::fs;

use cucumber::{then, when};
use serde_json::{Value, json};

use crate::World;
use crate::record::{home, last_run, run_core, run_core_at_terminal};
use crate::record_search::{call_tool, last_reply};

/// The qualifying pins this scenario's home records.
fn qualifying(w: &World) -> Result<usize, String> {
    let home = home(w)?;
    let store = store::Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = administration::node::Node::find(&home, &store).map_err(|e| e.to_string())?;
    let acts = administration::act::acts(&store, &node).map_err(|e| e.to_string())?;

    Ok(administration::pin::pins(&acts)
        .iter()
        .filter(|p| p.qualifies())
        .count())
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
