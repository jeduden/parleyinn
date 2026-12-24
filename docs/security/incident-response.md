---
summary: >-
  What a maintainer does when a vulnerability report, a bad release, a
  leaked CI credential or a damaged record arrives (ENG-25).
---
# Incident response runbook

[SECURITY.md](../../SECURITY.md) holds the promises to reporters. This
page holds what a maintainer does to keep them.

## Maintainers

| Maintainer | Holds                                                     |
| ---------- | --------------------------------------------------------- |
| `@jeduden` | Repository admin, advisories, releases and the CI secrets |

ENG-25 asks for two active maintainers before v1.0, and there is one.
A second needs admin rights on the repository and a row here. Until
then nobody covers an absence, the five-day receipt included.

## First steps, for every incident

1. Keep it private. No public issue, pull request, branch or commit
   message names the flaw.
2. Open or accept a draft advisory under the repository's Security tab.
   It holds the timeline, the decisions and the evidence.
3. Name what is at risk: the [invariant](../srs/invariants.md) or
   requirement id, the affected versions, and the boundary in the
   [threat model](threat-model.md).
4. Copy workflow run logs and artifacts you need before they expire.

## A vulnerability report

1. Confirm receipt within five working days. The 90-day clock started
   when the report arrived.
2. Reproduce it with `HOME` and `PARINN_HOME` pointed at a temporary
   directory, never at a real record.
3. Rate it in the advisory. A broken invariant is a vulnerability,
   whatever the effort to reach it.
4. Write the failing test first, then the fix.
5. Fix it in the advisory's temporary private fork. GitHub runs no
   status check there and, when the advisory merges it, enforces none
   of `main`'s rules. So do not merge until `scripts/ci-local.sh` passes
   on the fix and a reviewer other than its author has approved it
   (ENG-21): an approving `scripts/review-local.sh` verdict, or a person
   added to the advisory. With neither, do not merge.
6. Merge from the advisory page, then watch `CI` pass on `main`. A red
   run stops the release.
7. A change to an invariant, or to a requirement ENG-29 names, still
   needs its ADR and a named security reviewer's approval.
8. Release, then publish the advisory, which also requests a CVE when
   you ask it to. Publish when the 90 days end even without a fix.

## A release

A release runs from the **Release** workflow's "Run workflow" button,
on `main` only. So a security fix ships as the next release cut from
`main`, with whatever else `main` holds. ENG-24's backport to the
latest minor release has no path once `main` carries a later minor
change; settle that before the first release.

## A bad or compromised release

1. Do not delete or move its tag. The tag ruleset refuses both, and
   the tag is evidence.
2. Edit the release notes to warn against it and to name the good
   version. Remove its downloadable assets if running them is harmful.
3. Check the published files with the commands in
   [SECURITY.md](../../SECURITY.md#verifying-a-release). A failure
   means the file did not come from `main`'s workflows.
4. If a workflow or a pinned action was at fault, fix it on `main`
   before releasing again. Signing is keyless, so there is no signing
   key to revoke.
5. Publish the advisory with the affected versions.

## A leaked CI credential

Replace the credential first, put the new value in the repository secret,
then read the run history for its use.

| Secret                     | What it can do                          | Replace it                                                                  |
| -------------------------- | --------------------------------------- | --------------------------------------------------------------------------- |
| `JEDUDEN_REVIEW_AGENT_KEY` | Approve pull requests as the review app | Delete the key in the GitHub App's settings, then add a newly generated one |
| `CLAUDE_CODE_OAUTH_TOKEN`  | Spend the Claude subscription           | Revoke it in that Claude account, then make one with `claude setup-token`   |

After a reviewer-key leak, check every pull request merged since the
leak for an approval the review runs did not post.

## A principal's record holds bad or secret content

Ask the node's principal to run these at a terminal on each node that
holds the writer's log.

1. `parinn quarantine add <selector> --reason <text>` takes the events
   out of recall and keeps the record (SEC-12). The executable takes one
   selector: `--run <run>`, `--range <range>`, `--writer <writer>`,
   `--author <seat>`, `--room <room>`, `--provenance <class>`, `--flag
   <flag>` or `--since <time>`, a time such as `2026-01-01T00:00:00Z`
   (test:
   `the_command_line_names_a_verb_one_selector_and_a_reason`).
2. For a secret, rotate it at its issuer first. Then `parinn purge
   <scope>` erases the stored copy. It cannot be undone, and on an SSD
   physical erasure is not guaranteed.
3. `parinn verify` exits 3 when the record fails an integrity check.
   Keep the home as it is and ask for that output.
4. `parinn uninstall` turns capture off and removes ParleyInn's hook
   and MCP registrations while the cause is open. It shows the change
   first.

## After

Add the cause to the advisory. Land a test that fails without the fix,
a threat-model row if a threat source was missing, and a changelog
entry under `docs/changelog/`.
