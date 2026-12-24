---
id: 2612210710
title: "Move agent instructions into skills the review loads"
status: "🔳"
summary: >-
  Agents name the skills they minimally employ, and the shared
  procedures and checklists move from the agent files and docs/agents
  into those skills. The review and its evaluation first learn to load
  the skills an agent names, since they load none today.
model: opus
depends-on: []
---
# Move agent instructions into skills the review loads

## Goal

An agent's file holds who it is and the skills it must employ; the
procedures and checklists it shares with others live in skills. The
review, its evaluation and the local review load those skills beside the
agent, so the cases that prove a reviewer still prove what runs.

## Context

Survey of 14 skills against 75 agents. The nine plan skills use no
agent. `persona-review`, `test-review`, `test-shape`, `ci-review` and
`reviewer-shape` fan out to agents. The `srs-*`, `domain-model*`,
`lang-*`, `performance` and `review-*` agents have no skill.

Today 72 agents share text through mdsmith includes of
`docs/agents/*.md` (516 lines); the other lines are per-agent content.

Blocker. The review's world is a worktree of main with the component
file copied in from the evaluated tree and the pull request's added
files copied beside it; instruction files, `.claude/` among them, move
out of `pr-head/` as text. The agents hold only Read, Grep and Glob.
A skill a pull request changes never loads beside its agent, and an
agent that names a skill would run without it.

Found in phase 1. Claude Code (2.1.312, the pinned version) preloads a
front matter `skills:` list only into a subagent, never into the
session's own agent (`claude --agent`, how the review runs each one), and
`--disable-slash-commands` stops it in a subagent too. Copying a skill
beside its agent is therefore not enough: the harness appends each named
skill's `SKILL.md` text to the run with `--append-system-prompt`. A skill
a skill-run subagent consults (`persona-review`) still preloads natively,
so one comma-separated `skills:` line serves both.

Reuse. `review_eval::added::copy` already places a pull request's added
files in the world, and `review-bundle` already reads the agents'
front matter.

Requirements. ENG-28 and ENG-32 gain the sentence that a skill an agent
names loads with it, taken from the evaluated tree. The change lands
with its ENG-29 record if the gate asks for one, and a stakeholder
approves each path CODEOWNERS names.

## Tasks

1. [x] RED: a world test in `tooling/review-eval` holds an agent that names
   a skill and expects the skill in the world, from the evaluated tree;
   a skill the agent does not name stays out. Both fail as it is.
2. [x] The agent front matter gains a `skills:` list; the loader refuses a
   name with no skill, counting it (I6).
3. [x] `review-eval`'s world and `review-run` copy each named skill from the
   evaluated tree beside the agent and append its text to the run; a skill's
   change plan the components that name it.
4. [x] Pilot: the nine persona agents and the four test-engineer agents name
   skills holding what `docs/agents/persona-review.md` and their shared
   checks hold today; the persona and test-engineer cases pass on the
   reviewer's model.
5. Add the missing skills (domain-model review, SRS section review,
   language checks) and have their agents name them; then the
   remaining agents.

Phase 2, done. The persona and test-engineer agents name their skills,
and `docs/agents/persona-review.md` moved into the `persona-procedure`
skill. The linter's agent schemas declare the `skills:` key. The review
of pull request 349 ran the cases of the 13 agents on their own models:
all 42 pass, in 84 of 84 runs, with 27 slips where the last two weekly
runs on main had 23 and 25, at the same cost and turns. The
`agent_skills` test holds each agent to its skills and to the text that
moved, with its drift cases.

Found in phase 2. No session should start a skill only agents load. In
Claude Code 2.1.312 and 2.1.358, run against a stand-in API, a
`Skill(<name>)` deny rule in `.claude/settings.json` refuses the
session's call and still lets a subagent preload the skill.
`user-invocable: false` alone refuses a person, not Claude, and
`disable-model-invocation` and the `off` override stop the preload too.
So each skill an agent names carries the first two, held by the same
test.

For phase 3:

- ENG-32's scenario proves one planned run per model by a shared section
  that one set of agents holds on two models, today
  `docs/agents/generalist-weighing.md`. Moving the generalists' sections
  into skills must leave one such section, or change that step first.
- `reviewer-engineer` neither lists the `skills` key nor reads
  `.claude/skills`. Teach it that a changed skill needs its cases, with
  the case that fails first: a check added to a skill main's agents name,
  and no case for it.

## Execution

| Phase | Tier   | Gate                                                  |
| ----- | ------ | ----------------------------------------------------- |
| 1     | opus   | the world test and ENG-32's scenario for the load     |
| 2     | sonnet | the evaluation of the persona and test-engineer cases |
| 3     | sonnet | the evaluation of every moved component's cases       |

## Acceptance Criteria

- [x] An agent that names a skill runs with it in the review, the
      evaluation and the local review.
- [x] A skill a pull request changes plans the cases of every agent that
      names it.
- [x] The persona and test-engineer agents name their skills, and their
      cases pass.
- [ ] No agent's text is lost: what moved is in a skill.
