---
summary: >-
  What a maintainer does about a vulnerability report, a bad release, a
  leaked CI credential, a compromised maintainer account, or a node's
  record that holds bad or secret content (ENG-25).
---
# Incident response runbook

[SECURITY.md](../../SECURITY.md) holds the promises to reporters. This
page holds what a maintainer does to keep them.

## Maintainers

| Maintainer | Holds                                                     |
| ---------- | --------------------------------------------------------- |
| `@jeduden` | Repository admin, advisories, releases and the CI secrets |

ENG-25 asks for two active maintainers before v1.0, and there is one.
A personal account owns the repository, so a second would be a
collaborator, who can neither merge a fix from an advisory nor publish
one. Two owners need an organization, and moving there changes the
repository name that the release workflow and SECURITY.md pin. Until a
second row stands here, nobody covers an absence, the five-day
confirmation included.

GitHub announces a private report only to a maintainer who watches the
repository for security alerts or for all activity. Keep one of the two
on.

## First steps, for every incident

A maintainer whose own account is compromised
[secures it](#a-compromised-maintainer-account) before anything else.

1. Keep it private. No public issue, pull request, branch or commit
   message names the flaw.
2. Open a draft advisory under the repository's **Security and quality**
   tab, or accept the reporter's as one. It holds the timeline, the
   decisions and what you found. The reporter reads every comment there
   that is not marked confidential.
3. Name what is at risk: the [invariant](../srs/invariants.md) or
   requirement id, the affected versions, and the boundary in the
   [threat model](threat-model.md).
4. Copy the workflow logs and artifacts you need before they expire.

## A vulnerability report

1. Confirm in the advisory, within five working days, that the report
   arrived. The 90-day clock started when it did.
2. Reproduce it with `HOME` and `PARINN_HOME` pointed at a temporary
   directory, never at a real home.
3. Rate it in the advisory. A broken invariant is a vulnerability,
   whatever the effort to reach it.
4. In the advisory's temporary private fork, write the failing test
   first, then the fix. Sign the commits, and open one pull request into
   `main`: a second open one blocks the merge.
5. GitHub runs no status check there and, when the advisory merges the
   fix, enforces none of `main`'s rules. Hold to them yourself. Merge
   only once `scripts/ci-local.sh --full` passes, with no gate skipped
   for disk or a missing core, and `scripts/review-local.sh` approves
   (ENG-21). A person's review may come on top, never instead.
6. Some changes cannot land this way: to an invariant, to a requirement
   ENG-29 names, or to a path [CODEOWNERS](../../.github/CODEOWNERS)
   names. They need the stakeholder's `/consent` on a pull request the
   reviewer app has read, and no app can read the private fork. The
   first two also need ENG-29's accepted ADR. Land them by a public pull
   request that does not name the flaw. Its diff is public at once, so
   open it only when a release can follow.
7. Merge from the advisory page and watch `CI` pass on `main`. A red
   `CI` stops the release. The fix is public from the merge on, so
   release at once.
8. Name the affected and the fixed versions in the advisory, request a
   CVE there if one is wanted, and publish it when the release is out.
   That deletes the private fork. When the 90 days end first, publish
   without a fix, unless you agreed another date with the reporter.

## A release

The **Release** workflow runs on `main` only and ships everything `main`
holds. Before 1.0.0, cut the fix as the next patch of the latest minor
release. That is ENG-24's backport, since a release may then change
formats and commands in place, each named in its upgrade notes (ENG-23).
From 1.0.0 on a patch may hold only fixes. Once `main` holds more, a
backport will need a release branch, which the workflow refuses today.

Join the changelog entries into that version's section in the fix's own
pull request. [CHANGELOG.md](../../CHANGELOG.md) has the command. Then
nothing has to land between the merge and the release.

## A bad or compromised release

1. Edit its notes to warn against it, without naming the flaw, and to
   name the version to use instead. Mark that version as the latest
   release. The bad one's tag and files cannot change, because releases
   are immutable.
2. Check the published files with the commands in
   [SECURITY.md](../../SECURITY.md#verifying-a-release). A pass shows
   that `main`'s workflows built a file, not that it is safe.
3. Publish the advisory with the affected versions.
4. When running it does harm, also take it down. Save its files and
   attestations. Delete the attestations, under **Actions** and
   **Attestations**, so that `gh attestation verify` refuses the copies
   people already have. Then delete the release. Its warning goes with
   it, and the signed checksums of a copy still pass, so the advisory
   must be out first. The tag stays, because the tag ruleset refuses to
   delete it, and the version number cannot be used again.
5. If a workflow or a pinned action was at fault, fix it on `main`
   before releasing again. Signing is keyless, so there is no signing
   key to revoke.

## A leaked CI credential

CI holds two credentials, both repository secrets, under **Settings**,
**Secrets and variables** and **Actions**. Replace the leaked one first,
then look for its use.

- `JEDUDEN_REVIEW_AGENT_KEY` is the reviewer app's private key. It can
  approve a pull request, post the `review-gate` check and write to the
  repository, which is enough to land a change to any path CODEOWNERS
  does not name. In the app's settings, under **Credentials** and **Key
  pairs**, make a new key and save it in the secret. Then delete the old
  one: GitHub refuses to delete an app's only key. Look for each approval
  and check since the leak that the **Review** workflow did not post,
  and for each commit the app pushed. Dismiss such an approval on an
  open pull request, since auto-merge can still land it. Review a merged
  one again.
- `CLAUDE_CODE_OAUTH_TOKEN` spends the stakeholder's Claude
  subscription. On claude.ai, under **Settings** and **Account**, log out
  of all devices, which also ends what `claude setup-token` made for CI.
  Only then run `claude setup-token` again, and save what it prints in
  the secret.

## A compromised maintainer account

1. From a computer you trust, follow GitHub's unauthorized access
   [guide](https://docs.github.com/articles/preventing-unauthorized-access).
2. Replace both CI credentials. A workflow on any branch could have read
   them.
3. In the repository, look for what you did not do: collaborators,
   webhooks, deploy keys, installed apps, releases and advisories. Start
   the **Nightly** workflow, whose `protection` job compares the rulesets
   with `.github/rulesets/`. It cannot see who may bypass a ruleset, so
   check that yourself.
4. Read each commit on `main` since the first sign of it. An admin can
   change `main`'s rules, or merge past them from an advisory. Treat a
   release cut in that time as a bad one.

## A node's record holds bad or secret content

Ask the node's principal to do this at a terminal, on each node that
holds the writer's log.

`parinn purge`, `parinn uninstall` and a quarantine that removes a pin
version from a restore block are widening acts. ParleyInn refuses them
while a run on the node leaves a
[residual risk](../srs/06a-threat-model.md) open that no risk acceptance
covers. Today every recorded run leaves them all open (OWN-22). The
principal decides whether to accept them with `parinn risk-acceptance
record`, and takes that back afterwards with `parinn risk-acceptance
withdraw`.

1. `parinn verify` comes first. When it exits 3, an integrity check
   failed. Stop there, keep the home as it is, and ask for the output in
   the advisory, never in public: it can name transcript paths.
2. `parinn quarantine add <selector> --reason <text>` takes the events
   out of recall and restore blocks and keeps the record (SEC-12). The
   command takes one selector: `--run <run>`, `--range <range>`,
   `--writer <writer>`, `--author <seat>`, `--room <room>`,
   `--provenance <class>`, `--flag <flag>` or `--since <time>`, a time
   such as `2026-01-01T00:00:00Z` (test:
   `the_command_line_names_a_verb_one_selector_and_a_reason`).
   A pin then restores by its newest version that is not quarantined, if
   it has one. The command names that version and its address, so
   quarantine it too when it is bad (test:
   `a_quarantined_pin_leaves_the_restore_block_until_its_release`). A pin
   version recorded later may still restore. When `parinn pin list` says
   `quarantined but still restores`, run `parinn quarantine add` with that
   selector again.
3. To stop capture while the cause is open, run `parinn uninstall`,
   however ParleyInn was installed. From then on the node's hook handlers
   and MCP servers, those already running included, record none of its
   runs' events (ADM-02). The MCP servers still record each recall and
   each pin candidate, in the device seat. When ParleyInn
   refuses it, take out what registers ParleyInn instead: the plugin
   through the harness's own plugin removal, a [managed
   install](managed-install.md) through its administrator, or its entries
   in the harness's settings. Then end the running harness sessions,
   since their runs are recorded until they end.
   Once a harness session that went on has ended, `parinn verify` exits
   non-zero and names its transcript, whose last lines the record lacks
   (ADM-09). `parinn capture on` turns capture on again. Ingest then
   resumes each transcript where it stopped and reads what was written
   meanwhile, and `parinn ingest` reads it even while capture is off, so
   before either end the harness sessions and delete every transcript the
   record must not hold.
4. For a secret, first rotate it at its issuer and end the harness
   sessions that hold it. Then `parinn purge <scope> --reason <text>`
   erases the stored copy (ADM-07). It cannot be undone, and on an SSD
   physical erasure is not guaranteed. The harness keeps the secret in
   its own transcript files (SEC-31), so the principal deletes each one
   that holds it.

## After

Add the cause to the advisory. Land a test that fails without the fix,
unless the fix brought one, and a threat-model row if a threat source
was missing.
