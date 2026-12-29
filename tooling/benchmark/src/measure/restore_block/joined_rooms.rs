//! The home the `SessionStart` hook handler is timed over where its run
//! joined rooms (LANE-23, PIN-10): the restore block then takes each
//! join, the ask it is on and the pins of its room from the record.
//!
//! Only the run's MCP server can record a join, and only while it runs, so
//! preparing starts one under a harness process's stand-in and takes the
//! principal's asks at a pseudo-terminal beside it.

use super::*;

/// The run every home's hook input is of.
const RUN: &str = "bench";

/// The lines of the run's transcript: enough for the server to record it.
const LINES: usize = 3;

/// What a harness's stand-in runs: the core at `$1`, first as its
/// `SessionStart` hook handler on the hook input at `$2`, then as its MCP
/// server, whose input the pipe `$3` holds open until the acts of the
/// script `$4` are taken at a pseudo-terminal.
const SERVE: &str = r#""$1" hook SessionStart < "$2" > /dev/null || exit
mkfifo "$3" || exit
"$1" mcp < "$3" > /dev/null &
exec 9> "$3"
script -qefc "exec /bin/sh '$4'" /dev/null
s=$?
exec 9>&-
wait
exit "$s""#;

/// Waits, up to 20 seconds, until the MCP server holds the key of the
/// run's run seat, as its start marker then says.
const AWAIT_SERVER: &str = r#"n=0
until grep -q '^run-seat writer ' "$PARINN_HOME"/mcp/* 2> /dev/null; do
  n=$((n + 1))
  [ "$n" -lt 200 ] || { echo 'no MCP server came to serve the run'; exit 1; }
  sleep 0.1
done"#;

/// Has `program` create `rooms` rooms, at least one, in a fresh home, add
/// `pins` pins shared out among them, and join the home's run to each.
///
/// # Errors
///
/// Fails when the home cannot be made, the core refuses an act, or a room
/// it creates or a run it serves does not show; as [`Attempt::Overran`]
/// when the hook handler overran, as a copy of the home's audit log would
/// then have every sample read as an overrun of its own.
pub(crate) fn prepare(program: &Path, rooms: usize, pins: usize) -> Result<Prepared, Attempt> {
    let (home, joins) = created(program, rooms, pins).map_err(Attempt::Failed)?;
    let joined = served(program, &home, &joins);
    unexceeded(&home, "preparing")?;

    joined.map_err(Attempt::Failed).map(|()| Prepared { home })
}

/// A fresh home with the rooms and pins [`prepare`] asks for, and the
/// command lines that join its run to each room.
fn created(
    program: &Path,
    rooms: usize,
    pins: usize,
) -> Result<(fixture::Home, Vec<String>), String> {
    let home = fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(LINES))
        .map_err(|e| format!("make a home: {e}"))?;
    let act = |words: &[&str]| command_line(program, words);

    let creates: Vec<String> = (0..rooms)
        .map(|n| act(&["room", "create", &format!("benchmark {n}")]))
        .collect();
    let printed = at_terminal(&home, &creates)?;
    let created: Vec<&str> = printed.lines().filter(|line| is_room_id(line)).collect();
    if created.is_empty() || created.len() != rooms {
        return Err(format!(
            "room create printed {} room ids for {rooms} rooms",
            created.len()
        ));
    }

    // Before the run is in the record: it leaves residual risks open, which
    // every widening act after it waits on.
    let adds = created.iter().cycle().take(pins).enumerate();
    let adds: Vec<String> = adds
        .map(|(n, room)| act(&["pin", "add", "--room", room, &first_text(n)]))
        .collect();
    at_terminal(&home, &adds)?;

    let accept = act(&["risk-acceptance", "record"]);
    let joins = created.iter().map(|room| act(&["run", "join", RUN, room]));
    let lines = [AWAIT_SERVER.to_owned(), accept]
        .into_iter()
        .chain(joins)
        .collect();

    Ok((home, lines))
}

/// Whether `line` is a room id: 64 hexadecimal digits.
fn is_room_id(line: &str) -> bool {
    line.len() == 64 && line.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Runs the command `lines` in order over `home` at a pseudo-terminal
/// until one fails, while an MCP server serves the home's run.
#[cfg(unix)]
fn served(program: &Path, home: &fixture::Home, lines: &[String]) -> Result<(), String> {
    let write = |name: &str, text: &str| {
        home.write(name, text)
            .map(|path| path.to_string_lossy().into_owned())
            .map_err(|e| format!("write {name}: {e}"))
    };
    let start = write("start.json", &home.hook_input("SessionStart"))?;
    let acts = write("joins.sh", &format!("set -e\n{}\n", lines.join("\n")))?;
    let harness = home
        .harness()
        .map_err(|e| format!("make the harness's stand-in: {e}"))?;
    let held = harness
        .with_file_name("held")
        .to_string_lossy()
        .into_owned();
    let core = program.to_string_lossy();
    let args = ["-c", SERVE, "claude", &core, &start, &held, &acts];

    output_of(&harness, &args, &home.env(), PREPARE_DEADLINE).map(drop)
}

/// Off Unix there is no shell to stand in for a harness process.
#[cfg(not(unix))]
fn served(_: &Path, _: &fixture::Home, _: &[String]) -> Result<(), String> {
    Err("a joined room's benchmark serves its run under a Unix shell".to_owned())
}

#[cfg(unix)]
#[cfg(test)]
mod tests;
