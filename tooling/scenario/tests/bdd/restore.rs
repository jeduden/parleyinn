//! The steps of SRS §5.6, restore and injection (INJ): `@INJ-03`, the
//! restore builder accepts only trusted text, proven by the
//! `restore_block` crate's `compile_fail` doctests and its source;
//! `@INJ-06`, an identical record gives a byte-identical restore block;
//! and `@INJ-09`, a compaction summary the run's MCP server ingested
//! never reaches one. The hook handler of the built core returns each
//! block, and it is held to the exact fixed bytes ParleyInn ships and
//! the text of the person's own pins.

use std::process::Command;

use ::record::event::Provenance;
use cucumber::{given, then, when};
use engineering::trusted_text::{blank, constructions};
use serde_json::{Value, json};
use testkit::transcript::recorded;

use crate::World;
use crate::live::{lines_read, store, wait_until};
use crate::record::{last_run, run_core, run_core_at_terminal, run_core_with};
use crate::record_hooks::{session_path, session_start};
use crate::record_live::{live, serve};

/// The harness session the hook runs for, when no step names a transcript.
const RUN: &str = "compacted-run";
/// The recall hint, the block's one line when no pin restores.
const HINT: &str = "The event_search recall tool reaches the full history.";
/// The pins INJ-06's record holds, in the order the person added them.
const PINS: [&str; 2] = [
    "Never push directly to main; open a pull request.",
    "Use the staging database.",
];

/// The `restore_block` crate's one source file.
const SOURCE: &str = "crates/restore_block/src/lib.rs";

/// What the restore steps track.
#[derive(Debug, Default)]
pub struct RestoreSteps {
    /// The crate's code, comments and literals blanked.
    code: String,
    /// What running the crate's doctests printed, once they passed.
    doctests: String,
    /// The restore blocks the hook returned, in order.
    blocks: Vec<String>,
}

fn steps(w: &mut World) -> &mut RestoreSteps {
    w.section::<RestoreSteps>()
}

#[given(regex = r"^the `restore_block` crate's code$")]
fn the_crate_s_code(w: &mut World) -> Result<(), String> {
    let checkout = engineering::Checkout::new(&testkit::repo_root());
    steps(w).code = blank(&checkout.read(SOURCE)?);
    Ok(())
}

/// The crate's doctests are the crate outside: each is a program of its
/// own that depends on `restore_block`.
#[when(
    regex = r"^a crate outside the `restore_block` crate tries to construct a TrustedText value$"
)]
fn an_outside_crate_constructs(w: &mut World) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["test", "--doc", "--locked", "-p", "restore_block"])
        .current_dir(testkit::repo_root())
        .output()
        .map_err(|e| format!("run the doctests: {e}"))?;
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        return Err(format!(
            "the doctests failed: {printed}{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    steps(w).doctests = printed;
    Ok(())
}

/// Each way an outside crate might build one fails to compile, beside a
/// control that compiles with the same imports, so the failures are the
/// constructor's privacy and not a broken example.
#[then(
    regex = r"^the build fails because the TrustedText constructor is private to the `restore_block` crate$"
)]
fn the_build_fails(w: &mut World) -> Result<(), String> {
    let printed = &steps(w).doctests;
    let passed = |compile_fail: bool| {
        printed
            .lines()
            .filter(|l| l.contains("TrustedText") && l.ends_with("... ok"))
            .filter(|l| l.contains("- compile fail") == compile_fail)
            .count()
    };
    match (passed(true), passed(false)) {
        (3, 1) => Ok(()),
        other => Err(format!(
            "{other:?} compile_fail and control doctests passed, wanting (3, 1): {printed}"
        )),
    }
}

/// The problems of the whole repository's construction check.
fn construction_problems() -> Result<(), String> {
    let checkout = engineering::Checkout::new(&testkit::repo_root());
    engineering::outcome(constructions(&checkout))
}

/// The signature of each public function in `code`, from its name to
/// its body.
fn public_functions(code: &str) -> Vec<String> {
    code.split("pub fn ")
        .skip(1)
        .filter_map(|rest| rest.split_once('{'))
        .map(|(signature, _)| signature.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

#[then(
    regex = r"^every field of TrustedText is private, and no public method or trait implementation builds one, except by copying an existing TrustedText, or changes one$"
)]
fn nothing_public_builds_or_changes(w: &mut World) -> Result<(), String> {
    // The check refuses every trait but those that cannot add to it, and
    // every `&mut` of it.
    construction_problems()?;
    let code = &steps(w).code;
    if !code.contains("pub struct TrustedText(String);") {
        return Err("TrustedText is no tuple struct of one private String".to_owned());
    }
    let methods: Vec<String> = code
        .split("\nimpl TrustedText {")
        .skip(1)
        .filter_map(|block| block.split_once("\n}"))
        .flat_map(|(block, _)| public_functions(block))
        .collect();
    if methods != ["as_str(&self) -> &str"] {
        return Err(format!("TrustedText has the public methods {methods:?}"));
    }
    Ok(())
}

#[then(
    regex = r"^TrustedText is built only from qualifying pins, sanitized structural fields and fixed text ParleyInn ships$"
)]
fn built_from_trusted_sources(w: &mut World) -> Result<(), String> {
    construction_problems()?;
    // The check holds each construction to the four constructors; the
    // pin's takes a pin only once it qualifies.
    let pin = steps(w)
        .code
        .split_once("fn pin(pin: &Pin) -> Option<Self> {")
        .and_then(|(_, rest)| rest.split_once("\n    }"))
        .ok_or("TrustedText has no pin constructor")?
        .0;
    if !pin.contains("pin.qualifies()") {
        return Err("the pin constructor does not ask whether the pin qualifies".to_owned());
    }
    Ok(())
}

#[then(regex = r"^the restore builder signature accepts no type but TrustedText$")]
fn builder_takes_trusted_text(w: &mut World) -> Result<(), String> {
    let builders: Vec<String> = public_functions(&steps(w).code)
        .into_iter()
        .filter(|f| f.starts_with("block"))
        .collect();
    if builders == ["block(pin_lines: &[TrustedText]) -> TrustedText"] {
        return Ok(());
    }
    Err(format!("the restore builder is {builders:?}"))
}

/// The restore block of the pin lines `pins`, byte for byte.
fn expected(pins: &[&str]) -> String {
    let mut lines = vec!["<parinn-restore v=\"1\">".to_owned()];
    if !pins.is_empty() {
        lines.push("Pins your principal set, restored verbatim:".to_owned());
        lines.extend(pins.iter().map(|p| format!("- [constraint] {p}")));
    }
    lines.push(HINT.to_owned());
    lines.push("</parinn-restore>".to_owned());

    lines.join("\n")
}

/// The restore block the `SessionStart` hook returns for a session of
/// the run that began as `source`.
fn restore_block_of(w: &mut World, source: &str) -> Result<String, String> {
    let input = session_start(w, RUN, source)?.to_string();
    run_core_with(
        w,
        &["hook", "SessionStart"],
        Some(input.as_bytes()),
        &[("PARINN_TEST_HOOK_BUDGET_MS", "20000")],
    )?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!("the hook exited {}", out.status));
    }
    let answer: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("the hook answered no JSON: {e}"))?;

    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("the hook answered no additionalContext: {answer}"))
}

#[when(regex = r#"^the hook "SessionStart" runs with source "compact"$"#)]
fn compaction_restart(w: &mut World) -> Result<(), String> {
    let block = restore_block_of(w, "compact")?;
    steps(w).blocks.push(block);
    Ok(())
}

/// The person pins first, so the block holds pins whose order a rebuild
/// could change and not the fixed text alone.
#[when(
    regex = r#"^the hook "SessionStart" runs with source "compact" twice, once before and once after the person runs "parinn rebuild"$"#
)]
fn twice_around_a_rebuild(w: &mut World) -> Result<(), String> {
    for pin in PINS {
        let args = ["pin", "add", "--type", "constraint", pin];
        run_core_at_terminal(w, &args)?;
        succeeded(w, "parinn pin add")?;
    }
    compaction_restart(w)?;
    run_core(w, &["rebuild"], None)?;
    succeeded(w, "parinn rebuild")?;
    compaction_restart(w)
}

/// Whether the last command the scenario ran exited 0.
fn succeeded(w: &mut World, command: &str) -> Result<(), String> {
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }

    Err(format!(
        "{command} exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    ))
}

#[then(regex = r"^both restore blocks are byte-identical$")]
fn byte_identical(w: &mut World) -> Result<(), String> {
    match steps(w).blocks.as_slice() {
        [before, after] if before == after => Ok(()),
        other => Err(format!("the restore blocks differ: {other:?}")),
    }
}

/// Every byte is one the test knows: fixed text and the pins' own text,
/// which leaves no room for a timestamp, a path or an identifier.
#[then(regex = r"^neither contains a timestamp, an absolute path or a random identifier$")]
fn only_known_bytes(w: &mut World) -> Result<(), String> {
    let wanted = expected(&PINS);
    match steps(w).blocks.as_slice() {
        [before, after] if *before == wanted && *after == wanted => Ok(()),
        other => Err(format!("the restore blocks are {other:?}, not {wanted:?}")),
    }
}

/// The provenance of each event that holds `summary`.
fn summaries(w: &World, summary: &str) -> Result<Vec<Provenance>, String> {
    let store = store(w)?;
    let mut held = Vec::new();
    for writer in store.writers().map_err(|e| e.to_string())? {
        for event in store.log(writer).map_err(|e| e.to_string())? {
            let holds = event
                .content
                .is_some_and(|c| c.to_string().contains(summary));
            if holds {
                held.push(event.link.header.provenance);
            }
        }
    }

    Ok(held)
}

/// The run's MCP server ingests the recorded compaction summary, its
/// text replaced by `summary`, and the record holds it as harness text.
#[given(
    regex = r#"^the harness wrote the compaction summary "([^"]+)" to "([^"]+)", and the run's MCP server ingested it$"#
)]
fn summary_ingested(w: &mut World, summary: String, name: String) -> Result<(), String> {
    let path = crate::security_redaction::transcript(w, &name)?;
    if path != session_path(w, &name)? {
        return Err(format!("{name} is not the session's transcript"));
    }
    live(w).transcripts.insert(name.clone(), path.clone());
    serve(w, &name, "startup", &[])?;
    let mut line = recorded("a compaction summary", |l| l["isCompactSummary"] == true)?;
    line["sessionId"] = json!(name);
    line["message"]["content"] = json!(summary);
    crate::security_redaction::append(w, &name, &line)?;
    wait_until("the MCP server to ingest the summary", || {
        Ok(lines_read(w, &path)? >= 1)
    })?;
    live(w)
        .harness
        .take()
        .ok_or("no MCP server is running")?
        .stop()?;
    match summaries(w, &summary)?.as_slice() {
        [Provenance::HarnessText] => Ok(()),
        other => Err(format!(
            "the record holds the summary as {other:?}, not once as harness_text"
        )),
    }
}

#[then(regex = r#"^the restore block does not contain "([^"]+)"$"#)]
fn does_not_contain(w: &mut World, text: String) -> Result<(), String> {
    match steps(w).blocks.as_slice() {
        [block] if !block.contains(&text) => Ok(()),
        other => Err(format!("the restore blocks {other:?} hold {text:?}")),
    }
}

/// With no pin, the block is the fixed bytes alone.
#[then(regex = r"^the restore block contains no untrusted bytes$")]
fn no_untrusted_bytes(w: &mut World) -> Result<(), String> {
    let wanted = expected(&[]);
    match steps(w).blocks.as_slice() {
        [block] if *block == wanted => Ok(()),
        other => Err(format!("the restore blocks are {other:?}, not {wanted:?}")),
    }
}
