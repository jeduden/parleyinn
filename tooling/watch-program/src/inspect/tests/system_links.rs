//! Names through the running system's links to what a process uses.

use super::*;
use std::os::fd::AsRawFd;

/// Each way to use `path`, but as a program.
fn uses(path: &str) -> [Accesses; 5] {
    let one = || BTreeSet::from([path.to_owned()]);
    let mut all = std::array::from_fn(|_| Accesses::default());
    all[0].names.insert(path.to_owned(), None);
    all[1].opened = one();
    all[2].written = one();
    all[3].listed = one();
    all[4].outputs = one();
    all
}

#[test]
fn what_only_the_kernel_can_follow_is_refused() {
    let tree = Tree::new();
    symlink("/dev/fd/3", tree.at("w/in")).unwrap();
    for path in [
        "/proc/self/fd/3/f",
        "/proc/7/cwd/f",
        "/proc/self/fd/3/..",
        "/proc/self/../self/fd/3",
        &tree.at("w/in"),
    ] {
        for accesses in uses(path) {
            let used = format!("{accesses:?}");
            let report = tree.inspect(accesses);

            assert_eq!(reasons(&report), [Reason::TraceUnreadable], "{used}");
        }
    }
}

#[test]
fn a_descriptors_own_link_is_not_taken_for_this_programs() {
    let tree = Tree::new();
    fs::create_dir_all(tree.at("other/.git")).unwrap();
    tree.write("other/CACHEDIR.TAG", "");
    let held = fs::File::open(tree.at("other")).unwrap();
    for folder in ["/dev/fd", "/proc/self/fd"] {
        for accesses in uses(&format!("{folder}/{}", held.as_raw_fd())) {
            let used = format!("{accesses:?}");

            assert_eq!(reasons(&tree.inspect(accesses)), [], "{used}");
        }
    }
}
