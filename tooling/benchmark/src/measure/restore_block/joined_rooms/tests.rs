use super::super::super::tests::stand_in;
use super::super::super::{DEADLINE, Shared, time_benchmark};
use super::*;
use crate::suite::{Fixture, SUITE};
use std::path::PathBuf;

/// A core's stand-in: it records the words of each act in its ParleyInn
/// home, prints a room id for each room created, serves the run as `mcp`
/// until its input closes, and answers a hook with the pins added.
fn core(dir: &Path, mcp: &str) -> PathBuf {
    stand_in(
        dir,
        &format!(
            r#"mkdir -p "$PARINN_HOME/mcp"
acts="$PARINN_HOME/acts"
case "$1 $2" in
hook*) [ ! -f "$acts" ] || sed -n 's/^pin add --room [0-9a-f]* //p' "$acts"; exit ;;
mcp*) {mcp}; exit ;;
esac
test -t 0 && test -t 1 || {{ echo 'no terminal'; exit 4; }}
echo "$*" >> "$acts"
[ "$1" != room ] || printf '%064d\n' "$(wc -l < "$acts")""#
        ),
    )
}

/// A server that names a run seat in its start marker, then waits for its
/// input to close.
const SERVES: &str =
    r#"echo 'run-seat writer ab' > "$PARINN_HOME/mcp/1"; cat; echo closed >> "$acts""#;

fn acts(prepared: &Prepared) -> String {
    std::fs::read_to_string(prepared.home.env()[1].1.join("acts")).unwrap()
}

#[test]
fn preparing_shares_the_pins_out_and_joins_each_room_while_a_server_runs() {
    let dir = testkit::TempDir::new().unwrap();

    let prepared = prepare(&core(dir.path(), SERVES), 2, 3).unwrap();

    let (one, two) = (format!("{:064}", 1), format!("{:064}", 2));
    assert_eq!(
        acts(&prepared),
        format!(
            "room create benchmark 0\nroom create benchmark 1\n\
             pin add --room {one} {}\npin add --room {two} {}\npin add --room {one} {}\n\
             risk-acceptance record\nrun join bench {one}\nrun join bench {two}\nclosed\n",
            first_text(0),
            first_text(1),
            first_text(2)
        )
    );
}

#[test]
fn a_sample_over_joined_rooms_wants_every_pin_in_the_block() {
    let dir = testkit::TempDir::new().unwrap();
    let core = core(dir.path(), SERVES);
    let small = Benchmark {
        fixture: Fixture::JoinedRooms { rooms: 2, pins: 3 },
        ..*SUITE
            .iter()
            .find(|b| b.name == "hook_session_start_joined_rooms")
            .unwrap()
    };
    let shared = Shared::default();

    for _ in 0..2 {
        assert!(time_benchmark(&core, &small, DEADLINE, &shared).unwrap() > Duration::ZERO);
    }

    let prepared = shared.joined(&core, 2, 3).unwrap();
    assert_eq!(acts(&prepared).lines().count(), 9, "prepared once");
    let err = built(&first_text(0), 3).unwrap_err();
    assert!(err.contains("the first version of 1 of 3 pins"), "{err}");
}

/// The samples copy the audit log too, so an overrun counted while
/// preparing would read as one of every sample's own.
#[test]
fn a_home_whose_preparing_hook_overran_is_made_again_not_copied() {
    let dir = testkit::TempDir::new().unwrap();
    let overran = dir.path().join("overran");
    let serves = core(dir.path(), SERVES);
    let inner = dir.path().join("inner");
    std::fs::rename(&serves, &inner).unwrap();
    let core = stand_in(
        dir.path(),
        &format!(
            r#"if [ "$1" = hook ] && mkdir '{}' 2> /dev/null; then
  mkdir -p "$PARINN_HOME/audit"
  echo '{{"counter":"hook_budget_exceeded"}}' > "$PARINN_HOME/audit/audit-000001.jsonl"
fi
exec '{}' "$@""#,
            overran.display(),
            inner.display()
        ),
    );

    let prepared = Shared::default().joined(&core, 1, 1).unwrap();

    assert!(overran.exists(), "the first preparing hook overran");
    assert!(!prepared.home.counted("hook_budget_exceeded").unwrap());
}

#[test]
fn a_core_that_prints_no_room_id_or_refuses_a_join_is_refused() {
    let dir = testkit::TempDir::new().unwrap();
    let silent = stand_in(dir.path(), "echo done");

    let Attempt::Failed(err) = prepare(&silent, 2, 1).unwrap_err() else {
        panic!("no hook overran");
    };

    assert_eq!(err, "room create printed 0 room ids for 2 rooms");
    let dir = testkit::TempDir::new().unwrap();
    let refusing = stand_in(
        dir.path(),
        r#"mkdir -p "$PARINN_HOME/mcp"
case "$1" in
room) printf '%064d\n' 1 ;;
mcp) echo 'run-seat writer ab' > "$PARINN_HOME/mcp/1"; cat ;;
run) echo 'parinn: no such run'; exit 3 ;;
esac"#,
    );

    let Attempt::Failed(err) = prepare(&refusing, 1, 1).unwrap_err() else {
        panic!("no hook overran");
    };

    assert!(err.ends_with(": parinn: no such run"), "{err}");
}

#[test]
fn a_room_id_is_64_hexadecimal_digits() {
    assert!(is_room_id(&"a0".repeat(32)));
    assert!(!is_room_id(&"a0".repeat(31)));
    assert!(!is_room_id(&"g0".repeat(32)));
}
