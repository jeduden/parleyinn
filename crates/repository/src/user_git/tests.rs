use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use testkit::TempDir;

use super::{UserGit, rules};
use crate::Error;
use crate::ignore::parse;

/// The user files `standard` names below a temporary home, none there.
fn user(home: &Path) -> UserGit {
    let mut user = UserGit::standard(home, None);
    user.config.retain(|path| path.starts_with(home));
    user.attributes.retain(|path| path.starts_with(home));
    user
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
    let user = UserGit::standard(home, None);
    let config = [
        "/etc/gitconfig",
        "/home/u/.config/git/config",
        "/home/u/.gitconfig",
    ];
    assert_eq!(user.config, config.map(PathBuf::from));
    assert_eq!(user.ignore, Some(home.join(".config/git/ignore")));
    let attributes = ["/etc/gitattributes", "/home/u/.config/git/attributes"];
    assert_eq!(user.attributes, attributes.map(PathBuf::from));
    let xdg = UserGit::standard(home, Some(Path::new("/x")));
    assert_eq!(xdg.config[1], Path::new("/x/git/config"));
    assert_eq!(xdg.ignore, Some(PathBuf::from("/x/git/ignore")));
    let relative = UserGit::standard(home, Some(Path::new("x")));
    assert_eq!(relative, user);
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
    assert!(rules(&UserGit::default()).unwrap().is_empty());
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
fn every_attributes_file_is_checked_the_system_s_included() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let mut user = user(home);
    user.attributes.insert(0, home.join("system-attributes"));
    put(&home.join(".config/git/attributes"), "*.png binary\n");
    assert!(rules(&user).is_ok());
    put(&home.join("system-attributes"), "* text\n");
    unsupported(rules(&user));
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
