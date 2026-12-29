use super::super::tests::stand_in;
use super::super::{DEADLINE, Shared, time_benchmark};
use super::*;
use crate::suite::{Fixture, SUITE};
use std::path::PathBuf;
use std::rc::Rc;

/// The writer the core's stand-in prints its addresses under.
const WRITER: &str = "ab";

/// A core's stand-in: it records each act it is started with, a line of
/// its words, in its ParleyInn home, prints an address for each pin
/// added, the first at seq 4, and runs `hook` for a hook.
fn recording(dir: &Path, hook: &str) -> PathBuf {
    stand_in(
        dir,
        &format!(
            r#"mkdir -p "$PARINN_HOME"
acts="$PARINN_HOME/acts"
case "$1 $2" in
hook*) cat > "$PARINN_HOME/input"; {hook} ;;
*) test -t 0 && test -t 1 || {{ echo 'no terminal'; exit 4; }}
   echo "$*" >> "$acts" ;;
esac
case "$1 $2" in
"pin add") echo "pinned at {WRITER}:$(($(wc -l < "$acts") + 3))" ;;
esac"#
        ),
    )
}

/// The hook of a stand-in that answers with the first version of each
/// pin.
const ANSWERS: &str = r#"sed -n 's/^pin add //p' "$acts""#;

/// The suite's benchmark over 2 pins and 3 quarantines.
fn small() -> Benchmark {
    Benchmark {
        fixture: Fixture::RestoreBlock {
            pins: 2,
            quarantines: 3,
        },
        ..*SUITE
            .iter()
            .find(|b| b.name == "hook_session_start_restore_block")
            .unwrap()
    }
}

/// The acts the core's stand-in recorded in `prepared`'s home.
fn acts(prepared: &Prepared) -> String {
    std::fs::read_to_string(prepared.home.env()[1].1.join("acts")).unwrap()
}

#[test]
fn preparing_adds_each_pin_then_edits_each_then_quarantines_every_edit_last() {
    let dir = testkit::TempDir::new().unwrap();
    let core = recording(dir.path(), ANSWERS);

    let prepared = prepare(&core, 2, 3).unwrap();

    let (add, edit) = (first_text, newest_text);
    assert_eq!(
        acts(&prepared),
        format!(
            "pin add {}\npin add {}\npin edit ab:4 {}\npin edit ab:5 {}\n\
             quarantine add --run run-1 --reason {REASON}\n\
             quarantine add --run run-2 --reason {REASON}\n\
             quarantine add --range ab:6-7 --reason {REASON}\n",
            add(0),
            add(1),
            edit(0),
            edit(1)
        )
    );
}

#[test]
fn no_text_of_a_pin_holds_another() {
    let texts: Vec<String> = (0..24)
        .flat_map(|n| [first_text(n), newest_text(n)])
        .collect();

    assert_eq!(
        first_text(7),
        "Benchmark pin 07: never push to main, open a pull request instead."
    );
    for (i, text) in texts.iter().enumerate() {
        let holders = texts.iter().filter(|t| t.contains(text.as_str())).count();
        assert_eq!(holders, 1, "{i}: {text}");
    }
}

#[test]
fn an_answer_holds_every_first_version_and_no_quarantined_one() {
    let full = first_text(0) + &first_text(1);

    assert_eq!(built(&full, 2), Ok(()));
    assert_eq!(
        built(&first_text(1), 2),
        Err("the hook answer holds the first version of 1 of 2 pins and a quarantined version of 0: no restore block holding every pin was timed".to_owned())
    );
    assert_eq!(
        built(&(full + &newest_text(1)), 2),
        Err("the hook answer holds the first version of 2 of 2 pins and a quarantined version of 1: no restore block holding every pin was timed".to_owned())
    );
}

#[test]
fn a_hook_answer_without_the_restore_block_fails_the_sample_at_once() {
    let dir = testkit::TempDir::new().unwrap();
    let core = recording(dir.path(), "echo '{}'");

    let err = time_benchmark(&core, &small(), DEADLINE, &Shared::default()).unwrap_err();

    assert_eq!(
        err,
        "hook_session_start_restore_block: the hook answer holds the first version of 0 of 2 pins and a quarantined version of 0: no restore block holding every pin was timed"
    );
}

#[test]
fn samples_share_one_prepared_home_but_not_each_others_writes() {
    let dir = testkit::TempDir::new().unwrap();
    // A second hook over the same home would find the first's mark.
    let once = format!(r#"mkdir "$PARINN_HOME/mark" || exit 5; {ANSWERS}"#);
    let core = recording(dir.path(), &once);
    let shared = Shared::default();
    let prepared = shared.prepared(&core, 2, 3).unwrap();

    for _ in 0..2 {
        let took = time_benchmark(&core, &small(), DEADLINE, &shared).unwrap();
        assert!(took > Duration::ZERO);
    }

    assert!(Rc::ptr_eq(
        &prepared,
        &shared.prepared(&core, 2, 3).unwrap()
    ));
    assert_eq!(acts(&prepared).lines().count(), 7, "prepared once");
    assert!(!prepared.home.env()[1].1.join("mark").exists());
    let other = shared.prepared(&core, 1, 1).unwrap();
    assert_eq!(acts(&other).lines().count(), 3);
    let home = prepared.home.env()[0].1.clone();
    drop((prepared, other, shared));
    assert!(!home.exists(), "removed with what the run shared");
}

#[test]
fn a_sample_whose_handler_overran_is_taken_again_whatever_it_answered() {
    let dir = testkit::TempDir::new().unwrap();
    let overran = dir.path().join("overran");
    let hook = format!(
        r#"if mkdir '{}' 2> /dev/null; then
  mkdir "$PARINN_HOME/audit"
  echo '{{"counter":"hook_budget_exceeded"}}' > "$PARINN_HOME/audit/audit-000001.jsonl"
else {ANSWERS}; fi"#,
        overran.display()
    );
    let core = recording(dir.path(), &hook);

    let took = time_benchmark(&core, &small(), DEADLINE, &Shared::default());

    assert!(took.is_ok(), "{took:?}");
    assert!(overran.exists(), "the first attempt overran");
}

#[test]
fn a_refused_act_ends_its_step_and_names_what_the_core_printed_last() {
    let dir = testkit::TempDir::new().unwrap();
    let ran = dir.path().join("ran");
    let core = stand_in(
        dir.path(),
        &format!(
            "echo x >> '{}'; echo first; echo 'parinn: residual risks are open'; echo; exit 3",
            ran.display()
        ),
    );

    let err = time_benchmark(&core, &small(), DEADLINE, &Shared::default()).unwrap_err();

    assert!(
        err.starts_with("prepare the fixture of hook_session_start_restore_block: script "),
        "{err}"
    );
    assert!(err.ends_with(": parinn: residual risks are open"), "{err}");
    assert_eq!(std::fs::read_to_string(ran).unwrap(), "x\n");
}

#[test]
fn a_core_that_prints_no_address_for_a_pin_is_refused() {
    let dir = testkit::TempDir::new().unwrap();
    let core = stand_in(dir.path(), "echo done");

    let err = prepare(&core, 2, 1).unwrap_err();

    assert_eq!(err, "pin add printed 0 addresses for 2 pins");
}

#[test]
fn only_a_line_that_gives_a_writer_and_a_seq_is_an_address() {
    let printed = "pinned at ab:4\nnote\npinned at ab\npinned at ab:x\npinned at cd:5\n";

    assert_eq!(
        addresses(printed),
        [("ab".to_owned(), 4), ("cd".to_owned(), 5)]
    );
}

#[test]
fn a_word_with_a_quote_in_it_reaches_the_command_whole() {
    let home = fixture::Home::with_transcripts(&std::env::temp_dir(), &[]).unwrap();
    let line = command_line(Path::new("/bin/echo"), &["it's", "a $HOME  b"]);

    let printed = at_terminal(&home, &[line]).unwrap();

    assert_eq!(printed, "it's a $HOME  b\n");
}
