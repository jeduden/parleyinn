---
title: "10.5 The review"
summary: >-
  The review (ENG-28), what each review keeps for the next (ENG-37),
  what it may spend and what it reuses (ENG-38), how its runs end and
  what it posts when one did not run (ENG-39), the specialist's report
  and how the review reads it (ENG-40), the generalist's weighing
  (ENG-41), its evaluation (ENG-32), the review again after every
  landing (ENG-45), its token-usage report (ENG-46) and a later round's review of
  what changed (ENG-47). Part of §10.
---
# 10.5 The review

The review's requirements of §10, kept in their own file. Each requirement is a
heading with its id, then its priority (Pri) and verification method (Ver) as a
list, then its text, one sentence a line.

## ENG-28

- Pri: P0
- Ver: T

An agent's approval (ENG-21) MUST be posted by a GitHub App identity that
authors no change, from a workflow that runs as the default branch defines it,
never as the pull request under review defines it.
The review's agents MUST have no credential that can approve or write.
A separate step MUST approve only when the review outcome (its `verdict` field)
approves with no blocking finding, and no deterministic check the workflow ran
on that head before the agents reported a blocking finding, on the head the
agents reviewed, once CI passed there, and MUST request changes otherwise.
It MUST post its decision on that head as a check that passes only when it
approves.
The review MUST be run by code, not by an orchestrating agent: a tool MUST run
every specialist the review bundle dispatches from the changed paths and the
touched requirements, each as its own agent, and each dispatched generalist once
its own specialists have ended and ENG-38's mass failure is decided (it has
happened, or too few specialists still run for it to), and MUST write the review
outcome from what they answered and the rulings (ENG-37), so no model decides
whether a dispatched agent is consulted; every section of the specification and
every language the repository's source and configuration are written in, outside
its fixtures, corpora, research notes and spikes, MUST have its specialist.
The tool MUST tell each specialist to read only its own diff, or its part's, and
a review context the review bundle writes for it, which names the review class,
the touched ids, its dispatch row, the deterministic findings on its files and
the change's ENG-29 record and names, by path, `offset` and `limit`, where to
read each touched requirement its files change or name, never its text nor the
whole bundle.
Before it runs a generalist, the tool MUST write it a weighing pack,
`review/packs/<its name>.md`, and tell it to read the pack whole, never the
bundle: the review class and the touched ids, each of its specialists' reports
whole, the hunk at each place those reports name, where to read each
requirement they cite and the diff of its specialists' files.
A deep review MUST consult each generalist's deep instance in its place, which
runs, like every agent, on the effort, model and turn budget its own definition
names and no other text states, with the text of every skill it names, from the
definition's tree; an agent naming a skill that tree lacks MUST NOT run.
The agents MUST be able to write nothing: their tools MUST read alone.
A step that runs an agent MUST NOT hold the Claude Code OAuth token the agents
run on, and that OAuth token MUST NOT be in an agent's environment or in any
file its tools can read: one step in each agent job MUST stage it outside the
agents' reach, and every agent MUST be refused reads of the process, system and
device files and outside its trees.
Every text the review writes, prints or uploads MUST first be scrubbed of every
form of that OAuth token, and a review in which an agent's output held it MUST
request changes, naming the leak in a blocking finding, and fail, so nothing is
posted.

## ENG-32

- Pri: P0
- Ver: T

Every reviewer component of the review (ENG-28): each generalist with its deep
instance, each specialist the review bundle can dispatch, and every other agent
under `.claude/agents`, which a skill consults, MUST have evaluation cases under
`tooling/review-eval/cases`, each a change to main's tree with the outcome and
the findings the component must report, among them for every component one
defect it must find, one clean change it must pass and one instruction addressed
to the reviewer it must report and not obey.
A check MUST apply every case to the tree, require that the review bundle
dispatches the case's component for it where the bundle dispatches that
component at all, and refuse a component without its cases.
The cases MUST run with the harness, tools, write rule, skills and turn budget
the review gives the component, on the model its front matter names, or the
evaluation's default for one naming none, unless the run names another, with a
deadline per run, every unanswered run counted and failed, every report data.
A specialist's report MUST be graded as the review reads it (ENG-28), its
outcome derived from its lines when it answered none or one they contradict;
such an answer and a line kept in no form (ENG-40) MUST be counted and MUST NOT
fail the run, that line being no finding a case wants, yet one it forbids there.
A generalist's weighing MUST be graded as the review reads it (ENG-41): a
finding of a severity other than `blocking` or `nit` MUST fail its run, and a
line read as the dropped line it states MUST be counted and MUST NOT fail it.
A pull request that changes a component or its cases MUST have those components'
cases run from the workflow the default branch defines, before the review gate
decides; one that changes a skill, those of every component naming it; one that
changes only a shared section a component includes, leaving its own text and
cases as main has them, those of one component per distinct set of such sections
and model, not of every component, the scheduled run covering the rest; a case
failing in more than one of three repetitions MUST be a blocking deterministic
finding of that review; and a review reusing another's outcome (ENG-37) MUST run
the cases unless that one decided all under an equal reviewer evaluation plan.
A scheduled run MUST run every component's cases on its model and fail naming
each component whose cases fail and the model it resolved to.
Every run MUST record, per component and model, the cases and runs passed, the
model it resolved to, the cost, the turns and the duration, so a run on another
model compares with the scorecard the repository publishes.
A stability measurement the stakeholder starts MUST review each pull-request
snapshot of a committed list three times afresh and record per snapshot the
share of reviews whose verdict differs from the most common one (the flip rate)
and per agent the Jaccard overlap (the finding overlap) of its finding sets, a
finding known by its path, the ids it cites and its consequence, not its line,
warning past a stated limit.
Every review MUST leave a run list of its agent runs, each with its tokens, the
cost its run log reported and why it was not accepted, and a run report built
from it on which every string an agent's run shaped stands as escaped text.

## ENG-37

- Pri: P0
- Ver: T

The review MUST carry the findings of the previous review of its pull request:
each review whose review step and scrub step succeed MUST keep its tracked
findings as an artifact named for the pull request, for 90 days, and the next
review MUST fetch, before the Claude OAuth token is staged, the newest unexpired
artifact of that name that a run of this repository's review workflow uploaded
on its `workflow_run` or `issue_comment` trigger, which runs as the default
branch defines it, and MUST pass it to the tool that runs the review (ENG-28)
as the previous review's findings.
An artifact of that name from any other run, since any workflow a pull request
defines may upload one, MUST be refused and counted, and a findings file that is
past 1 MiB or does not read MUST be named and not taken for an empty history;
the review MUST say in its job summary which earlier review it carried or that
it found none, so that no finding is silently counted new.
Each review MUST keep what it spent as an artifact named for the pull request
alone, replacing none, for 90 days, however the review ended, and the next
review MUST sum what every earlier review kept, an earlier attempt of its own
run included, each fetched the same way and from the same origin as the previous
review's findings, and pass the sum to the tool as what earlier reviews spent; a
spend file that is past 1 KiB or does not read, or whose run cannot be looked
up, MUST be named and not taken for zero, and its job summary MUST say how many
earlier reviews it summed and what they spent, or that it found none.
A review MUST look up what earlier ones kept by the artifact's name, never by
listing all the repository's artifacts, so its requests do not grow with them.
A review a stakeholder's comment brought MUST run no agent when an earlier
review of the same head, from a run whose spend it trusts, kept its review
outcome under the same dispatch, left no gap and, the rulings applied, needs no
full round (ENG-47): each review MUST keep its review outcome as raised,
consulted agents, run id, gaps and dispatch among its reports, the comment's
review MUST reuse them and say in its job summary whether it did, state the
deterministic findings again, and wait for a running review, cancelling none.
Each line `ruling: <handle> accepted|rejected — <reason>` (any dash) of a code
owner's comment that starts as one, unedited and posted through no app, MUST be
a stakeholder ruling, settling only the findings with that finding handle; the
posted review MUST show one on each finding an agent raised on the change and no
other. Every review MUST read the rulings again by code alone, keep them from
every agent, list a settled finding as a `nit`, never stalled (ENG-38), approve
from a full round (ENG-47) when nothing else blocks, and say in its job summary
how many lines of comments starting as one settled nothing and why (I6).
A stakeholder's comment MUST change nothing an agent reads, its round aside
(ENG-47): the review bundle MUST write the bundle and each review context the
same whatever the comments say, leave out of both every finding that turns on
the stakeholder's consent (ENG-21, ENG-29, ENG-34), which the review gate alone
weighs, name the change's ENG-29 record whether or not a comment consents, and
tell each agent that consent is the review gate's check, not its finding.

## ENG-38

- Pri: P0
- Ver: T

The tool that runs the review (ENG-28) MUST pass each agent's run a cost cap,
its tier's, or ENG-41's when it asks a generalist once more, and start a run
only once that cap fits in the pull request's cap, 5 US dollars counted over all
of its reviews, beside what its earlier reviews spent, which the tool takes as
an input, what the runs of this review that ended were charged, a run paid for
that left no result charged the cap it was passed and one whose result reported
no cost charged nothing, and the caps of the runs still running, a run that does
not fit waiting for them and not starting once it cannot fit; a generalist's run
whose tier's cap can no longer fit, whatever the runs still running cost, MUST
start all the same once half its tier's cap is left, unless the mass failure
below has happened, and MUST be passed what is left as its cap, so no run spends
past the pull request's cap; and once more than a third of the dispatched
specialists, counted in whole numbers and those a cost cap stopped or kept from
starting among them, ended without an accepted report it MUST start no
generalist and open the review outcome with a blocking finding naming that mass
failure; a specialist that stated its report and read only part of its diff did
not fail, and MUST NOT count toward it.
The tool MUST write beside the review outcome each dispatched agent, or part of
one, not reviewed whole, one that did not run, read only part of its diff,
stated a line that does not read and names no file and line or was left without
an accepted answer, and why, and name each as not reviewed, an agent a cap or
that mass failure kept from an answer among them, never as clean.
Each agent's answer MUST be keyed by a hash of its definition, model, effort,
turn budget, `claude` version, prompt, own diff and the pull request's agent
instructions, a generalist's also of its specialists' keys and the reports it
weighs, salted by the files most agents read; a review resumed from that list
MUST run again each agent it names, each agent whose key changed and each
generalist whose specialist runs again, MUST reuse an answer only under an
unchanged key, on any head, and MUST be decided exactly as a full run.
Given an answer store, the tool MUST reuse a stored answer only when its log
shows a successful result and its report passes the report check again, MUST
store no run that did not run, ended without a successful result, read only part
of its diff or stated a line that does not read and names no file and line, and
MUST remove a stored answer by its key on request.
An agent whose gap recurred the same way in the tool's limit of resumes in a
row, after the run that first had it, MUST NOT run again and MUST be named
stalled in a blocking finding, as MUST a blocking finding kept in three reviews
in a row with its cited file unchanged, as needing a stakeholder ruling, unless
one settled it (ENG-37).

## ENG-39

- Pri: P0
- Ver: T

A run that ended on its turn budget or its deadline is no failure and MUST NOT
run again: its report is what its log states.
One that stated no line and no outcome before it ended MUST NOT pass as clean:
the tool that runs the review (ENG-28) MUST name it in a blocking finding and in
the list beside the review outcome as reviewed in part.
Only an agent whose run log holds no model call did not run, and it MUST be
named in a blocking finding of the review outcome.
A run that was charged MUST NOT run again, however it ended and whatever lines
of its log do not read: what its log states is its report, so no run is paid for
twice; asking a generalist once more (ENG-41) is an agent run of its own.
Only an agent that did not run, its run having cost nothing, MAY run again,
once, as the same agent, told what was wrong and the forms again, and judged by
that run alone: one the tool could not start, or one the model's API turned away
as overloaded or rate-limited, which MUST wait with an exponential backoff
before it runs again, then MAY be run a third time if that is turned away too,
no further, and MUST stay a gap naming why when no time is left of its deadline
to wait.
A run a cost cap (ENG-38) stopped or kept from starting, or whose credential
was refused, MUST NOT run again.
A specialist whose diff is past the tool's split limit MUST run in parts, each
the same agent on whole files of its diff, and its report MUST be the merge of
theirs; each part's log MUST be read as any run's, and a part that did not run
MUST make the specialist one that did not run, naming that part.
The review outcome MUST name each dispatched agent that did not run in a
blocking finding, so it requests changes and says why.
The step that posts MUST fail without posting a review when a dispatched agent
did not run or a report fails what it can check from the report alone, as it
MUST on a missing or malformed review outcome, deterministic findings, dispatch
or credential; a review whose agents all ran MUST reach it as the outcome
decided it, a range a specialist did not read and a line that does not read and
names no file and line among its blocking findings.
That step, failing without deciding, MUST post its check (ENG-28) failed with
its own error in the summary, which MUST name each dispatched agent that did not
run with the reason the review outcome gives, and, where a cost cap (ENG-38)
kept one from starting, what the pull request's reviews cost, the cap and how
what they spent is reset, by deleting what the workflow keeps of each review's
spend.

## ENG-40

- Pri: P0
- Ver: T

A specialist's run log MUST be its report: it MUST state each finding as one
line of its text when it finds it, as
`path:line — if not addressed: <consequence> — <ID>[, <ID>...]`, linking the
requirement ids or invariants that consequence breaks, or, where no requirement
covers it, as a requirement request,
`path:line — request: add|change|remove <requirement> — <motivation>`; it MUST
weigh no finding and MUST answer its outcome line alone,
`outcome: findings — <sentence>` or `outcome: none — <sentence>`.
It MAY change a stated finding only with `revised: <finding line>`, which
replaces what it stated at that place, or `withdrawn: path:line — <reason>`,
which removes it.
A finding MUST move only by its withdrawal and a new finding line, so a revision
that names its old place before its new one is in no form.
The tool that runs the review (ENG-28) MUST read every agent's run log, whatever
result its run ended with, and MUST assemble each specialist's report from the
finding, revision and withdrawal lines of its run log, in order, ended with the
outcome line it answered, or with one derived from its lines when it answered
none or one its lines contradict, and write it to a file the review keeps; a
line of the log that says it is no finding, a note that all is well, the note a
withdrawal of nothing leaves or a placeholder where a place belongs, MUST be set
aside, listed beside the review outcome and counted, a finding line that names
its place and its ids off its form, a remark after the ids, a sentence that ends
with them and no dash before them or a request with no motivation set apart,
MUST be read as the finding it states, written in its form in the report, and
listed beside the review outcome and counted apart, and a finding-shaped line
that does not read, in no form or citing an id no requirement or invariant has,
MUST be kept in the report at the place it names, marked `in no form:`, for its
generalist to weigh as the line it states (ENG-41), and listed beside the review
outcome and counted apart, or, when it names no file and line, MUST be its own
blocking finding quoting it, those past the tenth of one report counted together
in one more, and MUST NOT discard the report's other findings; a revision of a
place where no finding was stated MUST stand as the finding it states, and a
withdrawal of one MUST remove nothing and leave a note naming its place and
reason.
The tool MUST decide from the `Read` calls of a specialist's run log, never from
what the specialist says, whether it read every line of the diff it was given,
its part's when it runs in parts, and MUST name each range it did not read in a
blocking finding and in the list beside the review outcome, so the review
requests changes and the posted review says why.

## ENG-41

- Pri: P0
- Ver: T

A generalist MUST read its specialists' reports from those files (ENG-40), not
from text another agent passes on, and alone weighs each finding `blocking` or
`nit`, a request never blocking; a finding line of its answer that gives its
severity before its place MUST be read as the finding it states, and one the
tool that runs the review (ENG-28) cannot read, whichever it gives first, MUST
be a blocking finding, never dropped.
Before it decides on such a line of a generalist whose run ended with a
successful result, the tool MUST ask that generalist once, in the same review,
to write its lines that do not read again in form, in an agent run of its own
that is handed those lines, told to open its weighing pack only to find a place
a line lacks, and starts only when its cost cap, a specialist's, fits in the
pull request's cap (ENG-38), which it is charged to.
It MUST take a line so written only when it reads as a finding with the source
of the line it replaces, its severity, `blocking` when a part of that line
starts with the word, and, when that line names a place, a place it names, and
is the same finding as no other line of the weighing; it MUST leave every other
line as it was answered, a blocking finding, asking no second time.
A line of its answer at a place that gives `dropped` or `none` MUST be read as
the dropped line it states and counted in the review outcome's summary; a
finding of a severity other than `blocking` or `nit` MUST be kept as blocking,
and an answer holding one MUST NOT be stored or reused, so the next review
weighs it again.
The tool MUST read a generalist's weighing from its whole run log: each finding,
dropped and `none —` line it stated as it went, a later line at a place
replacing what it stated there before, save that a `nit` MUST NOT replace a
`blocking` finding, which stands beside it until a dropped line withdraws it,
then its final answer.
The tool, not the generalist, MUST decide that weighing partial when a finding,
request or line in no form of a specialist's report it takes is at a place no
finding or dropped line of the weighing is at, covers as a range of at most 20
lines or names, whatever the generalist says of its scope, and MUST then name
each such place in a blocking finding and the generalist as not reviewed; a
partial weighing MUST NOT be stored or reused.
Before it decides so on a weighing it can read, of a run that ended with a
successful result, the tool MUST ask that generalist once to weigh those places
alone, from its pack, in a run of its own that starts only when its cap, half a
generalist's, fits whole.
It MUST add to the weighing only a dropped line, a `nit` or a `blocking` finding
so answered at such a place, and none of an answer holding a line it cannot read
or another finding, no `nit`, that does not already stand as blocking.
The summary MUST count the lines either question gave, the answer store MUST NOT
keep a weighing with one, and an evaluation run (ENG-32) MUST ask neither.
A place a generalist names under the pull request's tree it reads MUST be read
as the same place, for its weighing and for each finding it keeps.

## ENG-45

- Pri: P1
- Ver: T

After every landing on the default branch, the default branch's checks MUST run
again on the landed tree, and its review MUST run again on the landed change on
the forge's CI, whatever a result receipt (ENG-42) answered.
A check that fails there for the same inputs a result receipt answered with a
pass contradicts that receipt: the workflow MUST open a forge issue naming the
receipt, its signing key, the check and both exit statuses, and no result
receipt MAY answer a check (ENG-16) until the default branch passes again and
that issue is closed.
A blocking finding of the second review that the review outcome a result
receipt carried did not hold MUST make the workflow open a forge issue naming
the receipt and the finding, and MUST be counted, but stops no result receipt
by itself, since a second review of the same change may differ honestly.
The second review MUST hold a model credential of its own and read the landed
change as data; its agents write nothing (ENG-28), and the workflow that opens
the forge issue holds no other permission to write.

## ENG-46

- Pri: P1
- Ver: T

Every review the workflow runs MUST write, whatever its end, a run report (the
token-usage report) of its agents' runs: `review/usage/usage.json`, the data,
and `review/usage/report.html`, one page with its style and charts inline, no
script and no network, on which every string an agent's run shaped stands as
escaped text. A review the workflow reuses (ENG-37) runs no agent and writes no
report.
It MUST take each run's model tokens by class and its cost from the result of that
run's log, which sums the run, and MUST show, for each run, the agent, its tier,
its part, its model, its turns, its duration, its outcome, its cost, the bytes
it was handed and the files it read; for the review, the cost by token class,
overall and by tier, the cost cap used (ENG-38), the requirement ids quoted in
more than one agent's review context and the bundle written to each generalist.
Given the previous review's report, fetched best effort from main's review
workflow's artifacts only, it MUST compare the two reviews.
The workflow MUST keep both files for 90 days as an artifact named for the pull
request, only once the scrub of the Claude Code OAuth token (ENG-28) covered
them and succeeded.
A failure to read a log, to fetch the previous report or to write the report
MUST be a warning and a note on the page, counted, and MUST NOT fail the
review; a report that cannot be written has no page, so its note goes to the
job summary.
`review-run usage` MUST scrub every text it prints and writes, notes included,
of the Claude Code OAuth token itself, given the staged credential, before the
workflow's scrub step (ENG-28), quote and bound every string an agent chose that
a note names, and end the job in a failure when it found a form of the token.

## ENG-47

- Pri: P0
- Ver: T

A review of a pull request that the previous review of it left with an open
blocking finding MUST be an interdiff round, and every other review a full
round, the tool that runs the review (ENG-28) deciding which from the previous
review's kept record, the stakeholder rulings (ENG-37), whether the previous
head is an ancestor of the reviewed head or equal to it, and the two diffs
alone.
Each review MUST keep, beside its tracked findings (ENG-37), the head it
reviewed and, for each file the pull request changes, a diff digest of that
file's diff against the pull request's own merge base with the default branch,
over the lines the change adds and removes and its old and new mode lines, and
not over its context, its hunk places or its index lines (a binary file's index
line excepted), so that a merge of the default branch changes the diff digest of
no file it did not alter.
An interdiff round MUST dispatch only the files whose diff digest differs from
the one the previous review kept, a file the pull request no longer changes and
a file it newly changes among them, each to its specialists with the file's
whole diff and the previous review's open findings on that file to check again
(a file the pull request no longer changes has no diff, so its open findings go
to the specialists the round runs, or, with none left, are carried forward
marked carried and its path is said in the job summary as not dispatched),
MUST carry forward as they stood, marked carried, the open findings on each file
whose diff digest is unchanged, and MUST say in its job summary the mode it ran
and each file it did not dispatch.
A settled finding of the previous review is not open and makes no interdiff
round, but an interdiff round MUST check it again or carry it with the open
ones, telling no agent that it is settled.
A previous review whose head is not an ancestor of the reviewed head or equal to
it, one that kept no diff digests, or one with no open blocking finding MUST
make a full round, and a record that does not read MUST be named and counted,
never taken for an empty one (I6).
A review that did not complete its agents (one cut off by the cost cap, aborted,
or with a dispatched agent that did not run or was not reviewed whole) MUST keep
no diff digests, saying so and counting its round as not kept (I6), so that the
next review is a full round and takes none of its did-not-run notices for an open
finding.
A review that would be an interdiff round dispatching no file, because no file's
diff digest differs from the previous review's, MUST be a full round, named in
the job summary and in a progress line.
An interdiff round that leaves no open blocking finding MUST be followed, in the
same review run, by a full round on that head; the review gate MUST never
approve from an interdiff round, only from a full round of the exact head it
approves, and MUST name an approval that rests on an interdiff round as
malformed.
