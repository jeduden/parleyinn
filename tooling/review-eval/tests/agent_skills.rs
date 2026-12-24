//! The checkout's agents and the skills they name (ENG-32): what moved
//! from an agent's file into a skill still reaches its run.

use review_eval::component;

/// Each agent that names skills, with those skills and a line of each
/// text it runs with.
const NAMED: [(&[&str], &[&str], &[&str]); 3] = [
    (
        &[
            "persona-agent",
            "persona-fleet-developer",
            "persona-live-collaborator",
            "persona-multi-machine-developer",
            "persona-oss-maintainer",
            "persona-platform-engineer",
            "persona-returning-owner",
            "persona-reviewer",
            "persona-security-officer",
        ],
        &["persona-procedure"],
        &[
            "Walk each of your journeys through the target",
            "## How you answer",
        ],
    ),
    (
        &["test-engineer"],
        &["test-pyramid"],
        &["**Unit:** the tests beside the code"],
    ),
    (
        &[
            "test-engineer-unit",
            "test-engineer-integration",
            "test-engineer-end-to-end",
        ],
        &["test-pyramid", "specialist-findings"],
        &[
            "**Unit:** the tests beside the code",
            "## What a finding says",
            "## How you answer",
        ],
    ),
];

#[test]
fn each_agent_runs_with_the_skills_it_names() {
    let root = testkit::repo_root();
    for (agents, skills, lines) in NAMED {
        for agent in agents {
            let loaded = component::load(&root, agent).unwrap();
            let names: Vec<&str> = loaded.skills.iter().map(|s| s.name.as_str()).collect();

            assert_eq!(names, skills, "{agent}");
            for line in lines {
                assert!(loaded.definition().contains(line), "{agent}: {line}");
            }
        }
    }
}
