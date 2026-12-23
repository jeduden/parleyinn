use super::*;

fn parse(lines: &[&str]) -> Vec<Event> {
    let mut parser = Parser::default();
    lines
        .iter()
        .filter_map(|line| parser.line(line).unwrap())
        .collect()
}

fn only_call(lines: &[&str]) -> Call {
    match parse(lines).as_slice() {
        [Event::Call(call)] => call.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_is_split_into_its_arguments_and_result() {
    let call = only_call(&[r#"12    openat(AT_FDCWD<\x2f\x61>, "\x62", O_RDONLY) = 3<\x2f\x63>"#]);

    assert_eq!((call.pid, call.name.as_str()), (12, "openat"));
    assert_eq!(annotation(&call.args[0]).unwrap(), "/a");
    assert_eq!(string(&call.args[1]).unwrap(), "b");
    assert_eq!(call.args[2], "O_RDONLY");
    assert!(call.succeeded());
    assert_eq!(call.value(), Some(3));
    assert_eq!(annotation(&call.result).unwrap(), "/c");
}

#[test]
fn a_failed_call_has_not_succeeded() {
    let call = only_call(&[r#"1 access("\x61", R_OK) = -1 ENOENT (No such file)"#]);

    assert!(!call.succeeded());
    assert_eq!(call.value(), None);
}

#[test]
fn brackets_and_arrows_do_not_split_an_argument() {
    let call = only_call(&[r#"1 clone3({flags=CLONE_FS, stack=0x1} => {parent_tid=[2]}, 88) = 2"#]);

    assert_eq!(call.args.len(), 2, "{call:?}");
    assert_eq!(call.args[1], "88");
}

#[test]
fn an_unfinished_call_is_joined_to_its_end() {
    let call = only_call(&[
        "7 wait4(9,  <unfinished ...>",
        "8 --- SIGCHLD {si_signo=SIGCHLD} ---",
        "7 <... wait4 resumed>NULL, 0, NULL) = 9",
    ]);

    assert_eq!(call.args, ["9", "NULL", "0", "NULL"]);
}

#[test]
fn a_thread_that_execs_ends_its_call_under_the_leader() {
    let call = only_call(&[
        r#"9 execve("\x61", [], 0x1 /* 1 var */ <unfinished ...>"#,
        "7 +++ superseded by execve in pid 9 +++",
        "7 <... execve resumed>) = 0",
    ]);

    assert_eq!((call.pid, call.name.as_str()), (7, "execve"));
}

#[test]
fn an_exit_and_a_death_are_read() {
    let events = parse(&["3 +++ exited with 2 +++", "4 +++ killed by SIGKILL +++"]);

    assert_eq!(
        events,
        [
            Event::Exited { pid: 3, status: 2 },
            Event::Killed {
                pid: 4,
                signal: "SIGKILL".to_owned()
            },
        ]
    );
}

#[test]
fn a_line_it_cannot_read_is_an_error() {
    for line in [
        "nonsense",
        "x open() = 0",
        "1 <... open resumed>) = 0",
        "1 +++ exited with x +++",
        "1 +++ something else +++",
        "1 +++ superseded by execve in pid 9 +++",
        "1 open(\"\\x61) = 0",
        "1 open()",
        "1 open(}) = 0",
        "1 open(AT_FDCWD<) = 0",
    ] {
        let read = Parser::default().line(line);

        let why = read.unwrap_err();
        assert!(
            why.starts_with("unreadable trace line of process"),
            "{line}: {why}"
        );
    }
}

#[test]
fn a_string_that_is_not_whole_hex_is_refused() {
    for arg in [
        r#""\x6""#,
        r#""é\x6""#,
        r#""abcd""#,
        r#""\xzz""#,
        r#""\xff""#,
        r#""\x61"..."#,
        "NULL",
    ] {
        assert_eq!(string(arg), None, "{arg}");
    }
}

#[test]
fn a_line_that_completes_no_call_is_no_event() {
    let mut parser = Parser::default();
    for line in [
        "7 --- SIGCHLD {si_signo=SIGCHLD} ---",
        "9 execve( <unfinished ...>",
        "7 +++ superseded by execve in pid 9 +++",
        "8 wait4(9,  <unfinished ...>",
    ] {
        assert_eq!(parser.line(line), Ok(None), "{line}");
    }
}

#[test]
fn a_call_that_never_returned_has_not_succeeded() {
    let call = only_call(&["1 exit_group(0) = ?"]);

    assert!(!call.succeeded());
    assert_eq!(call.value(), None);
}

#[test]
fn a_malformed_line_is_an_error_that_holds_no_argument() {
    for line in [
        "1 <... open>) = 0",
        "1 +++ exited with 0",
        "1 exit_group",
        "1 sendto(3, \"secret",
    ] {
        let why = Parser::default().line(line).unwrap_err();

        assert!(!why.contains("secret"), "{why}");
        assert!(
            why.starts_with("unreadable trace line of process 1"),
            "{why}"
        );
    }
}
