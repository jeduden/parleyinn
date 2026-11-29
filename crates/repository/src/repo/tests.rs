use std::fs;

use testkit::TempDir;

#[cfg(target_os = "linux")]
use super::check_worktree_config;
use super::{Repo, check_config, settings, unquote};
use crate::Error;

fn unsupported_format(text: &str) -> bool {
    matches!(check_config(text), Err(Error::UnsupportedObjectFormat))
}

#[test]
fn a_sha1_repository_passes() {
    for text in [
        "",
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
        "[extensions]\n\tobjectformat = sha1\n",
        "[extensions]\nobjectFormat = SHA1\n",
    ] {
        assert!(check_config(text).is_ok(), "{text:?}");
    }
}

#[test]
fn a_sha256_repository_is_unsupported() {
    for text in [
        "[extensions]\n\tobjectformat = sha256\n",
        "[extensions]\n\tobjectFormat = SHA256\n",
        "[core]\n\tbare = true\n[extensions]\n\tobjectformat=sha256\n",
        "[extensions]\n\tobjectformat = \"sha256\"\n",
        "[extensions] objectformat = sha256\n",
        "[ Extensions ]\n  objectformat   =   sha256   \n",
        "[extensions]\n\tobjectformat = sha256 # the new hash\n",
        "[extensions]\n\tobjectformat = sha3\n",
    ] {
        assert!(unsupported_format(text), "{text:?}");
    }
}

#[test]
fn an_object_format_outside_the_extensions_section_is_not_the_repositorys() {
    for text in [
        "[core]\n\tobjectformat = sha256\n",
        "[remote \"o\"]\n\tobjectformat = sha256\n",
        "# [extensions]\n[core]\n\tobjectformat = sha256\n",
        "[extensions]\n[core]\n\tobjectformat = sha256\n",
        "; objectformat = sha256\n",
    ] {
        assert!(check_config(text).is_ok(), "{text:?}");
    }
}

#[test]
fn reftable_storage_is_unsupported() {
    let result = check_config("[extensions]\n\trefstorage = reftable\n");
    assert!(matches!(result, Err(Error::Unsupported(_))));
    assert!(check_config("[extensions]\n\trefstorage = files\n").is_ok());
}

#[test]
fn a_repository_is_opened_where_it_is() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("config"), "[core]\n\tbare = false\n").unwrap();
    let repo = Repo::open(dir.path()).unwrap();
    assert_eq!(repo.head_dir, dir.path());
    assert_eq!(repo.common_dir, dir.path());
    assert_eq!(repo.objects_dir(), dir.path().join("objects"));
}

#[test]
fn a_repository_without_a_configuration_is_opened() {
    let dir = TempDir::new().unwrap();
    assert!(Repo::open(dir.path()).is_ok());
}

#[test]
fn a_directory_that_is_not_there_is_an_io_error() {
    let dir = TempDir::new().unwrap();
    let result = Repo::open(&dir.path().join("none"));
    assert!(matches!(result, Err(Error::Io { .. })));
}

#[test]
fn a_sha256_configuration_stops_the_open() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("config"),
        "[extensions]\nobjectformat = sha256\n",
    )
    .unwrap();
    assert!(matches!(
        Repo::open(dir.path()),
        Err(Error::UnsupportedObjectFormat)
    ));
}

#[test]
fn a_configuration_too_large_to_be_one_is_refused() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("config"), vec![b'#'; 2 << 20]).unwrap();
    assert!(matches!(Repo::open(dir.path()), Err(Error::TooLarge(_))));
}

#[test]
fn a_linked_worktree_shares_the_repositorys_objects_and_configuration() {
    let dir = TempDir::new().unwrap();
    let common = dir.path().join("repo.git");
    let linked = common.join("worktrees").join("w");
    fs::create_dir_all(&linked).unwrap();
    fs::write(linked.join("commondir"), "../..\n").unwrap();
    fs::write(
        common.join("config"),
        "[extensions]\nobjectformat = sha256\n",
    )
    .unwrap();
    assert!(matches!(
        Repo::open(&linked),
        Err(Error::UnsupportedObjectFormat)
    ));
    fs::write(common.join("config"), "").unwrap();
    let repo = Repo::open(&linked).unwrap();
    assert_eq!(repo.head_dir, linked);
    let common = fs::canonicalize(&common).unwrap();
    assert_eq!(repo.common_dir, common);
    assert_eq!(repo.objects_dir(), common.join("objects"));
}

fn unsupported<T>(result: Result<T, Error>) -> bool {
    matches!(result, Err(Error::Unsupported(_)))
}

#[test]
fn a_common_directory_that_is_not_above_the_git_directory_is_refused() {
    let dir = TempDir::new().unwrap();
    let other = dir.path().join("other");
    let linked = dir.path().join("linked");
    fs::create_dir_all(&other).unwrap();
    fs::create_dir_all(linked.join("below")).unwrap();
    for target in [
        format!("{}\n", other.display()),
        "../other\n".to_owned(),
        "below\n".to_owned(),
        "/etc\n".to_owned(),
    ] {
        fs::write(linked.join("commondir"), &target).unwrap();
        assert!(unsupported(Repo::open(&linked)), "{target:?}");
    }
}

#[test]
fn a_common_directory_that_is_the_git_directory_or_above_it_is_read() {
    let dir = TempDir::new().unwrap();
    let real = fs::canonicalize(dir.path()).unwrap();
    let linked = real.join("main/worktrees/w");
    fs::create_dir_all(&linked).unwrap();
    for (target, expected) in [
        (".", linked.clone()),
        ("", linked.clone()),
        ("..", real.join("main/worktrees")),
        ("../..", real.join("main")),
        ("../../..", real.clone()),
    ] {
        fs::write(linked.join("commondir"), format!("{target}\n")).unwrap();
        assert_eq!(
            Repo::open(&linked).unwrap().common_dir,
            expected,
            "{target}"
        );
    }
}

#[test]
fn a_common_directory_that_is_not_there_is_an_io_error() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("commondir"), "../gone\n").unwrap();
    assert!(matches!(Repo::open(dir.path()), Err(Error::Io { .. })));
}

#[test]
fn a_common_directory_that_is_a_file_is_refused() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("commondir"), "file\n").unwrap();
    fs::write(dir.path().join("file"), "x").unwrap();
    assert!(unsupported(Repo::open(dir.path())));
}

#[test]
fn a_key_with_no_value_holds_true_and_comments_hold_nothing() {
    let found = settings("[Core]\n\tBare\n# a = b\n; c\n[x] y = \"Z\" ; note\n");
    let expected = [("core", "bare", "true"), ("x", "y", "Z")]
        .map(|(s, k, v)| (s.to_owned(), k.to_owned(), v.to_owned()));
    assert_eq!(found, expected);
}

#[test]
fn a_comment_starts_outside_quotes_only() {
    let text = "[core]\n\tbare # x = y\n\tp = \"/a#b;c\" # note\n\tq = \"say \\\"hi\\\"\\t\\n\\\\\"\n\tr = a\\";
    let found = settings(text);
    let values: Vec<(&str, &str)> = found
        .iter()
        .map(|(_, k, v)| (k.as_str(), v.as_str()))
        .collect();
    let expected = [
        ("bare", "true"),
        ("p", "/a#b;c"),
        ("q", "say \"hi\"\t\n\\"),
        ("r", "a"),
    ];
    assert_eq!(values, expected);
}

#[test]
fn a_line_ending_in_a_backslash_goes_on_in_the_next_but_a_comment_does_not() {
    let text = "[core]\n\tautocrlf = \\\ntrue\n\tp = a\\\\\n# x \\\n\tbare = no\n";
    let found = settings(text);
    let values: Vec<(&str, &str)> = found
        .iter()
        .map(|(_, k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(values, [("autocrlf", "true"), ("p", "a\\"), ("bare", "no")]);
}

#[test]
fn a_comment_after_a_quote_that_goes_on_ends_the_line() {
    let text = "[core]\n\tp = \"x\\\ny\" # c \\\n\tautocrlf = true\n";
    let keys: Vec<String> = settings(text).into_iter().map(|(_, k, _)| k).collect();
    assert_eq!(keys, ["p", "autocrlf"]);
}

#[test]
fn a_quote_left_open_at_the_end_of_a_line_does_not_reach_the_next() {
    let text = "[core]\n\tp = \"x\\\ny\n\tb = x # c \\\n[extensions]\n\tobjectformat = sha256\n";
    let keys: Vec<(String, String)> = settings(text).into_iter().map(|(s, k, _)| (s, k)).collect();
    let expected = [("core", "p"), ("core", "b"), ("extensions", "objectformat")]
        .map(|(s, k)| (s.to_owned(), k.to_owned()));
    assert_eq!(keys, expected);
    assert!(unsupported_format(text));
}

#[test]
fn many_lines_that_go_on_are_read_in_linear_time() {
    let text = format!("[core]\n\tp = {}x\n", "a\\\n".repeat(200_000));
    let found = settings(&text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].2.len(), 200_001);
}

#[cfg(target_os = "linux")]
#[test]
fn a_plain_configuration_leaves_a_worktree_match_decidable() {
    let text = "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\tbare = False\n\
                \tignorecase = true\n\tautocrlf = false\n[remote \"origin\"]\n\turl = x\n";
    assert!(check_worktree_config(text).is_ok());
    for falsy in ["no", "off", "0", "", "FALSE"] {
        let text = format!("[core]\n\tautocrlf = {falsy}\n\tsparseCheckout = {falsy}\n");
        assert!(check_worktree_config(&text).is_ok(), "{falsy:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_setting_that_hides_what_git_compares_leaves_it_undecided() {
    for text in [
        "[core]\n\tautocrlf = input\n",
        "[core]\n\tautocrlf\n",
        "[core]\n\tbare = true\n",
        "[core]\n\tsparseCheckout = true\n",
        "[core]\n\texcludesFile = ~/.ignore\n",
        "[core]\n\tattributesFile = x\n",
        "[core]\n\tworktree = /elsewhere\n",
        "[extensions]\n\tworktreeConfig = true\n",
        "[include]\n\tpath = more\n",
        "[includeIf \"onbranch:x\"]\n\tpath = more\n",
    ] {
        assert!(unsupported(check_worktree_config(text)), "{text:?}");
    }
}

#[test]
fn a_value_ending_in_a_lone_backslash_drops_it() {
    assert_eq!(unquote(r#" "a\tb" c\"#), "a\tb c");
}
