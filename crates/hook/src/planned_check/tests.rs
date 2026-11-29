use super::*;

const DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// The command `parinn result-receipt plan` gives for the check `name`
/// with the entry digest [`DIGEST`], as the OS user `os_user` when one
/// is named (ENG-42).
fn planned(os_user: Option<&str>, name: &str) -> String {
    let os_user = os_user
        .map(|u| format!(" --os-user {u}"))
        .unwrap_or_default();
    format!(
        "scripts/check.sh --checks .parinn/checks --entry-digest {DIGEST}{os_user} \
         --program /usr/local/bin/run-check {name}"
    )
}

#[test]
fn a_planned_checks_command_names_its_check_and_entry_digest() {
    for os_user in [None, Some("parinn-check")] {
        let command = planned(os_user, "unit-tests");
        assert_eq!(
            PlannedCheck::from_command(&command),
            Some(PlannedCheck {
                script: "scripts/check.sh",
                checks: ".parinn/checks",
                entry_digest: DIGEST,
                os_user,
                program: "/usr/local/bin/run-check",
                name: "unit-tests",
            }),
            "{command}"
        );
    }
}

#[test]
fn a_command_off_the_planned_grammar_names_no_planned_check() {
    let command = planned(None, "unit-tests");
    let with_user = planned(Some("parinn-check"), "unit-tests");
    let off = [
        String::new(),
        "echo hi".to_owned(),
        format!("{command} extra"),
        format!("{command} "),
        format!(" {command}"),
        command.replacen(' ', "  ", 1),
        command.replacen(' ', "\t", 1),
        format!("{command}\nrm -rf x"),
        format!("{command};true"),
        format!("{command} && true"),
        format!("{command} | tee out"),
        command.replace("unit-tests", "'unit-tests'"),
        command.replace("unit-tests", "$(id)"),
        command.replace("unit-tests", "unit*"),
        command.replace("unit-tests", "unit-tésts"),
        command.replace(" unit-tests", ""),
        command.replace("--checks", "--check"),
        command.replace("--checks .parinn/checks", "--checks=.parinn/checks"),
        command.replace("--entry-digest", "--digest"),
        command.replace("--program", "--prog"),
        command.replace(DIGEST, &DIGEST.to_uppercase()),
        command.replace(DIGEST, &DIGEST[1..]),
        command.replace(DIGEST, &format!("{DIGEST}0")),
        command.replace(DIGEST, &DIGEST.replacen('9', "g", 1)),
        with_user.replace("--os-user", ""),
        with_user.replace("--os-user", "--user"),
        with_user.replace(" parinn-check", ""),
        // The flags in any other order than a planned check's command.
        format!(
            "scripts/check.sh --checks .parinn/checks --entry-digest {DIGEST} \
             --program /usr/local/bin/run-check --os-user parinn-check unit-tests"
        ),
        format!(
            "scripts/check.sh --entry-digest {DIGEST} --checks .parinn/checks \
             --program /usr/local/bin/run-check unit-tests"
        ),
        format!("{} unit-tests", "w ".repeat(20).trim_end()),
    ];
    for command in off {
        assert_eq!(PlannedCheck::from_command(&command), None, "{command:?}");
    }
}

#[test]
fn a_plain_word_reads_the_same_to_every_shell() {
    for word in ["a", "scripts/check.sh", "-_./:+,@%", "Az09"] {
        assert!(plain_word(word), "{word}");
    }
    for word in [
        "", "a b", "a\tb", "a;b", "$x", "a'b", "a\"b", "a\\b", "é", "*", "~",
    ] {
        assert!(!plain_word(word), "{word:?}");
    }
}

#[test]
fn an_entry_digest_is_64_lowercase_hex_digits() {
    assert!(entry_digest(DIGEST));
    assert!(entry_digest(&"0".repeat(64)));
    assert!(!entry_digest(&DIGEST[1..]));
    assert!(!entry_digest(&DIGEST.to_uppercase()));
    assert!(!entry_digest(&format!("{}g", &DIGEST[1..])));
}
