---
id: 2611211544
title: "Each SRS requirement under its own heading, in short lines"
status: "✅"
summary: >-
  A requirement of the SRS is one row of a table, padded to the
  table's widest row: ENG-28's line holds 13,239 characters, and a
  search shows a line only up to about 500. This plan writes each
  requirement under a heading that is its id, with its fields as a list
  and its text one sentence per line, so every tool shows it, a diff
  shows the sentences a change edits, and every gate reads it as it
  read its row.
model: opus
depends-on: []
---
# Each SRS requirement under its own heading, in short lines

## Goal

Every requirement of the SRS is written under a heading that is its
id. Its fields are a list, and its text has one sentence per line, no
line over 80 characters. Every tool an agent searches or reads with
then shows a requirement's lines. A diff shows only the sentences a
change edits, and every gate reads each requirement as it read its
row. No requirement holds more than 50 lines, so none grows as
ENG-28's row did.

## Context

The local review of pull request 154 requested changes because
`lang-gherkin` ran out of turns before it stated a line. It spent
nineteen searches on ENG-28's row: a search shows a matching line only
up to about 500 characters, and ENG-28 is one line of 13,239. Pull
request #161 has the review context quote each touched requirement
whole, a phase it adds to plan
[2611190753](../2611190753_review-stability-options/plan.md).
Every other way an agent or a person reads the SRS still meets such
lines. 24 of the 33 files under `docs/srs` hold lines over 500
characters, 15 of them in their requirement tables. On 21 November
2026 the stakeholder chose to rewrite the requirements, not to rely on
the quotes alone.

Why the rows are long. A requirement's text is a paragraph or more,
and a table cell holds it on one line. mdsmith's `table-format` pads
each column to its widest cell, so every row is as wide as the widest,
and a change that widens one row repads them all: its diff shows the
whole table changed.

What was searched, and what is reused:

- [invariants.md](../../docs/srs/invariants.md) already writes each
  invariant under its own heading, which agents include one at a time.
  A requirement block takes that shape.
- The `srs` crate's parser ([lib.rs](../../tooling/srs/src/lib.rs)) is
  the one reader the gates share: the scenario gate, the Appendix B
  and C gates, the review bundle, the review run's known ids and the
  engineering checks all call `srs::load` or `srs::parse`. Reading
  blocks there reaches them all.
- The review bundle compares a requirement by its fields and its text,
  not by where it sits. A rewrite that keeps both changes no
  requirement in its eyes, so main's own bundle proves each rewrite.
- Two readers parse rows themselves: the evaluation's derived cases
  ([derived.rs](../../tooling/review-eval/src/derived.rs)) and the
  drift cases that inject into a row. Both move with the rewrite.

The order. The review of a pull request runs main's review bundle and
main's evaluation. A pull request that rewrote a section before main
read blocks would show main's bundle every requirement of the section
removed, and the evaluation would derive its specialist another case.
So reading blocks lands first, alone. Each rewrite then lands through
main's own tools.

The size. Rewritten, the 15 files grow from 797 lines to about 6,020
and shrink from 965 KB to 318 KB. Eleven exceed the 300 lines mdsmith
allows an SRS section; the review section, 10a, takes 247. A section
specialist reads the requirements a change touches, not its whole
section. On 21 November 2026 the stakeholder ruled to raise the srs
kind's cap in `.mdsmith.yml` to 700 lines, so no section splits;
phase 1 lands it.

The length. Nothing capped a requirement: a table is exempt from the
80-column limit, and the srs kind turns the readability rules off.
Rewritten as blocks, the 310 requirements and assumptions run to a
median of 14 lines, from the heading to the next. Six run past 50:
ENG-28 to 192, PRV-12 to 135, PRV-08 to 63, LANE-34 to 60, SEC-31 to
53 and LANE-01 to 51. On 22 November 2026 the stakeholder capped a
requirement at 50 lines, through mdsmith's `max-section-length` on
the srs kind, with those six listed at their length until each is
split; phase 1 lands it. ENG-28's entry is 193, its length with the
clause #161 adds, since its section is rewritten only after #161
lands. #154's two sentences take it to 202, which the stakeholder
listed on 26 November 2026.

The shape. The srs crate reads a block line by line, and mdsmith
reads it as Markdown. On 22 November 2026 the stakeholder asked that
mdsmith lint the shape the parser depends on. Phase 1 gives the srs
kind a schema for it, and has the parser read a field's lines and a
table's start as Markdown does, so the two read a block alike.

## The requirement block

```markdown
## ENG-28

- Pri: P0
- Ver: T

An agent's approval (ENG-21) MUST be posted by a GitHub App identity that
authors no change, from a workflow that runs as the default branch defines it,
never as the pull request under review defines it.
The review's agents MUST have no credential that can approve or write.
```

- The heading is one level below its section's, and its text is the id
  alone.
- The fields are one list item for each column of the table other than
  the id and the text, in the table's order: `Label: value`, the value
  as its cell holds it. A long value wraps onto lines indented by two
  spaces.
- The text runs from the list to the next heading: one sentence per
  line, a sentence longer than 80 characters wrapped at a space, all
  one paragraph.
- The parser reads Pri, Ver and Traces as it read those columns, and
  the text as its lines joined by single spaces. A row and its block
  read the same. A field's lines run to the blank line that ends the
  list, as Markdown reads a list item's, and a block ends at the next
  heading or where a table opens.
- mdsmith's schema for the srs kind holds a block to this shape: a
  list marked with dashes, then one paragraph and nothing else, at its
  level. What it passes, the parser reads as Markdown does.
- A block holds at most 50 lines, from its heading to the next, or
  the length the srs kind lists for it until it is split.

## Tasks

1. Every reader of the SRS takes a requirement written as a block,
   beside the tables, a block holds at most 50 lines, and mdsmith
   checks its shape. A rewrite of the review section on a scratch
   branch proves it (phase 1).
2. The review section is rewritten through main's tools, once main's
   `lang-gherkin` reads a requirement as its review context quotes it
   (#161), not by a search for a row (phase 1's handoff).
3. The other fourteen sections are rewritten, a few for each pull
   request, with each drift injection that quotes a rewritten row
   moved. Each keeps its one file, under the srs kind's cap of 700
   lines.
4. The parser refuses a requirement table, with a drift case. ENG-28,
   the agents' shared sections, the docs, the scenarios and the srs
   crate's stated responsibility speak of a requirement where they say
   row or table.
5. The other wide tables follow, each with the reader its gate uses:
   every table with a row over 500 characters, the most a search shows
   of a line. They are the change log, the delivery plan's milestones,
   the open questions, the command-line interface, the reference
   architecture's components and decisions, the threats and the
   residual risks, the store's tables, the MCP tools and Appendices A
   and B.
6. Each requirement the srs kind lists past 50 lines is split into
   requirements that fit, each with its scenario, and leaves the
   list. One only shortened has its entry lowered to its length.
   A split that changes no file the stakeholder owns leaves its entry
   for the next change to `.mdsmith.yml`, which asks for consent
   anyway (phase 18).

## Execution

| Phase | Model  | Gate                                                                                                                                                                 |
| ----- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | opus   | A block redefining a row's id fails the parse gate's drift case, one too long or out of shape fails mdsmith's; the review section rewritten locally passes its gates |
| 2     | sonnet | Main's review bundle shows no requirement of the four sections changed, and mdsmith, the gates and the local review pass                                             |
| 3     | sonnet | Main's review bundle shows no requirement of the four sections changed, and mdsmith, the gates and the local review pass                                             |
| 4     | sonnet | Main's review bundle shows no requirement of the three sections changed, and mdsmith, the gates and the local review pass                                            |
| 5     | sonnet | Main's bundle shows no requirement changed; its drift cases are caught                                                                                               |
| 6     | sonnet | The change log is a list, word for word; the gates pass                                                                                                              |
| 7     | sonnet | The milestones are headings, word for word; the gates pass                                                                                                           |
| 8     | sonnet | The questions are a list, word for word; ASM-09 passes                                                                                                               |
| 9     | sonnet | Four tables are lists, word for word; the gates pass                                                                                                                 |
| 10    | sonnet | The commands are a list, word for word; mdsmith passes                                                                                                               |
| 11    | sonnet | Appendix B is a list, word for word; its gate passes                                                                                                                 |
| 12    | sonnet | The tools are a list, word for word; RCL-01 passes                                                                                                                   |
| 13    | sonnet | §6.1 moves to 06a, word for word; SEC-17 passes                                                                                                                      |
| 14    | sonnet | ENG-28 and ENG-32 are blocks, word for word; the gates pass                                                                                                          |
| 15    | sonnet | A requirement table fails the parse gate; the tests pass                                                                                                             |
| 16    | sonnet | The tools, the scenarios and the docs say requirement; the tests pass                                                                                                |
| 17    | sonnet | The review's agents say requirement; each one's cases pass on its model                                                                                              |
| 18    | sonnet | SEC-31 fits in 50 lines, SEC-33 holds its receipt; the gates pass                                                                                                    |
| 20    | sonnet | ENG-37 holds what a review keeps for the next; ENG-28 fits in 166 lines; the gates pass                                                                              |
| 21    | sonnet | ENG-38 holds what a review may spend and reuse; ENG-28 fits in 129 lines; the gates pass                                                                             |
| 22    | sonnet | ENG-39 holds how a review's runs end and what it posts; ENG-28 fits in 93 lines; the gates pass                                                                      |
| 23    | sonnet | ENG-40 holds the specialist's report, ENG-41 the generalist's weighing; ENG-28 fits in 43 lines; the gates pass                                                      |
| 24    | sonnet | ENG-39 to ENG-41's scenarios hold the steps their sentences lacked; the new drift cases are caught; the gates pass                                                   |
| 25    | sonnet | LANE-35 holds LANE-01's rooms and branches; LANE-01 fits in 33 lines; the gates pass                                                                                 |
| 26    | sonnet | LANE-36 holds LANE-34's forge replies; LANE-34 fits in 46 lines; the gates pass                                                                                      |
| 27    | opus   | PRV-15 holds PRV-08's lines no one typed; PRV-08 fits in 47 lines; ENG-29's ADR names both; the gates pass                                                           |
| 28    | opus   | PRV-16 to PRV-18 hold what PRV-12 counts, locks and shows; PRV-12 fits in 49 lines; the srs kind lists none; ENG-29's ADR names them; the gates pass                 |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | ✅     | [Every reader takes a requirement written as a block](phase-1.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
|     | ↳      | Every reader of the SRS now takes a requirement written as a block beside the tables: the srs crate's parser, which every gate shares, and the evaluation's derived cases. No requirement changes, and no scenario comes off @pending. Rewritten as blocks on a scratch branch, the review section passed its gates and the local review, and its bundle showed no requirement changed. The srs kind's cap rises to 700 lines, a requirement may hold 50, six longer ones listed until each is split, and mdsmith checks a block's shape. |
| 2   | ✅     | [§2, §5, §5a and §7 written as blocks](phase-2.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
|     | ↳      | The 22 assumptions of §2.3 and the 66 requirements of §5, §5a and §7 are each written as a block, and none changes: main's review bundle shows each with main's text alone. The four files fall from 184,608 bytes to 62,879, and no line of a block passes 80 columns, where a row reached 2,772 characters. No scenario comes off @pending.                                                                                                                                                                                             |
| 3   | ✅     | [The room sections and §5d written as blocks](phase-3.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
|     | ↳      | The 67 requirements of the room family, LANE, the room collaboration and the room view, and of the peer network are each written as a block, and none changes: main's review bundle shows each with main's text alone. The four files fall from 204,921 bytes to 70,291, and no line of a block passes 80 columns, where a row reached 3,757 characters. No scenario comes off @pending.                                                                                                                                                  |
| 4   | ✅     | [§5c, §5e and §5f written as blocks](phase-4.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
|     | ↳      | The 89 requirements of the principal acts, provenance and trust, and pins, recall and restore are each written as a block, and none changes: main's review bundle shows each with main's text alone. The three files fall from 298,088 bytes to 70,944, and no line of a block passes 80 columns, where a row reached 9,037 characters. No scenario comes off @pending.                                                                                                                                                                   |
| 5   | ✅     | [§6, §6b and §10 written as blocks](phase-5.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
|     | ↳      | The 64 requirements of security, the boundary register's own and engineering quality are each written as a block, and none changes: main's review bundle shows each with main's text alone. The three drift cases that quoted §10's rows inject into its blocks and are caught. Every requirement of task 3's fourteen sections is now a block. No scenario comes off @pending.                                                                                                                                                           |
| 6   | ✅     | [The change log written as a list](phase-6.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
|     | ↳      | The SRS's change log is a list, its 48 entries each a version, a date and a summary one sentence a line, word for word as the table held them. The index falls from 611,025 bytes in 136 lines to 41,442 in 521, and an entry no longer repads the others. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                                                    |
| 7   | ✅     | [The delivery plan's milestones written as headings](phase-7.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
|     | ↳      | The delivery plan's nine milestones are each a heading, their scope and exit criteria a list of two fields wrapped at 80 columns, word for word as the table held them. The section falls from 67,639 bytes in 93 lines to 25,825 in 272, where a row reached 4,909 characters. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                               |
| 8   | ✅     | [The open questions written as a list](phase-8.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
|     | ↳      | The 53 open questions of §13.1 are each a list item, word for word as the table held them, the resolution path a field under each, wrapped at 80 columns. The section falls from 175,072 bytes in 82 lines to 41,197 in 564, where each row was padded to 3,072 characters. ASM-09's scenario reads OQ-01's item. No requirement changes, and no scenario comes off @pending.                                                                                                                                                             |
| 9   | ✅     | [The components, decisions, store tables and concerns as lists](phase-9.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     | ↳      | The reference architecture's 6 components and 10 design decisions, the store's 9 tables of §8.2 and Appendix A's 45 concerns are each a list item, word for word as their tables held them, their other columns fields under each. Their widest rows held 741, 1,178, 564 and 503 characters. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                 |
| 10  | ✅     | [The command-line interface written as a list](phase-10.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     | ↳      | The 83 commands of §9.5 are each a list item, word for word as the table held them, their purposes one sentence a line at 80 columns. The section falls from 134,889 bytes in 140 lines to 26,179 in 384, where each row was padded to 1,545 characters. The srs kind's line length is stern, so only a word may run past 80 columns. No requirement changes, and no scenario comes off @pending.                                                                                                                                         |
| 11  | ✅     | [Appendix B written as a list](phase-11.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     | ↳      | Appendix B's coverage of the ten invariants is a list, an item per invariant holding its row's requirement ids word for word, wrapped at 80 columns, where each row was padded to 860 characters. The appendix falls from 11,348 bytes in 35 lines to 4,522 in 72. Its gate reads the list. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                   |
| 12  | ✅     | [The MCP tools written as a list](phase-12.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
|     | ↳      | The 30 MCP tools of §9.2 are each a list item, word for word as the table held them, their priority, parameters, returns and limits fields under the tool's name, wrapped at 80 columns. The section falls from 46,675 bytes in 245 lines to 23,901 in 393, where each row was padded to 969 characters. The recall scenario reads the list. No requirement changes, and no scenario comes off @pending.                                                                                                                                  |
| 13  | ✅     | [§6's threat model in its own file](phase-13.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
|     | ↳      | §6.1, the threat model, moved word for word to a file of its own, 06a, on the stakeholder's ruling. Its 28 threats and 8 residual risks are list items where they were rows of up to 630 and 571 characters, and its assets and threat sources stay tables. §6 falls from 663 lines to 587, and 06a holds 179. The specialist that checks 06a landed first, in #179. No requirement changes, and no scenario comes off @pending.                                                                                                          |
| 14  | ✅     | [The review section written as blocks](phase-14.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
|     | ↳      | ENG-28 and ENG-32, the review section's two requirements, are each written as a block, and neither changes: main's review bundle shows each with main's text alone. ENG-28 holds 193 lines, the length the srs kind lists it at. No requirement table is left in the SRS. No scenario comes off @pending.                                                                                                                                                                                                                                 |
| 15  | ✅     | [The parser refuses a requirement table](phase-15.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
|     | ↳      | The srs crate's parser, which every gate shares, reads a requirement only as a block and refuses a requirement table with its file, its header's line and what to do. A drift case proves the parse gate catches one. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                                                                                         |
| 16  | ✅     | [The tools, the scenarios and the docs say requirement](phase-16.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
|     | ↳      | Where the tools, the scenarios and the docs called a requirement a row, or a section's requirements a table, they say requirement or block. The evaluation's derived case of a MUST added with no change to its scenario reads the requirement as a block alone. No requirement changes, and no scenario comes off @pending.                                                                                                                                                                                                              |
| 17  | ✅     | [The review's agents say requirement](phase-17.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
|     | ↳      | The SRS specialists, the generalists for specification and code, lang-gherkin, performance, test-engineer-end-to-end and the report sections say requirement where they said row, and the threat model's specialist takes its final text. Each reviewer component the change reaches passes its cases on its model: the 42 the evaluation plans and the security persona it left to another. No requirement changes, and no scenario comes off @pending.                                                                                  |
| 18  | ✅     | [SEC-31's purge receipt in a requirement of its own](phase-18.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
|     | ↳      | SEC-31's signed purge receipt is SEC-33, word for word, at the end of §6.2, so SEC-31 fits in 49 lines, under the srs kind's 50. Its scenario, Appendix B and C, the parse gate's count and the two citations of the receipt follow; no other citation of SEC-31 changes. No scenario comes off @pending.                                                                                                                                                                                                                                 |
| 20  | ✅     | [What a review keeps for the next in a requirement of its own](phase-20.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     | ↳      | What a review keeps for the next review of its pull request is ENG-37, word for word, after ENG-32: the findings the next carries, what it spent, which the next sums, and the outcome a comment's review reuses. ENG-28 falls from 202 lines to 166. Their citations, 31 drift cases and three scenario steps follow. No scenario comes off @pending.                                                                                                                                                                                    |
| 21  | ✅     | [What a review may spend and reuse in a requirement of its own](phase-21.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
|     | ↳      | What a review may spend and what it reuses is ENG-38, word for word, after ENG-37: each run's cost cap inside the pull request's, the generalist's reserve and the mass failure, the list of what it did not review, the answer keys, the answer store and what stalls. ENG-28 falls from 166 lines to 129. Their citations, 23 drift cases and seven scenario steps follow. No scenario comes off @pending.                                                                                                                              |
| 22  | ✅     | [How a review's runs end in a requirement of its own](phase-22.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
|     | ↳      | How a review's runs end and what it posts when one did not run is ENG-39, word for word, after ENG-38: a run cut off, one that stated nothing or did not run, one that was charged, the one run again after its backoff, the parts, the agents left out and the step that posts failing and saying why. ENG-28 falls from 129 lines to 93. Their citations, 20 drift cases, four steps, half of a fifth and 17 gate rows follow. No scenario comes off @pending.                                                                          |
| 23  | ✅     | [A specialist's report and its weighing in requirements of their own](phase-23.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
|     | ↳      | What a specialist's report is and how the review reads it is ENG-40, and how a generalist weighs those reports and how the review reads its weighing is ENG-41, word for word, after ENG-39. ENG-28 falls from 93 lines to 43 and leaves the srs kind's list. Their citations, 33 drift cases, two steps, three gate rows and the refusals step, split three ways, follow. No scenario comes off @pending.                                                                                                                                |
| 24  | ✅     | [The steps ENG-39 to ENG-41's scenarios lack](phase-24.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
|     | ↳      | ENG-39 to ENG-41's scenarios hold the steps their sentences lacked: a run killed at its deadline, how a report is assembled, the 20-line range, the report files and a partial weighing never stored. ENG-40 says a finding moves only by its withdrawal, and sets aside the note a withdrawal of nothing leaves. Seven drift cases prove the checks. No scenario comes off @pending.                                                                                                                                                     |
| 25  | ✅     | [LANE-01's rooms and branches in a requirement of their own](phase-25.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
|     | ↳      | LANE-01's sentences on rooms and branches are LANE-35, word for word, after LANE-15, so LANE-01 keeps the personal room and where each event is written in 33 lines, under the srs kind's 50. Its scenario, the citations of a room's creation, its id and its branches, Appendix B and C and the parse gate's count follow. No scenario comes off @pending.                                                                                                                                                                              |
| 26  | ✅     | [LANE-34's forge replies in a requirement of their own](phase-26.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
|     | ↳      | LANE-34's sentences on a person's reply to a forge issue item are LANE-36, after it, word for word but for the last, which each keeps for its own failures. LANE-34 keeps the issue link, the forge import grant and the imported items in 46 lines, under the srs kind's 50. Its scenario, the citations of an issue reply, M9's scope, Appendix B and C and the parse gate's count follow. No scenario comes off @pending.                                                                                                              |
| 27  | ✅     | [PRV-08's lines no one typed in a requirement of their own](phase-27.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
|     | ↳      | PRV-08's five sentences on the lines no one typed at a harness session's input are PRV-15, after PRV-14, word for word and in their order, with PRV-08's fields. PRV-08 keeps the rest in 47 lines, its user class within PRV-15's limits, and ENG-29 names PRV-15 as split off from what it guards. The record, the scenario rows, the citations, M1's and M7's scopes, Appendix B and C and the parse gate's count follow. No scenario comes off @pending.                                                                              |
| 28  | ✅     | [PRV-12's key event logs in four requirements](phase-28.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     | ↳      | PRV-12's sentences are four requirements, word for word and in their order, each with PRV-12's fields and its I2 security review sentence: PRV-12 keeps the key event logs in 49 lines, PRV-16 holds what counts, PRV-17 the lock and the recovery key, and PRV-18 what ParleyInn shows, audits and reports. ENG-29 names each part, and the srs kind lists no requirement past 50 lines. The record, the scenarios, the citations, the scopes and the appendices follow. No scenario comes off @pending, and the plan is done.           |
<?/catalog?>

## Acceptance Criteria

- [x] Every requirement under `docs/srs` is a block, and the parser
      refuses a requirement table
- [x] No line of a requirement runs past 80 columns but by its last
      word, as the stakeholder ruled on 22 November, and
      `mdsmith check .` passes
- [x] No requirement holds more than 50 lines, and the srs kind lists
      none
- [x] Each rewrite's review bundle shows no requirement changed, and
      its review approves within the pull request's budget
- [x] The scenario gate, the srs gates, the derived cases and the drift
      suite pass after every rewrite
- [x] Unit tests, clippy denying warnings and rustfmt pass
