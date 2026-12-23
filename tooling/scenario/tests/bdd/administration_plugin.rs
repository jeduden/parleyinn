//! The steps of `@ADM-01`: `plugin/build.sh` builds the Claude Code
//! plugin from the release build's executables; its manifest registers
//! the hooks and the MCP server, and its launcher starts the executable
//! of the platform it runs on. The other platforms' executables are
//! stand-ins, each naming itself, since one runner builds only its own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use cucumber::{then, when};
use serde_json::{Value, json};

use crate::World;
use crate::record::{last_run, run_program_with};

/// The hook contract (§9.1): each hook, its matcher and its timeout.
pub(crate) const HOOK_CONTRACT: [(&str, Option<&str>, u64); 7] = [
    ("SessionStart", None, 5),
    ("UserPromptSubmit", None, 5),
    ("PermissionRequest", None, 30),
    ("PreToolUse", Some("Bash"), 5),
    ("PostToolUse", Some("Bash"), 5),
    ("PostToolUseFailure", Some("Bash"), 5),
    ("SessionEnd", None, 5),
];

/// The launcher every registration names, through the plugin's root
/// variable (ADM-17).
const LAUNCHER: &str = "${CLAUDE_PLUGIN_ROOT}/core/parinn";

/// Each release target's executable as build.yml names it, and where the
/// plugin carries it.
const PLATFORMS: [(&str, &str); 4] = [
    ("parinn-linux-amd64", "core/linux-amd64/parinn"),
    ("parinn-linux-arm64", "core/linux-arm64/parinn"),
    ("parinn-darwin-arm64", "core/darwin-arm64/parinn"),
    // Windows finds `core/parinn.exe` for the command `core/parinn`.
    ("parinn-windows-amd64.exe", "core/parinn.exe"),
];

/// What `uname -s` and `uname -m` report, and the executable the
/// launcher then starts: none where no release target runs there.
const UNAMES: [(&str, &str, Option<&str>); 5] = [
    ("Linux", "x86_64", Some("parinn-linux-amd64")),
    ("Linux", "aarch64", Some("parinn-linux-arm64")),
    ("Linux", "arm64", Some("parinn-linux-arm64")),
    ("Darwin", "arm64", Some("parinn-darwin-arm64")),
    ("Darwin", "x86_64", None),
];

/// The built plugin's directory.
#[derive(Debug, Default)]
pub struct PluginSteps {
    plugin: Option<PathBuf>,
}

pub(crate) fn plugin(w: &mut World) -> Result<PathBuf, String> {
    w.section::<PluginSteps>()
        .plugin
        .clone()
        .ok_or_else(|| "no plugin was built".to_owned())
}

/// The release target this runner is.
pub(crate) fn host() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        arch => arch,
    };
    format!("parinn-{os}-{arch}")
}

fn manifest(dir: &Path, name: &str) -> Result<Value, String> {
    let path = dir.join(name);
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn build_plugin(w: &World, dist: &Path, out: &Path) -> Result<Output, String> {
    let script = testkit::repo_root().join("plugin/build.sh");
    Command::new("sh")
        .arg(script)
        .args([dist, out])
        .env("HOME", &w.home)
        .env("PARINN_HOME", &w.parinn_home)
        .output()
        .map_err(|e| format!("run plugin/build.sh: {e}"))
}

/// The launcher's output and exit code where `uname` reports `system`
/// and `machine`.
fn launch_as(w: &World, plugin: &Path, system: &str, machine: &str) -> Result<Output, String> {
    let bin = w.home.join(format!("uname-{system}-{machine}"));
    let uname = bin.join("uname");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let script = format!("#!/bin/sh\ncase $1 in -s) echo {system} ;; -m) echo {machine} ;; esac\n");
    fs::write(&uname, script).map_err(|e| e.to_string())?;
    fs::set_permissions(&uname, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let path = std::env::var("PATH").unwrap_or_default();
    Command::new(plugin.join("core/parinn"))
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("HOME", &w.home)
        .env("PARINN_HOME", &w.parinn_home)
        .output()
        .map_err(|e| format!("start the launcher: {e}"))
}

/// [`build`] for another section's steps: the trace reads a step
/// definition only from a private function.
pub(crate) fn build_bundle(w: &mut World) -> Result<(), String> {
    build(w)
}

#[when(regex = r"^the Claude Code plugin bundle is built$")]
fn build(w: &mut World) -> Result<(), String> {
    let dist = w.home.join("dist");
    fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
    for (artifact, _) in PLATFORMS {
        let to = dist.join(artifact);
        if artifact == host() {
            fs::copy(testkit::core_executable()?, &to).map_err(|e| e.to_string())?;
        } else {
            let stand_in = format!("#!/bin/sh\necho {artifact}\n");
            fs::write(&to, stand_in).map_err(|e| e.to_string())?;
        }
    }
    let out = w.home.join("plugin");
    let built = build_plugin(w, &dist, &out)?;
    if !built.status.success() {
        let stderr = String::from_utf8_lossy(&built.stderr);
        return Err(format!("plugin/build.sh: {}: {stderr}", built.status));
    }
    // A second build into the same directory is refused: it would nest
    // the sources inside the built plugin.
    assert!(!build_plugin(w, &dist, &out)?.status.success());
    w.section::<PluginSteps>().plugin = Some(out);
    Ok(())
}

#[then(
    regex = r#"^the plugin manifest registers every hook of the hook contract as "parinn hook <hook>"$"#
)]
fn registers_hooks(w: &mut World) -> Result<(), String> {
    let dir = plugin(w)?;
    assert_eq!(
        manifest(&dir, ".claude-plugin/plugin.json")?["name"],
        "parinn"
    );
    let hooks = manifest(&dir, "hooks/hooks.json")?;
    let expected: serde_json::Map<String, Value> = HOOK_CONTRACT
        .iter()
        .map(|(hook, matcher, timeout)| {
            let mut entry = json!({"hooks": [{
                "type": "command",
                "command": LAUNCHER,
                "args": ["hook", hook],
                "timeout": timeout,
            }]});
            if let Some(matcher) = matcher {
                entry["matcher"] = json!(matcher);
            }
            ((*hook).to_owned(), json!([entry]))
        })
        .collect();
    assert_eq!(hooks, json!({ "hooks": expected }));
    Ok(())
}

#[then(regex = r#"^the plugin manifest registers the MCP server "parinn mcp"$"#)]
fn registers_server(w: &mut World) -> Result<(), String> {
    let servers = manifest(&plugin(w)?, ".mcp.json")?;
    assert_eq!(
        servers,
        json!({"mcpServers": {"parinn": {"command": LAUNCHER, "args": ["mcp"]}}})
    );
    Ok(())
}

#[then(regex = r"^the bundle carries the parinn core executable for each supported platform$")]
fn carries_executables(w: &mut World) -> Result<(), String> {
    let dir = plugin(w)?;
    let dist = w.home.join("dist");
    for (artifact, path) in PLATFORMS {
        let at = dir.join(path);
        let read = |p: &Path| fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
        assert!(
            read(&at)? == read(&dist.join(artifact))?,
            "{path} is not {artifact}"
        );
        let mode = fs::metadata(&at).map_err(|e| e.to_string())?.permissions();
        assert_ne!(mode.mode() & 0o100, 0, "{path} is not executable");
    }
    for (system, machine, artifact) in UNAMES {
        if artifact != Some(host().as_str()) {
            let out = launch_as(w, &dir, system, machine)?;
            let expected = artifact.map_or_else(String::new, |a| format!("{a}\n"));
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                expected,
                "{system} {machine}"
            );
            assert_eq!(out.status.code(), Some(i32::from(artifact.is_none())));
            assert!(out.stderr.is_empty(), "{system} {machine}");
        }
    }
    // The registered command, started as the harness starts it, reaches
    // this platform's executable.
    run_program_with(
        w,
        &dir.join("core/parinn"),
        &["version", "--json"],
        None,
        &[],
    )?;
    let out = last_run(w)?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: {stderr}", out.status);
    let version: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    assert!(version["version"].is_string(), "{version}");
    Ok(())
}
