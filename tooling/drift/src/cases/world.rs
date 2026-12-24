//! The drifts the evaluation's hold on the files a pull request adds,
//! and on the skills an agent names, exists to rule out (ENG-32), apart
//! from the registry's other cases so no file of it grows further: a
//! world built without the files, an instruction file among them put
//! beside the agent, a link among them followed, one reached through a
//! linked directory copied, and a path among them that leaves the tree
//! written where it points; an agent run without its skills' text, one
//! that no longer names its skill, and a skill that lost what moved
//! into it.

use super::case;
use crate::{Case, Injection, cargo_lib_test, cargo_test};

/// The skills an agent names lost on their way to its run, and the
/// mutations of the copy of a pull request's added files into a world,
/// each of those run through the unit test that builds one.
pub(super) fn review_world_cases() -> Vec<Case> {
    const ADDED: &str = "tooling/review-eval/src/added.rs";
    vec![
        skills_reach_the_run(),
        an_agent_names_its_skill(),
        a_skill_holds_what_moved(),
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
