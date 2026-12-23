//! The installed commands `parinn doctor` reads and resolves (ADM-17).

use std::os::unix::fs::PermissionsExt;

use super::*;
use testkit::TempDir;

fn write(path: &Path, text: &str, mode: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn words_of_a_shell_command_lose_their_quotes() {
    assert_eq!(
        words(r#"  "/opt/my dir/parinn" hook 'SessionStart' "#),
        ["/opt/my dir/parinn", "hook", "SessionStart"]
    );
}

#[test]
fn the_core_is_named_by_its_file_name() {
    assert!(names_core("parinn"));
    assert!(names_core("${CLAUDE_PLUGIN_ROOT}/core/parinn"));
    assert!(names_core("core/parinn.exe"));
    assert!(!names_core("parinn-other"));
}

#[test]
fn a_hook_command_is_parleyinns_where_the_core_runs_hook() {
    let program = |entry: Value| hook_program(&entry);

    assert_eq!(
        program(json!({"command": "parinn hook SessionStart"})),
        Some("parinn".to_owned())
    );
    assert_eq!(
        program(json!({"command": "timeout 5 /a/parinn hook SessionEnd"})),
        Some("/a/parinn".to_owned())
    );
    assert_eq!(
        program(json!({"command": "/a/parinn", "args": ["hook", "PreToolUse"]})),
        Some("/a/parinn".to_owned())
    );
    assert_eq!(program(json!({"command": "echo parinn hook-like"})), None);
    assert_eq!(program(json!({"command": "parinn mcp"})), None);
    assert_eq!(program(json!({"type": "prompt"})), None);
}

fn command(program: &str) -> Command {
    Command {
        source: PathBuf::new(),
        registration: String::new(),
        program: program.to_owned(),
        root: None,
        path: None,
    }
}

#[test]
fn a_bare_name_is_the_first_executable_of_that_name_on_path() {
    let dir = TempDir::new().unwrap();
    let (plain, runs, later) = (
        dir.path().join("plain/parinn"),
        dir.path().join("runs/parinn"),
        dir.path().join("later/parinn"),
    );
    write(&plain, "x", 0o644);
    write(&runs, "x", 0o755);
    write(&later, "x", 0o755);
    let path =
        std::env::join_paths([&plain, &runs, &later].map(|p| p.parent().unwrap().to_path_buf()))
            .unwrap();

    assert_eq!(found(&command("parinn"), Some(&path)), Some(runs.clone()));
    assert_eq!(found(&command("parinn"), None), None);
    assert_eq!(found(&command("absent"), Some(&path)), None);
    assert_eq!(found(&command(""), Some(&path)), None);
    let own = Command {
        path: Some(later.parent().unwrap().display().to_string()),
        ..command("parinn")
    };
    assert_eq!(found(&own, Some(&path)), Some(later));
}

#[test]
fn a_path_is_used_as_it_is_with_the_plugins_root_put_in() {
    let dir = TempDir::new().unwrap();
    let core = dir.path().join("core/parinn");
    write(&core, "x", 0o755);
    for variable in ROOT_VARIABLE {
        let registered = Command {
            root: Some(dir.path().to_path_buf()),
            ..command(&format!("{variable}/core/parinn"))
        };

        assert_eq!(found(&registered, None), Some(core.clone()), "{variable}");
    }
}

#[test]
fn the_launcher_starts_this_platforms_executable_and_nothing_else_does() {
    let dir = TempDir::new().unwrap();
    let launcher = dir.path().join("parinn");
    write(&launcher, LAUNCHER, 0o755);
    assert_eq!(launched(launcher.clone()), None);
    let platform = dir.path().join(PLATFORM.unwrap()).join("parinn");
    write(&platform, "x", 0o755);
    assert_eq!(launched(launcher.clone()), Some(platform));
    write(&launcher, &LAUNCHER.replace("exec", "echo"), 0o755);
    assert_eq!(launched(launcher.clone()), Some(launcher));
}

#[test]
fn the_installed_executable_is_that_file_or_one_with_its_bytes() {
    let dir = TempDir::new().unwrap();
    let [a, copy, other, longer] = ["a", "copy", "other", "longer"].map(|n| dir.path().join(n));
    write(&a, "core", 0o755);
    write(&copy, "core", 0o755);
    write(&other, "corf", 0o755);
    write(&longer, "cores", 0o755);
    let file = std::fs::canonicalize(&a).unwrap();

    assert!(same_executable(&file, &a));
    assert!(same_executable(&file, &copy));
    assert!(!same_executable(&file, &other));
    assert!(!same_executable(&file, &longer));
    assert!(!same_executable(&file, &dir.path().join("absent")));
}
