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
        &["specialist-findings"],
        &["## What a finding says", "## How you answer"],
    ),
];

/// What is wrong with what `agent` runs with: a skill its file should
/// name or should not, and each of `lines` its run is not told.
fn problems(agent: &str, skills: &[&str], lines: &[&str]) -> Vec<String> {
    let file = format!(".claude/agents/{agent}.md");
    match component::load(&testkit::repo_root(), agent) {
        Err(e) => vec![e],
        Ok(loaded) => {
            let named: Vec<&str> = loaded.skills.iter().map(|s| s.name.as_str()).collect();
            let told = loaded.definition();
            let untold = lines
                .iter()
                .filter(|line| !told.contains(**line))
                .map(|line| format!("{file}: neither it nor a skill it names holds {line:?}"));

            (named != skills)
                .then(|| format!("{file}: names the skills {named:?}, want {skills:?}"))
                .into_iter()
                .chain(untold)
                .collect()
        }
    }
}

#[test]
fn each_agent_runs_with_the_skills_it_names() {
    let problems: Vec<String> = NAMED
        .iter()
        .flat_map(|(agents, skills, lines)| agents.iter().map(move |a| (a, skills, lines)))
        .flat_map(|(agent, skills, lines)| problems(agent, skills, lines))
        .collect();

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
