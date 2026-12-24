//! The checkout's agents and the skills they name (ENG-32): what moved
//! from an agent's file into a skill still reaches its run, and no
//! session starts a skill that only agents load.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::collections::BTreeSet;
use std::fs;

use review_eval::{component, skill};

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

/// The skills the agents of the checkout name.
fn named() -> BTreeSet<String> {
    fs::read_dir(testkit::repo_root().join(".claude/agents"))
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .flat_map(|agent| skill::named(&agent))
        .collect()
}

/// The skills the checkout's settings deny a session's own call.
fn denied() -> BTreeSet<String> {
    let text = fs::read_to_string(testkit::repo_root().join(".claude/settings.json")).unwrap();
    let settings: serde_json::Value = serde_json::from_str(&text).unwrap();

    settings["permissions"]["deny"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|rule| rule.as_str()?.strip_prefix("Skill(")?.strip_suffix(')'))
        .map(str::to_owned)
        .collect()
}

/// What is wrong with the front matter of `skill`, which only agents
/// load: `user-invocable` keeps it out of a person's menu, and with
/// `disable-model-invocation` Claude Code preloads it into no agent.
fn misset(skill: &str) -> Vec<String> {
    let file = format!("{}/SKILL.md", skill::dir_of(skill));
    let text = fs::read_to_string(testkit::repo_root().join(&file)).unwrap();
    let (fields, _) = adr::front_matter(&text).unwrap();
    let is = |key: &str, value: &str| fields.get(key).is_some_and(|v| v == value);

    [
        (!is("user-invocable", "false"))
            .then(|| format!("{file}: only agents load it, so it needs `user-invocable: false`")),
        is("disable-model-invocation", "true")
            .then(|| format!("{file}: `disable-model-invocation` keeps it from its agents too")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[test]
fn no_session_starts_a_skill_only_agents_load() {
    let (named, denied) = (named(), denied());
    let open = named.difference(&denied).map(|skill| {
        format!(".claude/settings.json: an agent names the skill {skill}, so deny `Skill({skill})`")
    });
    let stale = denied.difference(&named).map(|skill| {
        format!(".claude/settings.json: denies `Skill({skill})`, which no agent names")
    });
    let problems: Vec<String> = open
        .chain(stale)
        .chain(named.iter().flat_map(|skill| misset(skill)))
        .collect();

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
