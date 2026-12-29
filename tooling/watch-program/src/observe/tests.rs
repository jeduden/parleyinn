use super::*;
use crate::trace::Parser;

/// `"text"` as `-xx` writes it.
fn x(text: &str) -> String {
    let hex: String = text.bytes().map(|b| format!("\\x{b:02x}")).collect();
    format!("\"{hex}\"")
}

fn fd(path: &str) -> String {
    let hex = x(path);
    format!("<{}>", &hex[1..hex.len() - 1])
}

/// An open of `name` that gave a descriptor of `real`.
fn opens(name: &str, flags: &str, real: &str) -> String {
    format!("1 open({}, {flags}) = 4{}", x(name), fd(real))
}

fn observe(lines: &[String]) -> Accesses {
    let mut parser = Parser::default();
    let events: Vec<Event> = lines
        .iter()
        .filter_map(|line| parser.line(line).unwrap())
        .collect();
    Accesses::of(&events, "/w")
}

fn reasons(accesses: &Accesses) -> Vec<Reason> {
    accesses.not_stored.iter().map(|n| n.reason).collect()
}

#[test]
fn a_relative_name_is_read_in_the_processes_folder() {
    let seen = observe(&[
        format!("1 chdir({}) = 0", x("a")),
        format!("1 stat({}, {{}}) = 0", x("f")),
        format!("1 chdir({}) = -1 ENOENT (no)", x("gone")),
        format!("1 stat({}, {{}}) = 0", x("g")),
        format!("1 fchdir(3{}) = 0", fd("/z")),
        "1 fchdir(4<\\x2f\\x79>) = -1 EBADF (no)".to_owned(),
        format!("1 stat({}, {{}}) = 0", x("h")),
    ]);

    for name in ["/w/a", "/w/a/f", "/w/a/g", "/z/h"] {
        assert_eq!(seen.names[name], Some(true), "{name}: {seen:?}");
    }
    assert_eq!(seen.names["/w/a/gone"], Some(false));
}

#[test]
fn a_child_stands_where_its_parent_does_and_a_thread_shares_it() {
    let seen = observe(&[
        format!("1 chdir({}) = 0", x("/p")),
        // The child's first line comes before the parent's clone ends.
        "1 vfork( <unfinished ...>".to_owned(),
        format!("2 chdir({}) = 0", x("c")),
        "1 <... vfork resumed>) = 2".to_owned(),
        "1 clone3({flags=CLONE_VM|CLONE_FS}, 88) = 3".to_owned(),
        format!("3 chdir({}) = 0", x("t")),
        format!("1 stat({}, {{}}) = 0", x("f")),
        format!("2 stat({}, {{}}) = 0", x("f")),
        format!("9 stat({}, {{}}) = 0", x("lost")),
    ]);

    for name in ["/p/t/f", "/p/c/f", "/w/lost"] {
        assert_eq!(seen.names[name], Some(true), "{name}: {seen:?}");
    }
}

#[test]
fn a_call_that_failed_to_clone_adds_no_child() {
    let seen = observe(&[
        "1 fork() = -1 EAGAIN (no)".to_owned(),
        format!("2 stat({}, {{}}) = 0", x("f")),
    ]);

    let details: Vec<&str> = seen.not_stored.iter().map(|n| n.detail.as_str()).collect();
    assert_eq!(details, ["process 2"]);
}

#[test]
fn a_descriptor_is_the_base_of_its_name() {
    let seen = observe(&[
        format!("1 openat(3{}, {}, O_RDONLY) = 4", fd("/d"), x("f")),
        format!(
            "1 newfstatat(3{}, {}, 0x1, AT_EMPTY_PATH) = 0",
            fd("/d/e"),
            x("")
        ),
        format!(
            "1 newfstatat(5{}, {}, 0x1, AT_EMPTY_PATH) = 0",
            fd("pipe:[1]"),
            x("")
        ),
        format!("1 utimensat(3{}, NULL, 0x1, 0) = 0", fd("/d")),
    ]);

    assert_eq!(seen.opened.iter().collect::<Vec<_>>(), ["/d/f"]);
    assert_eq!(seen.names.keys().collect::<Vec<_>>(), ["/d/e", "/d/f"]);
}

#[test]
fn an_absolute_name_is_seen_whatever_the_descriptor_beside_it_is() {
    let pipe = fd("pipe:[1]");
    let seen = observe(&[
        format!("1 openat(5{pipe}, {}, O_RDONLY) = 6", x("/d/f")),
        format!("1 openat(5{pipe}, {}, O_RDONLY) = -1 ENOTDIR (no)", x("g")),
    ]);

    assert_eq!(seen.opened.iter().collect::<Vec<_>>(), ["/d/f"]);
    assert_eq!(seen.names.keys().collect::<Vec<_>>(), ["/d/f"]);
}

#[test]
fn only_an_open_that_can_read_counts_as_opened() {
    let open =
        |name: &str, flags: &str, result: &str| format!("1 open({}, {flags}) = {result}", x(name));
    let seen = observe(&[
        open("/r", "O_RDWR|O_CREAT", "3"),
        open("/w1", "O_WRONLY|O_APPEND", "3"),
        open("/d", "O_RDONLY|O_DIRECTORY", "3"),
        open("/p", "O_PATH", "3"),
        open("/t", "O_RDWR|O_TMPFILE", "3"),
        open("/no", "O_RDONLY", "-1 ENOENT (no)"),
        open("/refused", "O_RDONLY", "-1 EACCES (no)"),
        open("/x", "O_WRONLY|O_CREAT|O_EXCL", "-1 EEXIST (no)"),
    ]);

    assert_eq!(seen.opened.iter().collect::<Vec<_>>(), ["/r"]);
    assert_eq!(seen.names["/no"], Some(false));
    assert_eq!(seen.names["/refused"], None);
    assert_eq!(seen.names["/x"], Some(true));
    assert!(seen.outputs.is_empty());
    assert_eq!(seen.written.iter().collect::<Vec<_>>(), ["/w1"]);
}

#[test]
fn what_the_check_makes_before_reading_it_is_its_output() {
    let seen = observe(&[
        format!(
            "1 openat(AT_FDCWD{}, {}, O_WRONLY|O_CREAT|O_TRUNC, 0666) = 3",
            fd("/w"),
            x("new")
        ),
        format!("1 stat({}, 0x1) = -1 ENOENT (no)", x("dir")),
        format!("1 mkdir({}, 0777) = 0", x("dir")),
        format!("1 stat({}, {{}}) = 0", x("in")),
        format!("1 open({}, O_WRONLY|O_TRUNC) = 3", x("in")),
        format!("1 mkdir({}, 0777) = -1 EEXIST (no)", x("old")),
        format!("1 rename({}, {}) = 0", x("new"), x("sub/moved")),
        format!("1 unlink({}) = 0", x("gone/f")),
        format!("1 unlink({}) = -1 ENOENT (no)", x("never")),
    ]);

    assert_eq!(
        seen.outputs.iter().collect::<Vec<_>>(),
        ["/w/dir", "/w/new", "/w/sub/moved"]
    );
    assert_eq!(seen.written.iter().collect::<Vec<_>>(), ["/w/in", "/w/new"]);
    assert_eq!(
        seen.changed.iter().collect::<Vec<_>>(),
        ["/w", "/w/gone", "/w/sub"]
    );
    assert_eq!(seen.names["/w/dir"], Some(false));
    assert_eq!(seen.names["/w/old"], Some(true));
}

#[test]
fn a_started_program_and_a_listed_folder_are_noted() {
    let seen = observe(&[
        format!("1 execve({}, [], 0x1) = 0", x("/bin/a")),
        format!("1 execve({}, [], 0x1) = -1 ENOENT (no)", x("/bin/b")),
        format!("1 getdents64(3{}, 0x1, 32768) = 24", fd("/l")),
        format!("1 getdents64(3{}, 0x1, 32768) = -1 ENOTDIR (no)", fd("/m")),
    ]);

    assert_eq!(seen.programs.iter().collect::<Vec<_>>(), ["/bin/a"]);
    assert_eq!(seen.listed.iter().collect::<Vec<_>>(), ["/l"]);
}

#[test]
fn a_message_to_an_address_is_a_service_call() {
    let unix = "{sa_family=AF_UNIX, sun_path=\"\"}";
    let seen = observe(&[
        format!("1 connect(3, {unix}, 9) = -1 ENOENT (no)"),
        "1 connect(3, {sa_family=AF_NETLINK}, 12) = 0".to_owned(),
        "1 sendto(3, \"\", 0, 0, NULL, 0) = 0".to_owned(),
    ]);
    assert_eq!(reasons(&seen), []);

    let seen =
        observe(&["1 connect(3, {sa_family=AF_INET6}, 28) = -1 EINPROGRESS (now)".to_owned()]);
    assert_eq!(reasons(&seen), [Reason::ServiceCall]);
}

#[test]
fn what_tracking_cannot_follow_is_refused() {
    for (line, reason) in [
        (
            "1 ptrace(PTRACE_TRACEME) = -1 EPERM (no)",
            Reason::TracedItself,
        ),
        ("1 io_uring_setup(4, {}) = 3", Reason::IoUring),
        ("1 open_by_handle_at(3, {}, 0) = 4", Reason::HandleOpen),
        ("1 chroot(\"\") = 0", Reason::TraceUnreadable),
        ("1 open() = 0", Reason::TraceUnreadable),
        ("1 openat(3) = 0", Reason::TraceUnreadable),
        ("1 open(0x1, O_RDONLY) = 0", Reason::TraceUnreadable),
        ("1 getdents64(3, 0x1, 1) = 0", Reason::TraceUnreadable),
        ("1 fchdir(3) = 0", Reason::TraceUnreadable),
    ] {
        let seen = observe(&[line.to_owned()]);

        assert_eq!(reasons(&seen), [reason], "{line}");
    }
    let refused = observe(&[
        "1 io_uring_setup(4, {}) = -1 ENOSYS (no)".to_owned(),
        "1 open_by_handle_at(3, {}, 0) = -1 EPERM (no)".to_owned(),
    ]);
    assert_eq!(reasons(&refused), []);
}

#[test]
fn a_name_is_made_absolute_and_has_a_holder() {
    assert_eq!(absolute("/a", "b"), "/a/b");
    assert_eq!(absolute("/", "b"), "/b");
    assert_eq!(absolute("/a", "/b"), "/b");
    assert_eq!(absolute("/a", ""), "/a");
    assert_eq!(holder("/a/b"), "/a");
    assert_eq!(holder("/a"), "/");
    assert_eq!(holder("/"), "/");
}

#[test]
fn a_child_stands_where_its_parent_stood_at_the_clone() {
    let seen = observe(&[
        format!("1 chdir({}) = 0", x("/p")),
        "1 fork() = 2".to_owned(),
        // The parent moves on before the child's first line.
        format!("1 chdir({}) = 0", x("/q")),
        format!("2 stat({}, {{}}) = 0", x("f")),
    ]);

    assert!(seen.names.contains_key("/p/f"), "{seen:?}");
    assert!(!seen.names.contains_key("/q/f"), "{seen:?}");
}

#[test]
fn each_two_path_call_reads_each_name_in_its_own_folder() {
    let (a, b) = (fd("/a"), fd("/b"));
    for (line, seen_names, outputs) in [
        (
            format!("1 renameat(3{a}, {}, 4{b}, {}) = 0", x("f"), x("g")),
            &["/a/f"][..],
            &["/b/g"][..],
        ),
        (
            format!("1 renameat2(3{a}, {}, 4{b}, {}, 0) = 0", x("f"), x("g")),
            &["/a/f"],
            &["/b/g"],
        ),
        (
            format!("1 linkat(3{a}, {}, 4{b}, {}, 0) = 0", x("f"), x("g")),
            &["/a/f", "/b/g"],
            &["/b/g"],
        ),
        (
            format!("1 link({}, {}) = 0", x("/a/f"), x("/b/g")),
            &["/a/f", "/b/g"],
            &["/b/g"],
        ),
        (
            format!("1 symlinkat({}, 4{b}, {}) = 0", x("t"), x("g")),
            &["/b/g"],
            &["/b/g"],
        ),
        (
            format!("1 symlink({}, {}) = 0", x("t"), x("/b/g")),
            &["/b/g"],
            &["/b/g"],
        ),
    ] {
        let seen = observe(std::slice::from_ref(&line));

        assert_eq!(seen.names.keys().collect::<Vec<_>>(), seen_names, "{line}");
        assert_eq!(seen.outputs.iter().collect::<Vec<_>>(), outputs, "{line}");
    }
}

#[test]
fn the_first_use_of_a_name_says_whether_it_was_there() {
    let seen = observe(&[
        format!("1 stat({}, 0x1) = -1 ENOENT (no)", x("late")),
        format!("1 stat({}, {{}}) = 0", x("late")),
        format!("1 stat({}, {{}}) = 0", x("gone")),
        format!("1 stat({}, 0x1) = -1 ENOENT (no)", x("gone")),
    ]);

    assert_eq!(seen.names["/w/late"], Some(false));
    assert_eq!(seen.names["/w/gone"], Some(true));
}

#[test]
fn an_open_that_may_create_says_nothing_of_what_it_found() {
    let seen = observe(&[
        format!(
            "1 openat(AT_FDCWD{}, {}, O_RDWR|O_CREAT, 0666) = 3",
            fd("/w"),
            x("new")
        ),
        format!("1 stat({}, {{}}) = 0", x("new")),
        format!("1 stat({}, {{}}) = 0", x("known")),
        format!(
            "1 openat(AT_FDCWD{}, {}, O_WRONLY|O_CREAT, 0666) = 4",
            fd("/w"),
            x("known")
        ),
        format!("1 stat({}, {{}}) = -1 ENOENT (no)", x("absent")),
        format!(
            "1 openat(AT_FDCWD{}, {}, O_RDWR|O_CREAT, 0666) = 5",
            fd("/w"),
            x("absent")
        ),
    ]);

    assert_eq!(seen.names["/w/new"], None, "{seen:?}");
    assert!(seen.unsure.contains("/w/new"));
    assert!(seen.opened.contains("/w/new"));
    assert_eq!(seen.names["/w/known"], Some(true));
    assert!(!seen.unsure.contains("/w/known"));
    assert!(seen.outputs.contains("/w/absent"));
    assert!(!seen.unsure.contains("/w/absent"));
}

#[test]
fn a_name_that_may_have_been_made_and_is_then_removed_or_replaced_is_refused() {
    for after in [
        format!("1 unlink({}) = 0", x("new")),
        format!("1 rename({}, {}) = 0", x("other"), x("new")),
    ] {
        let seen = observe(&[
            format!(
                "1 openat(AT_FDCWD{}, {}, O_RDWR|O_CREAT, 0666) = 3",
                fd("/w"),
                x("new")
            ),
            after.clone(),
        ]);

        assert_eq!(reasons(&seen), [Reason::TraceUnreadable], "{after}");
    }
}

#[test]
fn a_message_to_any_other_family_is_a_service_call() {
    for family in ["AF_VSOCK", "0x99 /* AF_??? */"] {
        let got = observe(&[format!("1 connect(3, {{sa_family={family}}}, 16) = 0")]);

        assert_eq!(reasons(&got), [Reason::ServiceCall], "{family}");
    }
    let got = observe(&["1 connect(3, {sa_family=AF_UNSPEC}, 16) = 0".to_owned()]);
    assert!(got.not_stored.is_empty());
}

fn details(accesses: &Accesses) -> Vec<&str> {
    accesses
        .not_stored
        .iter()
        .map(|n| n.detail.as_str())
        .collect()
}

#[test]
fn any_address_but_the_kernels_own_is_a_service_call() {
    let unix = format!("{{sa_family=AF_UNIX, sun_path={}}}", x("/run/s"));
    for line in [
        format!("1 bind(3, {unix}, 8) = 0"),
        "1 bind(3, {sa_family=AF_INET, sin_port=htons(0)}, 16) = 0".to_owned(),
        format!("1 connect(3, {unix}, 8) = -1 ECONNREFUSED (no)"),
        "1 connect(3, {sa_family=AF_INET6}, 28) = -1 ENETUNREACH (no)".to_owned(),
        format!(
            "1 connect(3, {{sa_family=AF_UNIX, sun_path=@{}}}, 8) = -1 ENOENT (no)",
            x("a")
        ),
    ] {
        let seen = observe(std::slice::from_ref(&line));

        assert_eq!(reasons(&seen), [Reason::ServiceCall], "{line}");
    }
    for line in [
        "1 bind(3, {sa_family=AF_NETLINK, nl_pid=0}, 12) = 0",
        "1 connect(3, {sa_family=AF_UNSPEC}, 16) = 0",
        "1 sendto(3, \"\\x61\", 1, 0, NULL, 0) = 1",
    ] {
        assert_eq!(reasons(&observe(&[line.to_owned()])), [], "{line}");
    }
    let unread = observe(&["1 connect(3, 0x10, 16) = -1 EFAULT (no)".to_owned()]);
    assert_eq!(reasons(&unread), [Reason::TraceUnreadable]);
}

#[test]
fn a_socket_nothing_has_is_an_absent_name() {
    let seen = observe(&[format!(
        "1 connect(3, {{sa_family=AF_UNIX, sun_path={}}}, 8) = -1 ENOENT (no)",
        x("/run/none")
    )]);

    assert_eq!(reasons(&seen), []);
    assert_eq!(seen.names["/run/none"], Some(false));
}

#[test]
fn a_refusal_names_the_call_and_the_address_or_path_alone() {
    let secret = x("secret");
    let seen = observe(&[
        format!(
            "1 sendto(3, {secret}, 6, 0, {{sa_family=AF_UNIX, sun_path={}}}, 8) = 6",
            x("/run/s")
        ),
        format!("1 sendmsg(3, {{msg_name={{sa_family=AF_INET}}, msg_iov=[{secret}]}}, 0) = 6"),
        format!("1 ptrace(PTRACE_PEEKDATA, 2, {secret}) = 0"),
        format!("1 newsyscall({secret}) = 0"),
        format!(
            "1 openat(AT_FDCWD, {}, O_WRONLY|O_CREAT, 0600) = 3",
            x("/w/n")
        ),
        format!("1 unlink({}) = 0", x("/w/n")),
    ]);

    assert_eq!(
        details(&seen),
        [
            "sendmsg AF_INET",
            "sendto AF_UNIX /run/s",
            "ptrace",
            "newsyscall",
            "unlink /w/n",
        ]
    );
}

#[test]
fn a_descriptor_that_cannot_be_told_is_no_folder() {
    for base in ["3", "3<\\xzz>", "AT_FDCWD<\\x2>"] {
        let seen = observe(&[format!("1 openat({base}, {}, O_RDONLY) = 4", x("f"))]);

        assert_eq!(reasons(&seen), [Reason::TraceUnreadable], "{base}");
        assert!(seen.opened.is_empty(), "{base}");
    }
    let bare = observe(&[format!("1 openat(AT_FDCWD, {}, O_RDONLY) = 4", x("f"))]);
    assert!(bare.opened.contains("/w/f"));
}

#[test]
fn a_process_no_call_started_is_refused() {
    let seen = observe(&[
        "1 getcwd(\"\", 1) = 1".to_owned(),
        format!("9 stat({}, {{}}) = 0", x("lost")),
    ]);

    assert_eq!(reasons(&seen), [Reason::TraceUnreadable]);
    assert_eq!(details(&seen), ["process 9"]);
}

#[test]
fn a_signal_to_a_process_outside_the_check_is_refused() {
    let own = observe(&[
        "1 clone3({flags=0}, 88) = 2".to_owned(),
        "1 kill(2, SIGTERM) = 0".to_owned(),
        "2 tgkill(2, 2, SIGABRT) = 0".to_owned(),
        "1 kill(-2, 0) = 0".to_owned(),
        "1 kill(0, SIGINT) = 0".to_owned(),
    ]);
    assert_eq!(reasons(&own), []);

    for line in [
        "1 kill(77, 0) = -1 ESRCH (no)",
        "1 kill(-1, SIGTERM) = 0",
        // Cut to 32 bits this would be the check's own process 1.
        "1 kill(4294967297, 0) = 0",
    ] {
        let seen = observe(&[line.to_owned()]);

        assert_eq!(reasons(&seen), [Reason::ServiceCall], "{line}");
    }
}

#[test]
fn a_call_that_names_no_file_is_passed_over() {
    let seen = observe(&[
        "1 getcwd(\"\", 1) = 1".to_owned(),
        "1 umask(022) = 18".to_owned(),
        "1 exit_group(0) = ?".to_owned(),
    ]);

    assert_eq!(reasons(&seen), []);
    assert!(seen.names.is_empty());
}

#[test]
fn a_name_already_found_is_no_output_when_renamed_over() {
    let seen = observe(&[
        format!("1 stat({}, {{}}) = 0", x("in")),
        format!("1 rename({}, {}) = 0", x("tmp"), x("in")),
    ]);

    assert!(!seen.outputs.contains("/w/in"), "{seen:?}");
}

#[test]
fn each_call_that_makes_or_removes_takes_its_name_from_its_own_argument() {
    let at = |dir: &str| format!("3{}", fd(dir));
    for (line, holder) in [
        (format!("1 unlinkat({}, {}, 0) = 0", at("/d"), x("f")), "/d"),
        (format!("1 rmdir({}) = 0", x("f")), "/w"),
        (
            format!("1 mkdirat({}, {}, 0777) = 0", at("/d"), x("f")),
            "/d",
        ),
        (format!("1 creat({}, 0666) = 3", x("f")), "/w"),
        (
            format!("1 mknodat({}, {}, S_IFIFO) = 0", at("/d"), x("f")),
            "/d",
        ),
    ] {
        let seen = observe(std::slice::from_ref(&line));

        assert!(seen.changed.contains(holder), "{line}: {seen:?}");
        assert!(seen.programs.is_empty(), "{line}");
    }
    let run = observe(&[format!("1 execveat({}, {}, [], 0) = 0", at("/d"), x("p"))]);

    assert!(run.programs.contains("/d/p"), "{run:?}");
    assert!(run.changed.is_empty(), "{run:?}");
}

#[test]
fn only_a_call_that_needs_a_free_name_says_the_name_was_free() {
    for (line, there) in [
        (
            format!(
                "1 openat(AT_FDCWD, {}, O_WRONLY|O_CREAT|O_EXCL) = 3",
                x("f")
            ),
            Some(false),
        ),
        (
            format!(
                "1 openat(AT_FDCWD, {}, O_WRONLY|O_CREAT|O_TRUNC) = 3",
                x("f")
            ),
            None,
        ),
        (format!("1 creat({}, 0666) = 3", x("f")), None),
        (format!("1 rename({}, {}) = 0", x("e"), x("f")), None),
        (format!("1 mkdir({}, 0777) = 0", x("f")), Some(false)),
    ] {
        let seen = observe(std::slice::from_ref(&line));

        assert!(seen.outputs.contains("/w/f"), "{line}");
        assert_eq!(seen.names.get("/w/f").copied().flatten(), there, "{line}");
    }
}

#[test]
fn a_signal_through_a_descriptor_has_no_known_target() {
    let seen = observe(&["1 pidfd_send_signal(3, SIGTERM, NULL, 0) = 0".to_owned()]);

    let reasons: Vec<Reason> = seen.not_stored.iter().map(|n| n.reason).collect();
    assert_eq!(reasons, [Reason::ServiceCall]);
}

#[test]
fn a_name_through_procs_link_to_the_processes_folder_is_read_there() {
    let seen = observe(&[
        format!("1 chdir({}) = 0", x("/proc/self/cwd/a")),
        format!("1 stat({}, 0x1) = -1 ENOENT (no)", x("/proc/self/cwd/f")),
        format!("1 unlink({}) = 0", x("/proc/self/root/d/g")),
    ]);

    let there: Vec<_> = seen.names.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    assert_eq!(
        there,
        [
            ("/d/g", Some(true)),
            ("/w/a", Some(true)),
            ("/w/a/f", Some(false))
        ]
    );
}

#[test]
fn a_file_opened_through_a_descriptors_own_link_has_its_real_name() {
    let seen = observe(&[
        opens("/proc/self/fd/3", "O_RDONLY", "/w/f"),
        opens("/dev/fd/4", "O_RDWR|O_CREAT", "/z/g"),
        opens("/proc/7/cwd", "O_RDONLY|O_DIRECTORY", "/y"),
    ]);

    assert_eq!(seen.opened.iter().collect::<Vec<_>>(), ["/w/f", "/z/g"]);
    assert_eq!(
        seen.names.keys().collect::<Vec<_>>(),
        ["/w/f", "/y", "/z/g"]
    );
    assert_eq!(reasons(&seen), []);
}

#[test]
fn a_descriptors_own_link_to_no_file_keeps_its_name() {
    for real in ["pipe:[1]", "/dev/null", "/proc/7/maps"] {
        let seen = observe(&[opens("/dev/stdin", "O_RDONLY", real)]);

        assert_eq!(seen.opened.iter().collect::<Vec<_>>(), ["/dev/stdin"]);
        assert_eq!(seen.names.keys().collect::<Vec<_>>(), ["/dev/stdin"]);
    }
}

#[test]
fn what_is_written_to_an_output_stream_is_not_named_by_the_callers_file() {
    let seen = observe(&[opens("/dev/stderr", "O_WRONLY|O_APPEND", "/z/log")]);

    assert_eq!(seen.written.iter().collect::<Vec<_>>(), ["/dev/stderr"]);
    assert_eq!(seen.names.keys().collect::<Vec<_>>(), ["/dev/stderr"]);
}

#[test]
fn an_open_of_a_link_the_trace_does_not_name_is_refused() {
    let seen = observe(&[format!("1 open({}, O_RDONLY) = 4", x("/proc/self/fd/3"))]);

    assert_eq!(reasons(&seen), [Reason::TraceUnreadable]);
    assert_eq!(details(&seen), ["open /proc/self/fd/3"]);
}

#[test]
fn a_descriptors_own_link_that_is_not_there_is_an_absent_name() {
    let name = "/proc/self/fd/9";
    let seen = observe(&[format!("1 open({}, O_RDONLY) = -1 ENOENT (no)", x(name))]);

    assert_eq!(seen.names[name], Some(false));
    assert_eq!(reasons(&seen), []);
}
