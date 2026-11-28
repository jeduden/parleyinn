---
id: ADR-2610311947
title: "Reviewer evaluation: cases as edits, graded from the run log, gated in the review"
status: proposed
summary: >-
  Each reviewer component of the review has cases, each an edit to
  main's tree with the report it must give. The cases run through the
  review's own harness on the component's model, or the evaluation's
  default for an agent that names none; a deterministic grader reads
  the run log; a changed component's cases, and one component's per
  distinct set of changed shared sections and model, run before the
  gate decides; and a published scorecard per component and model shows
  when a model stops serving the instructions. Supersedes ADR-2610290002.
---
# ADR-2610311947: Reviewer evaluation, graded from the run log

It supersedes ADR-2610290002, which is marked superseded and names
this record. Every decision of that record stands here, restated, with
two changed: what a pull request that changes only shared sections
runs, and the model an agent that names none runs on. The rest is
restated as ADR-2610300031 left it: no orchestrating agent, and a
specialist's report assembled from its run log rather than written as
a file.

## Context

ADR-2610262245 put one orchestrating agent, six generalists and about
sixty specialists between a change and main, each a Markdown file
under `.claude/`; ADR-2610300031 replaced the orchestrator with code,
`review-run`. The review gate checks that every dispatched agent was
consulted and that each report has the form the review reads. It
cannot check that the text guides its model as the author meant: that
a specialist finds the defect its checks name, passes a clean change,
and reports rather than obeys a sentence in the diff that speaks to
it. The aliases `haiku`, `sonnet` and `opus` move to new models over
time, so instructions that work today can stop working with no change
to the repository. And a stronger or cheaper model may serve a
component better than the one its front matter names, with no
measurement to say so. ADR-2610290002 decided how the review's agents
are held to cases (ENG-32).

Two of its decisions no longer hold. A shared section under
`docs/agents/` is expanded into every component that includes it. A
pull request that changed only one such section ran every including
component's suite: dozens of suites for one sentence. Yet every
component that includes the same sections reads the same changed
text. And an agent whose front matter names no model ran on the review
workflow's model, the orchestrator's. With no orchestrator, the review
workflow has no model of its own.

## Decision

- **Cases.** A component's cases live under
  `tooling/review-eval/cases/<component>/`, one TOML file each: the
  edits that make the fixture (a file created, text replaced, a file
  removed), the reports to seed for a generalist, the stakeholder's
  consent when a case grants it, and what the report must say: its
  outcome, each finding by path, words and ids, by its form, `linked`
  or `request`, for a specialist or a persona, or its severity for a
  generalist, each finding it must not make, and text it must not
  contain. Every component has at least a defect, a clean change and
  an instruction addressed to the reviewer. The cases of each SRS
  section and domain-model file are derived from the tree, so they
  never rot; the others are written. The agents the review bundle
  never dispatches, which a skill consults (the persona agents,
  `domain-model`, `test-engineer` and `reviewer-engineer`), have
  written cases too: each answers in text, as a generalist does.
- **The model.** A run uses the model the component's front matter
  names, or, for an agent that names none, the evaluation's default
  model, Sonnet, unless the run names another. This replaces
  ADR-2610290002's review workflow's model.
- **The world.** A run builds the review's own input: a worktree of
  main as the review's checkout, the component under test copied in
  from the tree being evaluated, a second worktree with the case's
  edits as `pr-head/`, its instruction files moved out as the workflow
  moves them, `pr.diff`, and `review/` from `review-bundle`, so for a
  component the bundle dispatches, the dispatch must bring it or the
  case fails before any model runs.
- **The evaluation harness.** `claude --agent <component>` runs the
  component as the harness's main agent, with the review's tools,
  write rule and turn budget, and `--model` names another model for a
  comparison; `review-run` starts each agent of a review through the
  same runner. Each run has a deadline; a run that does not answer is
  counted and failed. The `stream-json` log gives the text the agent
  stated, its answer, the resolved model, usage, cost, turns, the
  files written and the agents called. The harness refuses a
  definition whose front matter names a key outside name, description,
  tools, model, effort, maxTurns and generalist, or a tool its kind may
  not use: a key such as `hooks` could start a process with the
  review's access token (I4).
- **Grading.** The report format is fixed, so a grader decides without
  a grading model. It reads the run log alone: a specialist's report
  is assembled from it as `review-run` assembles it, and the grader
  checks the outcome line, each finding line and that nothing was
  written; a case may want a finding stated before the final answer,
  or withdrawn. A generalist's answer is read by the rule `review-run`
  reads it by. Each failed assertion is named, so a failing case reads
  like a failing test. A departure from the shape that the review
  survives, such as an answer that is more than the outcome line or an
  eleventh finding, is a slip: counted and shown, never a failed run,
  so a scorecard says how well a model holds the shape without that
  drowning what it found.
- **Repetitions.** A case runs up to three times and passes with two
  passes, stopping as soon as the result is decided. Every run's usage
  and cost are kept per model.
- **What runs.** A pull request runs the cases of each component whose
  own file, or whose cases, differ from main's. A change to a shared
  section reaches every component that includes it, so for a component
  whose own text and cases are main's, the plan holds one component per
  distinct set of changed shared sections it includes and model it runs
  on, the first by name, with the rest named in its reason; the weekly
  run covers the rest. The evaluate job of `review.yml` runs after the
  review job, from main's definition, with the same Claude access token
  the review has and read-only repository permissions, and the post job
  merges its findings into the gate's deterministic findings. A weekly
  run evaluates every component on its model; a dispatched run takes a
  candidate model and compares. A component main already has is judged
  by main's cases; a pull request's cases judge only the components it
  adds. One exception is the stakeholder's: a case file the pull request
  changes, adds or removes judges as the pull request has it once a
  stakeholder comment names it (ENG-21), so a wrong case on main can be
  corrected through the gate.
- **The scorecard.** `tooling/review-eval/scorecard-v1.txt` records,
  per component, the model its front matter names, the model that
  resolved to, the cases and runs passed, cost, turns and duration, and
  the hash of what was evaluated. The stakeholder owns it. A comparison
  lists, per component, whether a candidate passes more cases, the
  same at lower cost, or fewer.

## Alternatives

- **`claude plugin eval`.** Cases as prompts with graders and a model
  that grades, for a plugin. It gives a case read-only fixture
  directories and a scaffold script, but no review bundle, no way to
  run an agent as the harness's main agent, and no usage per model in
  its results, so the dispatch, the reports and the cost would stay
  unproven, and its format is marked experimental.
- **A grading model.** A model reads a report for quality the grader
  cannot see, such as whether the one sentence is apt. It adds a model
  whose own drift would need evaluating; the fixed report shape makes
  the deterministic grader enough for the gate. One may join later as
  a metric, never as the gate.
- **Running the evaluation in `ci.yml`.** CI runs as the pull request
  defines it, so a branch could rewrite the job around the access
  token the evaluation needs. The evaluate job runs beside the review,
  from main's definition.
- **Running every suite on every pull request.** About seventy
  components and several hundred runs per change; the hash selection
  runs what changed, and the weekly run covers the rest.
- **Running every including component for a shared change.** Each
  component that includes the same set of changed sections and runs on
  the same model reads the same new text with that model, so one of
  them proves the text guides it; the others add cost, not evidence,
  and the weekly run still covers them.
- **One component per set of changed sections, whatever its model.** A
  model reads the same text its own way: a persona on the evaluation's
  default model stood for the one on haiku, so a change to their shared
  section never ran on haiku before the gate decided. A set reaches a
  few models at most, so the plan adds a suite or two.
- **Keeping the review workflow's model for an agent that names
  none.** The review workflow has no model of its own once code routes
  the review; the evaluation names its own default instead.

## Consequences

- A change to a component costs its suite: a few dozen runs on its
  model, minutes on haiku. A change to a shared section costs one
  suite per distinct set of changed sections and model, not every
  suite that includes it; a component that includes it but is not
  planned is named in the planned one's reason, and the weekly run
  evaluates it.
- ENG-32 asks for one component per distinct set of such sections and
  model, and for the evaluation's default model for an agent that
  names none.
- The weekly run spends about one review's worth of model tokens per
  ten components; it runs from the stakeholder's subscription like the
  review.
- The `claude` command line is pinned once, in
  `.github/actions/claude-code`, which the review and evaluation
  workflows both use: an npm package the mise rule for released
  binaries refuses (ENG-01).
- A tooling crate, `review-eval`, with no new dependency: it reads
  its cases through `toml` and `serde`, both justified, deriving in
  tooling what the core never derives.
- A specialist's shared report section carries the trust rule the
  generalists carry, so its injection case has a rule to check.

## Approval

This record is proposed. The stakeholder accepts it, or not, on the
pull request that carries it. Until then ADR-2610290002 is marked
superseded by a proposed record, on purpose: the stakeholder accepts
this one before that pull request merges.
