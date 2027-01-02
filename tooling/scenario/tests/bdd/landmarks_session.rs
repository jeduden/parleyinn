//! What the harness session of `features/landmarks.feature` (LMK-01)
//! does: each `Given` adds the lines its clause speaks of to the
//! [`crate::landmarks_story::Story`], and the last plays it.

use std::fs;

use cucumber::given;
use serde_json::json;

use crate::World;
use crate::landmarks::story;
use crate::landmarks_story::{
    Agent, MAIN, answers, calls, continues, ends, in_background, message, play, reply, reports,
    starts, task, typed,
};
use crate::record::set_env;

pub const FOREGROUND: Agent = Some("foreground");
pub const BACKGROUND: Agent = Some("background");
pub const THIRD: Agent = Some("third");
pub const FOURTH: Agent = Some("fourth");
pub const ANOTHER: Agent = Some("another");
pub const FIFTH: Agent = Some("fifth");
pub const CHILD: Agent = Some("child");
pub const SIXTH: Agent = Some("the sixth");
pub const SEVENTH: Agent = Some("seventh");
pub const EIGHTH: Agent = Some("eighth");

/// The file in the scenario's home that holds the node identity.
pub const IDENTITY: &str = "machine-id";

#[given(
    regex = r#"^"([^"]+)" contains an isMeta "user" line and a "user" line of command output$"#
)]
fn meta_and_output(w: &mut World, name: String) {
    let said = |text: &str| json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut meta = said("caveat: the lines below are command output");
    meta["isMeta"] = json!(true);
    let output = said("<local-command-stdout>done</local-command-stdout>");
    let compaction = json!({"type": "system", "subtype": "compact_boundary",
        "content": "Conversation compacted"});
    let mut summary = said("This session is being continued");
    summary["isCompactSummary"] = json!(true);
    summary["isVisibleInTranscriptOnly"] = json!(true);
    let story = story(w);
    story.harness_session = name;
    story.write(
        MAIN,
        vec![
            ("first task", typed("first task")),
            ("first reply", reply()),
            ("isMeta line", meta),
            ("command output", output),
            ("compaction", compaction),
            ("summary", summary),
            ("second task", typed("second task")),
            ("foreground call", calls("Agent", "c_fg")),
        ],
    );
    story.write(
        FOREGROUND,
        vec![("foreground task", task()), ("foreground reply", reply())],
    );
    story.write(
        MAIN,
        vec![("foreground report", reports("c_fg", "foreground"))],
    );
    story.ended_by("foreground report");
}

#[given(
    regex = r"^midway the harness session is resumed under another MCP server, so the run's later events, the first of them a line that starts no turn or compaction and is no subagent start or end, go to the writer of a new run seat$"
)]
fn moves_midway(w: &mut World) {
    let story = story(w);
    story.resumed();
    story.write(MAIN, vec![("first line of the new seat", reply())]);
}

#[given(
    regex = r#"^a tool call of "[^"]+" starts a background subagent whose first background-end line comes while a call of its own runs in the background, and its second after that call's completion event$"#
)]
fn background_subagent(w: &mut World) {
    let story = story(w);
    story.write(
        MAIN,
        vec![
            ("background call", calls("Agent", "c_bg")),
            ("background start", starts("c_bg", "background")),
            ("launched", reply()),
        ],
    );
    story.write(
        BACKGROUND,
        vec![
            ("background task", task()),
            ("build call", calls("Bash", "c_build")),
            ("build start", in_background("c_build")),
            ("the build runs", reply()),
        ],
    );
    story.write(
        MAIN,
        vec![("interim end", ends("c_bg")), ("still runs", reply())],
    );
    story.looked_at();
    story.write(
        BACKGROUND,
        vec![("build end", ends("c_build")), ("built", reply())],
    );
    story.write(
        MAIN,
        vec![("background end", ends("c_bg")), ("it finished", reply())],
    );
    story.ended_by("background end");
}

#[given(
    regex = r#"^a later tool call of "[^"]+" continues the foreground subagent, the first background-end line naming that call coming while a call of the continued run runs in the background, and the second after that call's completion event$"#
)]
fn foreground_continued(w: &mut World) {
    let story = story(w);
    story.write(
        MAIN,
        vec![
            ("continuing call", calls("SendMessage", "c_go")),
            ("continuing result", continues("c_go", "foreground")),
        ],
    );
    story.write(
        FOREGROUND,
        vec![
            ("continuing message", message()),
            ("tail call", calls("Bash", "c_tail")),
            ("tail start", in_background("c_tail")),
            ("the tail runs", reply()),
        ],
    );
    story.write(
        MAIN,
        vec![
            ("interim continued end", ends("c_go")),
            ("it runs on", reply()),
        ],
    );
    story.looked_at();
    story.write(
        FOREGROUND,
        vec![("tail end", ends("c_tail")), ("looked again", reply())],
    );
    story.write(
        MAIN,
        vec![("continued end", ends("c_go")), ("it is done", reply())],
    );
    story.ended_by("continued end");
}

#[given(regex = r"^the transcript timestamps of these lines run backwards$")]
fn backwards(w: &mut World) -> Result<(), String> {
    let timestamps = story(w).timestamps();
    if timestamps.len() > 1 && timestamps.is_sorted_by(|a, b| a > b) {
        return Ok(());
    }
    Err(format!("the timestamps do not fall: {timestamps:?}"))
}

#[given(regex = r#"^two "Agent" results of "[^"]+" claim the agent id of a third subagent$"#)]
fn third_subagent(w: &mut World) {
    let story = story(w);
    story.write(THIRD, vec![("third task", task())]);
    story.write(
        MAIN,
        vec![
            ("third call", calls("Agent", "c_third")),
            ("third report", reports("c_third", "third")),
            ("rival call", calls("Agent", "c_rival")),
            ("rival report", reports("c_rival", "third")),
        ],
    );
}

#[given(
    regex = r#"^a fourth subagent that "[^"]+" and the run of another subagent each continue, the background-end line naming each continuing call following$"#
)]
fn fourth_subagent(w: &mut World) {
    let story = story(w);
    story.write(
        FOURTH,
        vec![("fourth task", task()), ("fourth reply", reply())],
    );
    // No line names the main run's continuing call before the other run
    // continued the subagent too, so none may end its run meanwhile.
    story.write(
        MAIN,
        vec![
            ("another call", calls("Agent", "c_another")),
            ("another start", starts("c_another", "another")),
            ("fourth call", calls("Agent", "c_fourth")),
            ("fourth report", reports("c_fourth", "fourth")),
            ("fourth continuing call", calls("SendMessage", "c_main")),
            ("fourth continued", continues("c_main", "fourth")),
        ],
    );
    story.write(
        ANOTHER,
        vec![
            ("another task", task()),
            ("rival continuing call", calls("SendMessage", "c_other")),
            ("rival continued", continues("c_other", "fourth")),
            ("rival continued end", ends("c_other")),
            ("another reply", reply()),
        ],
    );
    story.write(
        FOURTH,
        vec![
            ("fourth message", message()),
            ("fourth second reply", reply()),
            ("rival message", message()),
            ("fourth third reply", reply()),
        ],
    );
    story.write(MAIN, vec![("fourth continued end", ends("c_main"))]);
}

#[given(
    regex = r#"^a fifth subagent, run in the background, and a subagent of its own that "[^"]+" then continues and that is in the middle of a turn when the harness session ends$"#
)]
fn fifth_subagent(w: &mut World) {
    let story = story(w);
    story.write(
        MAIN,
        vec![
            ("fifth call", calls("Agent", "c_fifth")),
            ("fifth start", starts("c_fifth", "fifth")),
            ("child continuing call", calls("SendMessage", "c_child_go")),
            ("child continued", continues("c_child_go", "child")),
        ],
    );
    story.write(
        CHILD,
        vec![
            ("child task", task()),
            ("child reply", reply()),
            ("child message", message()),
            ("child call", calls("Read", "c_read")),
        ],
    );
    story.write(
        FIFTH,
        vec![
            ("fifth task", task()),
            ("child start call", calls("Agent", "c_child")),
            ("child start", starts("c_child", "child")),
            ("child runs", reply()),
            ("child end", ends("c_child")),
            ("fifth reply", reply()),
        ],
    );
    story.write(MAIN, vec![("fifth end", ends("c_fifth"))]);
    story.ended_by("fifth end");
}

#[given(regex = r"^a sixth subagent whose agent id contains a space$")]
fn sixth_subagent(w: &mut World) {
    let story = story(w);
    story.write(
        SIXTH,
        vec![("sixth task", task()), ("sixth reply", reply())],
    );
    story.write(
        MAIN,
        vec![
            ("sixth call", calls("Agent", "c_sixth")),
            ("sixth report", reports("c_sixth", "the sixth")),
        ],
    );
    story.ended_by("sixth report");
}

#[given(
    regex = r"^a seventh subagent whose transcript gains a line once its run end is recorded, and an eighth whose transcript is rewritten while it runs, neither that line nor the first that differs starting a turn or a compaction, or being a subagent start or end$"
)]
fn seventh_and_eighth(w: &mut World) {
    let story = story(w);
    story.write(
        SEVENTH,
        vec![("seventh task", task()), ("seventh reply", reply())],
    );
    story.write(
        MAIN,
        vec![
            ("seventh call", calls("Agent", "c_seventh")),
            ("seventh report", reports("c_seventh", "seventh")),
        ],
    );
    story.ended_by("seventh report");
    story.write(SEVENTH, vec![("late line", reply())]);
    story.write(MAIN, vec![("eighth call", calls("Agent", "c_eighth"))]);
    story.write(
        EIGHTH,
        vec![
            ("eighth task", task()),
            ("eighth first draft", calls("Read", "c_draft")),
        ],
    );
    story.rewrite(
        EIGHTH,
        1,
        vec![("first line that differs", reply()), ("added", reply())],
    );
    story.write(MAIN, vec![("eighth report", reports("c_eighth", "eighth"))]);
    story.ended_by("eighth report");
}

#[given(
    regex = r#"^another tool's result of "[^"]+" names the agent id of the background subagent$"#
)]
fn another_tools_result(w: &mut World) {
    let named = answers(
        "c_bash",
        &json!({"status": "completed", "agentId": "background"}),
    );
    story(w).write(
        MAIN,
        vec![
            ("command call", calls("Bash", "c_bash")),
            ("other tool's result", named),
            ("last reply", reply()),
        ],
    );
}

#[given(
    regex = r"^the store refuses the first run end the MCP server records, and holds one that does not read$"
)]
fn refuses_the_first(w: &mut World) {
    story(w).refuses_first = true;
}

#[given(
    regex = r"^the run is served by its harness session's MCP servers, one after the other, and its harness session then ends$"
)]
fn served_then_ended(w: &mut World) -> Result<(), String> {
    // A later step changes the node identity the core reads here.
    let identity = w.home.join(IDENTITY);
    fs::write(&identity, "first\n").map_err(|e| e.to_string())?;
    let identity = identity.display().to_string();
    set_env(w, "PARINN_TEST_NODE_IDENTITY", &identity);
    play(w)
}
