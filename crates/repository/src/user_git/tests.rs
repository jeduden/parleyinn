use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use testkit::TempDir;

use super::{ENVIRONMENT, UserGitConfig, rules};
use crate::Error;
use crate::ignore::parse;

/// An environment with no variable set.
fn unset(_: &str) -> Option<OsString> {
    None
}

/// The user files `standard` names below a temporary home, none there,
/// the system's below `home/etc`.
fn user(home: &Path) -> UserGitConfig {
    UserGitConfig::standard(home, &home.join("etc"), &unset)
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn unsupported<T: std::fmt::Debug>(result: Result<T, Error>) {
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
}

#[test]
fn standard_names_what_git_reads_for_the_user() {
    let home = Path::new("/home/u");
    let user = UserGitConfig::standard(home, Path::new("/etc"), &unset);
    let config = [
        "/etc/gitconfig",
        "/home/u/.config/git/config",
        "/home/u/.gitconfig",
    ];
    assert_eq!(user.config, config.map(PathBuf::from));
    assert_eq!(user.ignore, Some(home.join(".config/git/ignore")));
    let attributes = ["/etc/gitattributes", "/home/u/.config/git/attributes"];
    assert_eq!(user.attributes, attributes.map(PathBuf::from));
    assert_eq!(user.environment, None);
    let xdg = |name: &str| (name == "XDG_CONFIG_HOME").then(|| OsString::from("/x"));
    let xdg = UserGitConfig::standard(home, Path::new("/etc"), &xdg);
    assert_eq!(xdg.config[1], Path::new("/x/git/config"));
    assert_eq!(xdg.ignore, Some(PathBuf::from("/x/git/ignore")));
    let relative = |name: &str| (name == "XDG_CONFIG_HOME").then(|| OsString::from("x"));
    assert_eq!(
        UserGitConfig::standard(home, Path::new("/etc"), &relative),
        user
    );
    let elsewhere = UserGitConfig::standard(home, Path::new("/usr/local/etc"), &unset);
    assert_eq!(elsewhere.config[0], Path::new("/usr/local/etc/gitconfig"));
    assert_eq!(
        elsewhere.attributes[0],
        Path::new("/usr/local/etc/gitattributes")
    );
}

#[test]
fn a_git_configuration_variable_set_leaves_the_match_unknown_naming_it() {
    let dir = TempDir::new().unwrap();
    let names = [
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_CONFIG",
    ];
    assert_eq!(ENVIRONMENT.len(), names.len());
    for name in names {
        let set = |asked: &str| (asked == name).then(OsString::new);
        let user = UserGitConfig::standard(dir.path(), &dir.path().join("etc"), &set);
        let why = match rules(&user) {
            Err(Error::Unsupported(why)) => why,
            other => panic!("{name}: {other:?}"),
        };
        assert!(why.ends_with(name), "{name}: {why}");
    }
}

/// Why `user`'s configuration leaves the match unknown, if it does.
fn refused(user: &UserGitConfig) -> Option<&'static str> {
    match rules(user) {
        Err(Error::Unsupported(why)) => Some(why),
        _ => None,
    }
}

/// The user of `home` in an environment holding only `variables`, with
/// every name it was asked for.
fn counted(home: &Path, variables: &[(&str, &str)]) -> (UserGitConfig, Vec<String>) {
    let asked = std::cell::RefCell::new(Vec::new());
    let environment = |name: &str| {
        asked.borrow_mut().push(name.to_owned());
        variables
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| OsString::from(v))
    };
    let user = UserGitConfig::standard(home, &home.join("etc"), &environment);
    (user, asked.into_inner())
}

#[test]
fn settings_given_by_git_config_count_outside_what_the_match_honours_change_nothing() {
    let dir = TempDir::new().unwrap();
    // This cloud harness's own environment.
    let (user, asked) = counted(
        dir.path(),
        &[
            ("GIT_CONFIG_COUNT", "3"),
            ("GIT_CONFIG_KEY_0", "credential.interactive"),
            ("GIT_CONFIG_VALUE_0", "false"),
            ("GIT_CONFIG_KEY_1", "url.https://github.com/.insteadOf"),
            ("GIT_CONFIG_VALUE_1", "git@github.com:"),
            ("GIT_CONFIG_KEY_2", "user.name"),
            ("GIT_CONFIG_VALUE_2", "secret"),
        ],
    );

    assert_eq!(user, self::user(dir.path()));
    assert!(rules(&user).unwrap().is_empty());
    for key in ["GIT_CONFIG_KEY_0", "GIT_CONFIG_KEY_1", "GIT_CONFIG_KEY_2"] {
        assert!(asked.iter().any(|n| n == key), "{key}: {asked:?}");
    }
    assert!(
        !asked.iter().any(|n| n.starts_with("GIT_CONFIG_VALUE")),
        "no value is ever read: {asked:?}"
    );
    let (none, _) = counted(dir.path(), &[("GIT_CONFIG_COUNT", "0")]);
    assert_eq!(none, self::user(dir.path()));
}

#[test]
fn a_setting_given_by_git_config_count_the_match_honours_leaves_it_unknown() {
    let dir = TempDir::new().unwrap();
    for key in [
        "core.autocrlf",
        "Core.ExcludesFile",
        "extensions.worktreeConfig",
        "include.path",
        "includeIf.gitdir:/w/.path",
    ] {
        let (user, asked) = counted(
            dir.path(),
            &[
                ("GIT_CONFIG_COUNT", "2"),
                ("GIT_CONFIG_KEY_0", "user.name"),
                ("GIT_CONFIG_KEY_1", key),
            ],
        );

        assert_eq!(
            refused(&user),
            Some("git configuration given by GIT_CONFIG_COUNT that the match honours"),
            "{key}"
        );
        assert!(!asked.iter().any(|n| n.starts_with("GIT_CONFIG_VALUE")));
    }
}

#[test]
fn a_git_config_count_that_cannot_be_followed_leaves_the_match_unknown() {
    let dir = TempDir::new().unwrap();
    let not_a_number = "git configuration given by GIT_CONFIG_COUNT that is not a plain number";
    let above = "git configuration given by GIT_CONFIG_COUNT above the settings read";
    let no_key = "a GIT_CONFIG_KEY that GIT_CONFIG_COUNT names is missing or no setting";
    let cases: [(&[(&str, &str)], &str); 7] = [
        (&[("GIT_CONFIG_COUNT", "")], not_a_number),
        (&[("GIT_CONFIG_COUNT", "+1")], not_a_number),
        (&[("GIT_CONFIG_COUNT", "0x1")], not_a_number),
        (&[("GIT_CONFIG_COUNT", "65")], above),
        (&[("GIT_CONFIG_COUNT", "99999999999999999999999")], above),
        (
            &[("GIT_CONFIG_COUNT", "2"), ("GIT_CONFIG_KEY_0", "user.name")],
            no_key,
        ),
        (
            &[("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "nodot")],
            no_key,
        ),
    ];
    for (variables, why) in cases {
        let (user, _) = counted(dir.path(), variables);

        assert_eq!(refused(&user), Some(why), "{variables:?}");
    }
    let (user, _) = counted(
        dir.path(),
        &[
            ("GIT_CONFIG_COUNT", "64"),
            ("GIT_CONFIG_KEY_63", "user.name"),
        ],
    );
    assert!(rules(&user).is_err(), "64 is read, its first keys missing");
}

/// An environment where `GIT_CONFIG_COUNT` is `count` and every key it
/// names is set, each to a setting the match does not honour.
fn every_key_set(count: u32) -> Vec<(String, String)> {
    let keys = (0..count).map(|n| (format!("GIT_CONFIG_KEY_{n}"), "user.name".to_owned()));
    [("GIT_CONFIG_COUNT".to_owned(), count.to_string())]
        .into_iter()
        .chain(keys)
        .collect()
}

#[test]
fn the_most_settings_git_config_count_may_give_are_read_and_one_more_is_refused() {
    let dir = TempDir::new().unwrap();
    let read = |count| {
        let variables = every_key_set(count);
        let named: Vec<(&str, &str)> = variables
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        counted(dir.path(), &named)
    };

    let (most, asked) = read(64);
    assert_eq!(refused(&most), None);
    assert!(rules(&most).unwrap().is_empty());
    assert!(asked.iter().any(|n| n == "GIT_CONFIG_KEY_63"), "{asked:?}");
    let (one_more, _) = read(65);
    assert_eq!(
        refused(&one_more),
        Some("git configuration given by GIT_CONFIG_COUNT above the settings read")
    );
}

#[test]
fn a_variable_git_does_not_read_for_configuration_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let set = |name: &str| (name == "GIT_DIR" || name == "HOME").then(|| OsString::from("/x"));
    let user = UserGitConfig::standard(dir.path(), &dir.path().join("etc"), &set);
    assert_eq!(user, self::user(dir.path()));
    assert!(rules(&user).unwrap().is_empty());
}

#[test]
fn the_system_s_files_are_read_where_it_keeps_them() {
    let dir = TempDir::new().unwrap();
    put(
        &dir.path().join("etc/gitconfig"),
        "[core]\n\tautocrlf = true\n",
    );
    unsupported(rules(&user(dir.path())));
    put(&dir.path().join("etc/gitconfig"), "");
    put(&dir.path().join("etc/gitattributes"), "* text\n");
    unsupported(rules(&user(dir.path())));
}

#[test]
fn a_user_file_that_is_not_a_regular_file_is_unknown() {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join(".gitconfig")).unwrap();
    unsupported(rules(&user(dir.path())));
}

#[test]
fn no_user_files_give_no_patterns() {
    let dir = TempDir::new().unwrap();
    assert!(rules(&user(dir.path())).unwrap().is_empty());
    assert!(rules(&UserGitConfig::default()).unwrap().is_empty());
}

#[test]
fn a_setting_that_changes_nothing_compared_passes() {
    let dir = TempDir::new().unwrap();
    put(&dir.path().join(".gitconfig"), "[user]\n\tname = A\n");
    assert!(rules(&user(dir.path())).unwrap().is_empty());
}

#[test]
fn the_default_ignore_file_is_read() {
    let dir = TempDir::new().unwrap();
    put(
        &dir.path().join(".config/git/ignore"),
        "*.log\n# x\n/out/\n",
    );
    let patterns = rules(&user(dir.path())).unwrap();
    assert_eq!(patterns, parse(b"*.log\n/out/\n").unwrap());
}

#[test]
fn the_default_ignore_file_is_read_through_a_link() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    put(&home.join("dotfiles/ignore"), "a\nb\n");
    fs::create_dir_all(home.join(".config/git")).unwrap();
    symlink(
        home.join("dotfiles/ignore"),
        home.join(".config/git/ignore"),
    )
    .unwrap();
    assert_eq!(rules(&user(home)).unwrap(), parse(b"a\nb\n").unwrap());
}

#[test]
fn a_file_a_setting_names_is_outside_every_root_and_unknown() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    put(&home.join(".ignore"), "a\n");
    for setting in ["excludesFile = ~/.ignore", "attributesFile = /etc/x"] {
        put(&home.join(".gitconfig"), &format!("[core]\n\t{setting}\n"));
        unsupported(rules(&user(home)));
    }
}

#[test]
fn a_converting_setting_or_attribute_of_the_user_is_unknown() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    put(&home.join(".gitconfig"), "[core]\n\tautocrlf = true\n");
    unsupported(rules(&user(home)));
    put(&home.join(".gitconfig"), "");
    put(&home.join(".config/git/attributes"), "* text=auto\n");
    unsupported(rules(&user(home)));
    put(&home.join(".gitconfig"), "");
    put(&home.join(".config/git/attributes"), "*.c filter=x\n");
    unsupported(rules(&user(home)));
}

#[test]
fn every_attributes_file_is_checked_the_system_s_first() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    put(&home.join(".config/git/attributes"), "*.png binary\n");
    assert!(rules(&user(home)).is_ok());
    put(&home.join("etc/gitattributes"), "* text\n");
    unsupported(rules(&user(home)));
}

#[test]
fn a_setting_in_the_xdg_configuration_is_read() {
    let dir = TempDir::new().unwrap();
    put(
        &dir.path().join(".config/git/config"),
        "[core]\n\tautocrlf = true\n",
    );
    unsupported(rules(&user(dir.path())));
}

#[test]
fn an_ignore_rule_of_the_user_outside_the_subset_is_unknown() {
    let dir = TempDir::new().unwrap();
    put(&dir.path().join(".config/git/ignore"), "!keep\n");
    unsupported(rules(&user(dir.path())));
}
