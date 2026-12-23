//! The steps of SEC-08: secrets and harness account identifiers are
//! redacted before anything is written, and `parinn purge --run` leaves
//! nothing of the purged events to correlate. The agent's run leaves its
//! transcript under the scenario's default transcript root; each step
//! that adds to it appends a line in Claude Code's shape.

use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then};
use record::digest::Digest;
use serde_json::json;

use crate::World;
use crate::administration::configure;
use crate::record::{home, last_run, run_core};

/// An AWS access key, as AWS documents an example one.
const AWS_ACCESS_KEY: &str = "AKIAIOSFODNN7EXAMPLE";
/// What the person's redaction pattern matches.
const ACME: &str = "ACME-12345678";
/// The harness account's email address and organization id.
const EMAIL: &str = "person@example.com";
const ORGANIZATION: &str = "4f7d2c1e-9a3b-4c8d-8e2f-1a2b3c4d5e6f";

/// A field of the agent's run no rule matches.
const CLEAN_FIELD: &str = "00000000-0000-4000-8000-000000000001";

/// A Google API key in the shape the rule reads.
fn google_key() -> String {
    format!("AIza{}", "a".repeat(35))
}

/// What the redaction steps track: each transcript by name.
#[derive(Debug, Default)]
pub struct RedactionSteps {
    transcripts: Vec<(String, PathBuf)>,
}

fn red(w: &mut World) -> &mut RedactionSteps {
    w.section::<RedactionSteps>()
}

/// The transcript the run `name` leaves.
pub(crate) fn transcript(w: &mut World, name: &str) -> Result<PathBuf, String> {
    red(w)
        .transcripts
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| format!("no agent run left a transcript {name:?}"))
}

/// Every transcript a step named, by name, in the order named.
pub(crate) fn transcripts(w: &mut World) -> Vec<(String, PathBuf)> {
    red(w).transcripts.clone()
}

/// Names the transcript at `path` `name`, in place of any it named.
pub(crate) fn name_transcript(w: &mut World, name: &str, path: PathBuf) {
    let transcripts = &mut red(w).transcripts;
    transcripts.retain(|(n, _)| n != name);
    transcripts.push((name.to_owned(), path));
}

/// Appends `line` to the transcript of the run `name`.
pub(crate) fn append(w: &mut World, name: &str, line: &serde_json::Value) -> Result<(), String> {
    let path = transcript(w, name)?;
    let mut text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    text.push_str(&line.to_string());
    text.push('\n');
    fs::write(&path, text).map_err(|e| e.to_string())
}

/// Every file the home holds, with its bytes.
pub(crate) fn home_files(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            home_files(&path, out)?;
        } else {
            let bytes = fs::read(&path).map_err(|e| e.to_string())?;
            out.push((path, bytes));
        }
    }
    Ok(())
}

/// The first of `needles` some file in the home holds, with the file.
pub(crate) fn found_in_home(w: &World, needles: &[Vec<u8>]) -> Result<Option<String>, String> {
    let mut files = Vec::new();
    home_files(home(w)?.root(), &mut files)?;
    for (path, bytes) in &files {
        for needle in needles {
            if bytes.windows(needle.len()).any(|w| w == needle.as_slice()) {
                return Ok(Some(format!(
                    "{} holds {:?}",
                    path.display(),
                    String::from_utf8_lossy(needle)
                )));
            }
        }
    }
    Ok(None)
}

/// Fails naming the file that holds any of `needles`.
fn none_in_home(w: &World, needles: &[&str]) -> Result<(), String> {
    let needles: Vec<Vec<u8>> = needles.iter().map(|n| n.as_bytes().to_vec()).collect();
    match found_in_home(w, &needles)? {
        Some(found) => Err(found),
        None => Ok(()),
    }
}

#[given(regex = r#"^a redaction pattern the person defined "([^"]+)"$"#)]
fn person_pattern(w: &mut World, pattern: String) -> Result<(), String> {
    configure(w, &format!("[redaction]\nextra_patterns = [{pattern:?}]\n"))
}

#[given(regex = r#"^an agent run with a Claude Code transcript "([^"]+)"$"#)]
pub fn agent_run_with_transcript(w: &mut World, name: String) -> Result<(), String> {
    let dir = w.home.join(".claude").join("projects").join("-w-app");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.jsonl"));
    fs::write(&path, "").map_err(|e| e.to_string())?;
    red(w).transcripts.push((name, path));
    Ok(())
}

#[given(
    regex = r#"^"([^"]+)" contains a Bash tool result whose output carries an AWS access key in both "message.content" and "toolUseResult"$"#
)]
fn bash_result_with_key(w: &mut World, name: String) -> Result<(), String> {
    let output = format!("export AWS_ACCESS_KEY_ID={AWS_ACCESS_KEY}\nexport TOKEN={ACME}");
    let line = json!({
        "type": "user",
        "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": output},
        ]},
        "toolUseResult": {"stdout": output, "stderr": "", "interrupted": false},
        "uuid": CLEAN_FIELD,
    });
    append(w, &name, &line)
}

#[given(
    regex = r#"^"([^"]+)" contains a "session_context" attachment carrying the account's email address and organization id$"#
)]
fn session_context_with_account(w: &mut World, name: String) -> Result<(), String> {
    let context = json!({
        "type": "attachment",
        "attachment": {"type": "session_context", "context": {
            "userEmail": format!("The user's email address is {EMAIL}. Use it only to identify the user."),
        }},
    });
    let org = json!({
        "type": "attachment",
        "attachment": {"type": "credential_org", "organizationUuid": ORGANIZATION},
    });
    append(w, &name, &context)?;
    append(w, &name, &org)
}

#[then(
    regex = r#"^no stored text field, payload, or hook input contains an AWS access key or "([^"]+)"$"#
)]
fn no_secret_stored(w: &mut World, secret: String) -> Result<(), String> {
    none_in_home(w, &[AWS_ACCESS_KEY, &secret])
}

#[then(regex = r"^no stored text field contains the account's email address or organization id$")]
fn no_account_stored(w: &mut World) -> Result<(), String> {
    none_in_home(w, &[EMAIL, ORGANIZATION])
}

#[then(
    regex = r#"^each secret is replaced by "\[REDACTED:<rule>\]", with no hash or other value derived from the secret$"#
)]
fn replaced_by_markers(w: &mut World) -> Result<(), String> {
    let markers = [
        "[REDACTED:aws_access_key]",
        "[REDACTED:extra_pattern_1]",
        "[REDACTED:account_email]",
        "[REDACTED:organization_id]",
    ];
    let wanted: Vec<Vec<u8>> = markers.iter().map(|m| m.as_bytes().to_vec()).collect();
    for (marker, needle) in markers.iter().zip(&wanted) {
        if found_in_home(w, std::slice::from_ref(needle))?.is_none() {
            return Err(format!("no stored text carries {marker}"));
        }
    }
    no_value_confirms_a_guess(w)
}

#[then(
    regex = r"^no stored event, segment or export carries a value from which the secret could be confirmed$"
)]
fn no_value_confirms_a_guess(w: &mut World) -> Result<(), String> {
    let mut derived = Vec::new();
    for secret in [AWS_ACCESS_KEY, ACME, EMAIL, ORGANIZATION] {
        let digest = Digest::of(&[secret.as_bytes()]);
        derived.push(digest.as_bytes().to_vec());
        derived.push(digest.to_hex().into_bytes());
    }
    match found_in_home(w, &derived)? {
        Some(found) => Err(format!("a hash of a secret is stored: {found}")),
        None => Ok(()),
    }
}

#[then(
    regex = r"^any correlation of the repeated AWS access key lives only in a node-local index keyed under this node's own at-rest key$"
)]
fn no_correlation_index(w: &mut World) -> Result<(), String> {
    // ParleyInn keeps no correlation index, so none can confirm a guess.
    no_correlating_table(w)
}

/// Fails when the store or its search index holds any table or index
/// this build does not ship, under whatever name: ParleyInn ships none
/// that correlates.
fn no_correlating_table(w: &mut World) -> Result<(), String> {
    let store = store::Store::open_read_only(&home(w)?.store()).map_err(|e| e.to_string())?;
    let foreign = store.foreign_schema_objects().map_err(|e| e.to_string())?;
    if foreign.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the store holds objects it does not ship: {foreign:?}"
    ))
}

/// Appends a line whose message says `text` to the run `name`.
fn says(w: &mut World, name: &str, text: &str) -> Result<(), String> {
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    append(w, name, &line)
}

#[given(regex = r#"^"([^"]+)" contains an AWS access key directly followed by "([^"]+)"$"#)]
fn adjacent_secrets(w: &mut World, name: String, next: String) -> Result<(), String> {
    says(w, &name, &format!("{AWS_ACCESS_KEY}{next}"))
}

#[given(regex = r#"^"([^"]+)" contains a text of thousands of adjacent Google API keys$"#)]
fn adjacent_google_keys(w: &mut World, name: String) -> Result<(), String> {
    says(w, &name, &format!("{}tail", google_key().repeat(5_000)))
}

#[then(
    regex = r#"^that text of adjacent Google API keys is audited and counted as "([^"]+)", not "([^"]+)", and a marker stands for the string that reached the limit$"#
)]
fn scan_limit_counted(w: &mut World, limited: String, not: String) -> Result<(), String> {
    let entries = audit::log::Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    if !entries
        .iter()
        .any(|e| e.counter.as_deref() == Some(limited.as_str()))
    {
        return Err(format!("no audit entry counts {limited}"));
    }
    let as_redactions = entries
        .iter()
        .filter(|e| e.counter.as_deref() == Some(not.as_str()));
    if as_redactions
        .into_iter()
        .any(|e| e.detail.contains("google"))
    {
        return Err(format!("the keys are counted as {not}"));
    }
    none_in_home(w, &[&google_key()])?;
    let marker = redaction::SCAN_LIMIT_MARKER.as_bytes().to_vec();
    match found_in_home(w, &[marker])? {
        Some(_) => Ok(()),
        None => Err("no stored text carries the scan limit's marker".to_owned()),
    }
}

#[then(regex = r"^the correlation index contains no entry for the purged events$")]
fn purged_uncorrelated(w: &mut World) -> Result<(), String> {
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn purge exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let db = rusqlite::Connection::open_with_flags(
        home(w)?.store(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| e.to_string())?;
    // Each event the tombstones cover lost all that could be matched.
    let count = |sql: &str| -> Result<i64, String> {
        db.query_row(sql, [], |row| row.get(0))
            .map_err(|e| e.to_string())
    };
    if count("SELECT count(*) FROM events WHERE kind = 'tombstone'")? == 0 {
        return Err("the purge recorded no tombstone".to_owned());
    }
    let left = count(
        "SELECT count(*) FROM events WHERE kind IN ('transcript_line', 'unparsed_line')
         AND coalesce(content, commitment_key, preview, payload) IS NOT NULL",
    )?;
    if left != 0 {
        return Err(format!("{left} purged events still hold content or a key"));
    }
    drop(db);
    none_in_home(
        w,
        &["[REDACTED:aws_access_key]", "[REDACTED:extra_pattern_1]"],
    )?;
    run_core(w, &["event", "search", "redacted"], None)?;
    let out = last_run(w)?;
    let reply: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    if reply["items"]
        .as_array()
        .is_none_or(|items| !items.is_empty())
    {
        return Err(format!("a search still matches purged events: {reply}"));
    }
    no_correlating_table(w)
}

#[then(
    regex = r#"^with a repository "\.parinn\.toml" adding the redaction pattern "([^"]+)", no stored text is redacted by that pattern, and an audit entry and a counter record the repository setting as ignored$"#
)]
fn repository_pattern_ignored(w: &mut World, pattern: String) -> Result<(), String> {
    let git = w.home.join(".git");
    fs::create_dir_all(&git).map_err(|e| e.to_string())?;
    let setting = format!("[redaction]\nextra_patterns = [{pattern:?}]\n");
    fs::write(w.home.join(".parinn.toml"), setting).map_err(|e| e.to_string())?;
    let name = red(w).transcripts.first().map(|(n, _)| n.clone());
    let path = transcript(w, &name.ok_or("no agent run left a transcript")?)?;
    let shown = path.display().to_string();
    run_core(w, &["ingest", "--path", &shown], None)?;
    if !last_run(w)?.status.success() {
        return Err("parinn ingest failed with the repository pattern".to_owned());
    }
    none_in_home(w, &["[REDACTED:extra_pattern_2]"])?;
    // Text no rule matches survives whole: the repository's pattern
    // redacted nothing under any name.
    let clean = [CLEAN_FIELD.as_bytes().to_vec()];
    if found_in_home(w, &clean)?.is_none() {
        return Err(format!("{CLEAN_FIELD} did not survive whole"));
    }
    let entries = audit::log::Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    let ignored = entries.iter().any(|e| {
        e.counter.as_deref() == Some("repository_configuration_key_ignored")
            && e.detail.ends_with("redaction.extra_patterns")
    });
    if ignored {
        return Ok(());
    }
    Err("no audit entry records the repository's redaction pattern as ignored".to_owned())
}
