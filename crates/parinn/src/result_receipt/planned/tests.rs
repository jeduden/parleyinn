use super::*;

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\n";

fn planner() -> Planner<'static> {
    Planner::new(
        "scripts/check.sh",
        "/w/checks.txt",
        "scripts/ci-gate.sh",
        None,
    )
    .unwrap()
}

#[test]
fn a_plain_word_holds_no_white_space_and_no_shell_metacharacter() {
    for word in ["a", "scripts/ci-gate.sh", "/w/x-1_2.txt", "v1.0+b,c:d@e%f"] {
        assert!(plain(word), "{word}");
    }
    for word in [
        "", "a b", "a\tb", "a\nb", "a;b", "a|b", "a&b", "$x", "`x`", "a>b", "a<b", "(a)", "a'b",
        "a\"b", "a\\b", "a*", "a?", "[a]", "{a}", "~a", "a=b", "#a", "!a", "é",
    ] {
        assert!(!plain(word), "{word:?}");
    }
}

#[test]
fn a_planner_refuses_a_word_that_is_not_plain_and_names_its_flag() {
    for (script, checks, program, os_user, flag) in [
        ("a b", "c", "r", None, "--script"),
        ("s", "c;d", "r", None, "--checks"),
        ("s", "c", "make test", None, "--program"),
        ("s", "c", "r", Some("ci user"), "--os-user"),
        ("s", "c", "r", Some(""), "--os-user"),
    ] {
        let e = Planner::new(script, checks, program, os_user).unwrap_err();

        assert_eq!(
            e.to_string(),
            format!(
                "{flag} holds white space or a shell metacharacter, so no planned command can name it"
            )
        );
    }
}

#[test]
fn the_planned_command_runs_the_script_with_the_check_s_entry_and_name() {
    let list = CheckList::parse(LIST).unwrap();
    let lint = &list.checks[1];

    let command = planner().command(lint).unwrap();

    assert_eq!(
        command,
        format!(
            "scripts/check.sh --checks /w/checks.txt --entry-digest {} --program scripts/ci-gate.sh lint",
            lint.entry_digest.to_hex()
        )
    );
}

#[test]
fn a_check_whose_name_is_not_plain_has_no_planned_command() {
    let list = CheckList::parse(b"a$(x)|y\n").unwrap();

    let e = planner().command(&list.checks[0]).unwrap_err();

    assert_eq!(
        e.to_string(),
        "check \"a$(x)\" holds white space or a shell metacharacter, so no planned command can name it"
    );
    assert!(plan(&list, &planner()).is_err());
}

#[test]
fn the_plan_names_the_list_and_each_check_with_its_planned_command() {
    let list = CheckList::parse(LIST).unwrap();

    let plan = plan(&list, &planner()).unwrap();

    assert_eq!(plan["list_digest"], list.digest.to_hex());
    assert_eq!(plan["checks"].as_array().unwrap().len(), 2);
    let fmt = &plan["checks"][0];
    assert_eq!(fmt["name"], "fmt");
    assert_eq!(fmt["entry_digest"], list.checks[0].entry_digest.to_hex());
    assert_eq!(fmt["command"], planner().command(&list.checks[0]).unwrap());
}

#[test]
fn a_named_os_user_runs_the_check_confined_in_the_planned_command() {
    let list = CheckList::parse(LIST).unwrap();
    let planner = Planner::new("check.sh", "c.txt", "gate.sh", Some("checker")).unwrap();

    let command = planner.command(&list.checks[0]).unwrap();

    assert_eq!(
        command,
        format!(
            "check.sh --checks c.txt --entry-digest {} --os-user checker --program gate.sh fmt",
            list.checks[0].entry_digest.to_hex()
        )
    );
}
