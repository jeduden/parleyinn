use super::{EXECUTABLE, Entry, GITLINK, MAX_PATH, SYMLINK, Stat, valid_path};
use crate::Error;
use crate::fixture::index::{entry_bytes, file, index, index_of};
use crate::sha1::Sha1;

/// The entries of `data`, under a deadline that never passes.
fn parse(data: &[u8]) -> Result<Vec<Entry>, Error> {
    super::parse(data, &|| false)
}

fn corrupt<T: std::fmt::Debug>(result: Result<T, Error>) {
    assert!(matches!(result, Err(Error::Corrupt(_))), "{result:?}");
}

fn unsupported<T: std::fmt::Debug>(result: Result<T, Error>) {
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
}

#[test]
fn a_version_2_index_gives_its_entries_with_their_stat() {
    let mut a = file("a.txt", [1; 20]);
    a.stat = Stat {
        ctime: (1, 2),
        mtime: (3, 4),
        dev: 5,
        ino: 6,
        uid: 7,
        gid: 8,
        size: 9,
    };
    let mut link = file("b/link", [2; 20]);
    link.mode = SYMLINK;
    let mut tool = file("b/tool", [3; 20]);
    tool.mode = EXECUTABLE;
    let mut sub = file("c", [4; 20]);
    sub.mode = GITLINK;
    let entries = vec![a, link, tool, sub];
    assert_eq!(parse(&index(&entries)).unwrap(), entries);
}

#[test]
fn an_empty_index_has_no_entries() {
    assert!(parse(&index(&[])).unwrap().is_empty());
}

#[test]
fn a_version_3_index_reads_an_entry_with_no_extended_flag_set() {
    let body = entry_bytes(&file("a", [1; 20]), Some(0), 0);
    assert_eq!(parse(&index_of(3, 1, &body)).unwrap()[0].path, b"a");
}

#[test]
fn skip_worktree_and_intent_to_add_are_refused() {
    for flag in [0x4000, 0x2000] {
        let body = entry_bytes(&file("a", [1; 20]), Some(flag), 0);
        unsupported(parse(&index_of(3, 1, &body)));
    }
}

#[test]
fn an_extended_entry_in_version_2_is_corrupt() {
    let body = entry_bytes(&file("a", [1; 20]), Some(0), 0);
    corrupt(parse(&index_of(2, 1, &body)));
}

#[test]
fn an_unmerged_entry_is_refused() {
    let body = entry_bytes(&file("a", [1; 20]), None, 2);
    unsupported(parse(&index_of(2, 1, &body)));
}

#[test]
fn version_4_and_others_are_refused() {
    unsupported(parse(&index_of(4, 0, &[])));
    unsupported(parse(&index_of(1, 0, &[])));
}

#[test]
fn a_mode_git_does_not_stage_is_refused() {
    let mut odd = file("a", [1; 20]);
    odd.mode = 0o100_664;
    unsupported(parse(&index(&[odd])));
}

#[test]
fn a_bad_checksum_signature_or_length_is_corrupt() {
    let mut data = index(&[file("a", [1; 20])]);
    let last = data.len() - 1;
    data[last] ^= 1;
    corrupt(parse(&data));
    let mut body = b"XIRC".to_vec();
    body.extend([0, 0, 0, 2, 0, 0, 0, 0]);
    let mut sha = Sha1::new();
    sha.update(&body);
    body.extend(sha.finish());
    corrupt(parse(&body));
    corrupt(parse(&[0; 31]));
    corrupt(parse(&[]));
}

#[test]
fn a_count_past_the_entries_is_corrupt() {
    let body = entry_bytes(&file("a", [1; 20]), None, 0);
    corrupt(parse(&index_of(2, 2, &body)));
}

#[test]
fn padding_that_is_not_nul_is_corrupt() {
    let mut body = entry_bytes(&file("a", [1; 20]), None, 0);
    let last = body.len() - 1;
    body[last] = 1;
    corrupt(parse(&index_of(2, 1, &body)));
}

#[test]
fn entries_out_of_order_or_twice_are_corrupt() {
    corrupt(parse(&index(&[file("b", [1; 20]), file("a", [1; 20])])));
    corrupt(parse(&index(&[file("a", [1; 20]), file("a", [1; 20])])));
}

#[test]
fn a_path_that_leaves_the_worktree_or_enters_git_is_corrupt() {
    for path in [
        "../x",
        "a/../../x",
        "/abs",
        "a//b",
        "a/",
        ".",
        ".git/config",
        "a/.GiT/x",
    ] {
        corrupt(parse(&index(&[file(path, [1; 20])])));
    }
}

#[test]
fn a_split_index_s_nameless_entry_is_refused_as_a_split_index() {
    let entry = entry_bytes(&file("", [1; 20]), None, 0);
    let link = [b"link".as_slice(), &0_u32.to_be_bytes()].concat();
    unsupported(parse(&index_of(2, 1, &[entry.clone(), link].concat())));
    corrupt(parse(&index_of(2, 1, &entry)));
}

#[test]
fn valid_paths_stay_below_the_worktree() {
    assert!(valid_path(b"a/b.c/.gitignore"));
    assert!(valid_path(b".github/x"));
    assert!(!valid_path(b""));
    assert!(!valid_path(&vec![b'a'; MAX_PATH + 1]));
}

#[test]
fn a_long_path_runs_to_its_nul() {
    let long = "d/".repeat(2047) + "f";
    let entry = file(&long, [1; 20]);
    assert_eq!(parse(&index(&[entry])).unwrap()[0].path.len(), long.len());
}

#[test]
fn a_long_path_past_the_bound_or_with_no_nul_is_refused() {
    let entry = file(&"a".repeat(MAX_PATH + 1), [1; 20]);
    assert!(matches!(parse(&index(&[entry])), Err(Error::TooLarge(_))));
    let mut body = entry_bytes(&file(&"a".repeat(0xfff), [1; 20]), None, 0);
    body.truncate(62 + 0xfff);
    corrupt(parse(&index_of(2, 1, &body)));
}

#[test]
fn an_optional_extension_is_skipped_and_a_required_one_refused() {
    let entry = entry_bytes(&file("a", [1; 20]), None, 0);
    let tree = [b"TREE".as_slice(), &3_u32.to_be_bytes(), b"xyz"].concat();
    assert_eq!(
        parse(&index_of(2, 1, &[entry.clone(), tree].concat()))
            .unwrap()
            .len(),
        1
    );
    for name in [b"link", b"sdir"] {
        let ext = [name.as_slice(), &0_u32.to_be_bytes()].concat();
        unsupported(parse(&index_of(2, 1, &[entry.clone(), ext].concat())));
    }
    let short = [b"TREE".as_slice(), &9_u32.to_be_bytes(), b"xyz"].concat();
    corrupt(parse(&index_of(2, 1, &[entry.clone(), short].concat())));
    corrupt(parse(&index_of(2, 1, &[entry, b"TR".to_vec()].concat())));
}

#[test]
fn the_deadline_stops_a_parse() {
    let data = index(&[file("a", [1; 20])]);
    assert!(matches!(
        super::parse(&data, &|| true),
        Err(Error::Deadline)
    ));
}
