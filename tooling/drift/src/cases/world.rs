//! The drifts the evaluation's hold on the files a pull request adds,
//! and on the skills an agent names, exists to rule out (ENG-32), apart
//! from the registry's other cases so no file of it grows further: a
//! world built without the files, an instruction file among them put
//! beside the agent, a link among them followed, one reached through a
//! linked directory copied, and a path among them that leaves the tree
//! written where it points; an agent run without its skills' text, one
//! that no longer names its skill, a skill that lost what moved into
//! it, a skill only agents load that a session or a person may start or
//! that no agent preloads, a deny rule for a skill no agent names, and a
//! skill name that leaves the tree.

use super::case;
use crate::{Case, Check, Injection, cargo_lib_test, cargo_test};

/// The skills an agent names lost on their way to its run, and the
/// mutations of the copy of a pull request's added files into a world,
/// each of those run through the unit test that builds one.
pub(super) fn review_world_cases() -> Vec<Case> {
    const ADDED: &str = "tooling/review-eval/src/added.rs";
    vec![
        skills_reach_the_run(),
        an_agent_names_its_skill(),
        a_skill_holds_what_moved(),
        no_session_starts_an_agent_s_skill(),
        an_agent_s_skill_preloads(),
        a_person_s_menu_lists_no_agent_s_skill(),
        a_denied_skill_is_an_agent_s(),
        a_skill_s_name_leaves_no_tree(),
        case(
            "an evaluation world built without the files the evaluated tree adds",
            "ENG-32",
            Injection::replace(
                "tooling/review-eval/src/world.rs",
                "    crate::added::copy(host, tree, &main, &pr_head, &mut notes)?;\n",
                "",
            ),
            cargo_lib_test(
                "review-eval",
                "world::tests::build_puts_the_files_the_evaluated_tree_adds_into_both_trees",
            ),
            "build_puts_the_files_the_evaluated_tree_adds_into_both_trees",
        ),
        case(
            "an instruction file the evaluated tree adds put beside the agent under evaluation",
            "ENG-32",
            Injection::replace(
                ADDED,
                "if !instruction(&rel) {",
                "if !instruction(&rel) || rel.contains('.') {",
            ),
            cargo_lib_test(
                "review-eval",
                "added::tests::an_instruction_file_the_tree_adds_reaches_the_pull_request_s_tree_and_never_main_s",
            ),
            "an_instruction_file_the_tree_adds_reaches_the_pull_request_s_tree_and_never_main_s",
        ),
        case(
            "a link the evaluated tree adds followed into an evaluation world",
            "ENG-32",
            Injection::replace(
                ADDED,
                "tree.join(path).symlink_metadata()",
                "tree.join(path).metadata()",
            ),
            cargo_lib_test(
                "review-eval",
                "added::tests::an_added_path_that_is_no_regular_file_is_left_out_and_noted",
            ),
            "an_added_path_that_is_no_regular_file_is_left_out_and_noted",
        ),
        case(
            "a file the evaluated tree lists through a linked directory copied into an evaluation world",
            "ENG-32",
            Injection::replace(
                ADDED,
                ".all(|dir| is(dir, fs::Metadata::is_dir))",
                ".all(|_| true)",
            ),
            cargo_lib_test(
                "review-eval",
                "added::tests::an_added_path_through_a_linked_directory_is_left_out_and_noted",
            ),
            "an_added_path_through_a_linked_directory_is_left_out_and_noted",
        ),
        case(
            "a path the evaluated tree lists outside itself written where it points",
            "ENG-32",
            Injection::replace(ADDED, "if !inside || ", "if "),
            cargo_lib_test(
                "review-eval",
                "added::tests::an_added_path_that_leaves_the_tree_is_left_out_and_noted",
            ),
            "an_added_path_that_leaves_the_tree_is_left_out_and_noted",
        ),
    ]
}

/// An agent run as the command line runs one by itself, which preloads
/// none of the skills it names.
fn skills_reach_the_run() -> Case {
    case(
        "an agent run without the text of the skills it names",
        "ENG-32",
        Injection::replace(
            "tooling/review-eval/src/runner.rs",
            "if let Some(skills) = skill::prompt(&component.skills) {",
            "if let Some(skills) = skill::prompt(&[]) {",
        ),
        cargo_lib_test(
            "review-eval",
            "runner::tests::a_command_hands_the_run_the_text_of_the_skills_the_component_names",
        ),
        "a_command_hands_the_run_the_text_of_the_skills_the_component_names",
    )
}

/// An agent that no longer names the skill its procedure moved into.
fn an_agent_names_its_skill() -> Case {
    case(
        "a persona agent without the skill that holds its procedure",
        "ENG-32",
        Injection::replace(
            ".claude/agents/persona-reviewer.md",
            "skills: persona-procedure\n",
            "",
        ),
        cargo_test(
            "review-eval",
            "agent_skills",
            "each_agent_runs_with_the_skills_it_names",
        ),
        ".claude/agents/persona-reviewer.md: names the skills []",
    )
}

/// A skill that lost a section its agents report by: every agent that
/// names it is reported, the last one too.
fn a_skill_holds_what_moved() -> Case {
    case(
        "a skill without a section that moved into it",
        "ENG-32",
        Injection::replace(
            ".claude/skills/specialist-findings/SKILL.md",
            "## What a finding says\n",
            "",
        ),
        cargo_test(
            "review-eval",
            "agent_skills",
            "each_agent_runs_with_the_skills_it_names",
        ),
        ".claude/agents/test-engineer-end-to-end.md: neither it nor a skill it names holds",
    )
}

/// A skill only agents load that the settings no longer deny a session.
fn no_session_starts_an_agent_s_skill() -> Case {
    case(
        "a skill only agents load that a session may start",
        "ENG-32",
        Injection::replace(
            ".claude/settings.json",
            "      \"Skill(specialist-findings)\",\n",
            "",
        ),
        only_agents_load_it(),
        "an agent names the skill specialist-findings, so deny `Skill(specialist-findings)`",
    )
}

/// A skill kept from the sessions by the key that keeps it from its
/// agents too.
fn an_agent_s_skill_preloads() -> Case {
    case(
        "a skill an agent names that Claude Code preloads into none",
        "ENG-32",
        Injection::replace(
            ".claude/skills/persona-procedure/SKILL.md",
            "user-invocable: false\n",
            "disable-model-invocation: true\n",
        ),
        only_agents_load_it(),
        "persona-procedure/SKILL.md: `disable-model-invocation` keeps it from its agents too",
    )
}

/// A skill only agents load that a person's menu lists again.
fn a_person_s_menu_lists_no_agent_s_skill() -> Case {
    case(
        "a skill only agents load that a person may invoke",
        "ENG-32",
        Injection::replace(
            ".claude/skills/test-pyramid/SKILL.md",
            "user-invocable: false\n",
            "",
        ),
        only_agents_load_it(),
        "test-pyramid/SKILL.md: only agents load it, so it needs `user-invocable: false`",
    )
}

/// A deny rule left for a skill that no agent names.
fn a_denied_skill_is_an_agent_s() -> Case {
    case(
        "a skill denied to the sessions that no agent names",
        "ENG-32",
        Injection::replace(
            ".claude/settings.json",
            "      \"Skill(specialist-findings)\",\n",
            "      \"Skill(specialist-findings)\",\n      \"Skill(test-shape)\",\n",
        ),
        only_agents_load_it(),
        "denies `Skill(test-shape)`, which no agent names",
    )
}

/// A skill named by a path, put where the path leads.
fn a_skill_s_name_leaves_no_tree() -> Case {
    case(
        "a skill name that leaves the tree placed where it points",
        "ENG-32",
        Injection::replace(
            "tooling/review-eval/src/skill.rs",
            "Result<Vec<(String, Vec<u8>)>, String> {\n    plain(name)?;\n",
            "Result<Vec<(String, Vec<u8>)>, String> {\n",
        ),
        cargo_lib_test(
            "review-eval",
            "skill::tests::place_named_removes_and_writes_nothing_outside_the_tree",
        ),
        "place_named_removes_and_writes_nothing_outside_the_tree",
    )
}

/// The check that no session starts a skill an agent names.
fn only_agents_load_it() -> Check {
    cargo_test(
        "review-eval",
        "agent_skills",
        "no_session_starts_a_skill_only_agents_load",
    )
}
