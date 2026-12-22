---
id: ADR-2612222200
title: "Consent is the one word /consent, bound to the diffs the review listed"
status: accepted
summary: >-
  The stakeholder's consent (ENG-21, ENG-29, ENG-34) is a pull-request
  comment that says only /consent, posted through no app and never
  edited. It covers the diffs the reviewer app's review before it
  listed, each by a digest, so a merge of main keeps it and an edit
  voids it. Naming paths in prose, and any non-blank comment consenting
  to an ENG-29 change, are gone. Accepted by its named security
  reviewer (ENG-29).
---
# ADR-2612222200: consent is one word, bound to a diff

Proposed and accepted on 22 December 2026 with the approval of Jan-Eric
(GitHub `jeduden`), the named security reviewer. It changes no
invariant's wording.

## Context

The stakeholder's consent was a comment that named each guarded path,
and it consented to those paths however they changed afterwards. It was
slow to write and easy to get wrong. For an ENG-29 change any non-blank
owner comment counted. A comment an agent posted through the
stakeholder's account was told apart only by the attribution line it
ends with, though GitHub marks every comment an app posted.

This changes what ENG-29 asks of a guarded change, so ENG-29 asks for a
named human security reviewer's approval.

## Decision

1. **One word.** A consent is an issue comment whose whole body is
   `/consent`, written by a code owner of main's `CODEOWNERS`.
2. **A human's.** A comment GitHub marks as posted through an app, or
   one edited after it was posted, is no consent. A review's body is
   none, since GitHub does not mark which app posted a review.
3. **What was listed.** The review's findings list every file that
   waits, and the posted review carries each file's diff digest on its
   last line, where no agent's text stands. A consent covers the digests
   of the reviewer app's last review before it, and nothing else.
4. **Bound to the diff.** The digest covers the file's whole diff
   section, context included, without hunk places or a text file's blob
   names. ENG-47's digest drops the context, so a changed line moved
   elsewhere in a file would keep its consent; this one does not.

## Alternatives

- **Name the paths in prose, as before.** Slow to write, and the consent
  outlives any later change to the path.
- **`/consent` on the head, with no digest.** Every push, a merge of
  main too, would void it.
- **ENG-47's diff digest.** It reads only added and removed lines, so a
  line moved within a file would keep its consent.

## Consequences

- A merge of main keeps a consent unless it changes a consented file's
  hunks; then one more `/consent` is asked for.
- A consent can answer a review that lists a newer head than the one
  the stakeholder read, when the review lands while they are reading.
- An agent holding a GitHub token no app issued, such as a GitHub
  personal access token, posts comments GitHub does not mark. This
  decision does not tell those apart.
- Consents written as prose on open pull requests stop counting
  (ENG-23: before 1.0.0, no migration).
