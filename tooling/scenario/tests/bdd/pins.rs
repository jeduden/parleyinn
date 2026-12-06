//! The steps of SRS §5.3, pins (PIN). `@PIN-01` runs the rows M2's first
//! phase reaches: a principal's `parinn pin add` at a terminal makes a
//! qualifying pin, and a repository's `.parinn.toml` makes none. Its
//! other rows wait for the configuration pins (ADM-04) and the MCP
//! tool `pin_candidate_propose` (PIN-02).

use std::fs;

use cucumber::{then, when};

use crate::World;
use crate::record::{home, last_run, run_core, run_core_at_terminal};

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
    run_core(w, &["pin", "list"], None)
}

#[then(regex = r"^the qualifying pin count is (\d+)$")]
fn qualifying_pin_count(w: &mut World, want: usize) -> Result<(), String> {
    let got = qualifying(w)?;
    if got == want {
        return Ok(());
    }
    Err(format!("{got} qualifying pins, wanting {want}"))
}
