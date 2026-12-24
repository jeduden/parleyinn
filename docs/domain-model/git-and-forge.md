---
title: "Git and forge"
order: "08"
summary: >-
  Repositories, branches and commits, the forge, results with their evidence and proof classes, qualified links, comparisons, outcomes and verdicts.
---
# Git and forge

- **Repository**: A git repository, identified by its **repository identity**,
  a bound parentless commit of its default branch, the same on every node with
  a git clone, else a provisional node-local identity bound later by a
  structural event that names the identity it replaces (LANE-02). It has
  remotes and may carry room trailers in its commits and bundles as git refs.
- **Branch**: A git branch, identified by repository identity, remote URL and
  branch name (LANE-35). It belongs to the first of this node's principal's
  rooms whose branch link names it, concurrent links resolving by Room merge
  (LANE-35, LANE-31). So only that room takes a run's events on it (LANE-01),
  and the room trailer of each commit on it names that room (LANE-28). It moves
  only when a room enters or leaves those rooms or a concurrent branch link
  arrives (LANE-35); events recorded and commits made before it moves keep their
  room.
  Whether a link another principal's seat wrote may win a concurrent tie over
  one a seat of this node's principal wrote is open (OQ-46).
- **Commit**: A git commit.
- **Commit author**: Git's author of a commit, never a seat.
- **Worktree**: A git working tree on a node, where a run edits a branch; its
  repository's **git directory** is git's own store of objects and refs. Its
  repository identity is recorded by a structural event that names it by a keyed
  digest of its root path, so a node rebuilds which identity each worktree is
  bound to from its writer logs (LANE-02). That digest, with the fingerprint of
  the device key whose derived secret keys it, is the worktree's **worktree
  digest**: a start observation or a worktree match keeps it, when REC-28 can
  take one, never the path, so the record shows which harness sessions share a
  worktree (REC-28).
- **Worktree match**: A structural hook observation recorded before and after
  each `Bash` tool call of a planned check, holding the call's tool-use id and
  run (a subagent's when the hook input carries its `agent_id`, else the harness
  session's main run, REC-27), its worktree digest and hook order when REC-28
  can take them, the checked-out commit, its tree, and whether the worktree's
  tracked and non-ignored untracked files are exactly that tree: `matches`,
  `differs`, or `unknown` when that cannot be decided or the call runs in the
  background, never read as `matches` (REC-27). A change to an ignored file is
  not seen. It is no worktree checkpoint (Record): it carries no branch and no
  diff.
- **Forge**: The service that keeps remotes, issues, pull requests, reviews
  and branch protection, and approves and lands; its **forge reports** count
  as `asserted` (LANE-08). A **forge import grant** is the credential owner's
  widening principal act authorizing one named room to receive observations
  of one exact linked issue or branch. A branch is identified by repository
  identity, remote URL and branch name; its grant includes the associated
  pull request,
  reviews, branch protection and checks for that branch. The principal sees
  the target, room, forge account and current and future member scope before
  granting it. The grant binds a nonsecret credential handle to that account,
  target and room; the bridge resolves it to the exact credential it uses.
  The room record contains no token or reusable secret-derived verifier.
  A link or bridge enablement alone grants no disclosure. Only the issuing
  credential owner may revoke the grant. A node stops imports when it records
  or applies revocation; an observation recorded on a partitioned node before
  it learns of revocation remains recoverable with a concurrent revocation
  mark after sync. A **forge review item** is a review comment or
  response on a linked pull request, recorded from the forge as an untrusted
  `web` event with its forge, pull request, thread and item ids, asserted
  author, location, time, body and revision. The room shows it in the
  conversation as forge content, never as a post or an act by a room seat. A
  later edit or deletion is another event; earlier versions remain in the
  record, subject to redaction and purge.
- **Forge issue**: The forge's issue object, independent of any room or branch.
  An **issue link** connects a room to one forge issue by forge host,
  repository and issue id; it neither creates an intent nor changes trust or
  recall. A person may start from the issue by explicitly creating or choosing
  a room and adding this link; the issue's text never sets the room's intent.
  A **forge issue item** is a snapshot of the issue's title, body and
  state or one of its comments, with its forge, repository, issue and item ids,
  asserted author, time, body and revision. Under a grant, an importing member
  node records it as an untrusted `web` event in its device seat's writer in
  each authorized room. One issue linked to several rooms yields separate
  events, never a copied event or a reference into another room. A node whose
  principal has no member seat in a room cannot import there. Each room shows
  its own items with its conversation by address, never as posts or acts by a
  room seat. A later edit or deletion is another event; earlier versions
  remain, subject to redaction and purge.
- **Forge discussion item**: A forge review item or forge issue item,
  retaining which kind it is and its forge attribution.
- **Pull request**: The forge's review object for a branch.
- **Check**: A command executed, or expected to execute because one of the
  intent's criteria names it (LANE-20), on a tree, with whether it passed once
  it ends: its exit status, or, run as a tool call, its tool result's `is_error`
  (LANE-05); its **check state** is one of §9.7.2's. A check the forge reports,
  one of its **required checks** included, is a forge report, not a result. A
  **planned check** is one `parinn result-receipt plan` names to run for a
  commit's result receipt, run as its own tool call of the editing run (ENG-42).
  The **list of checks** is the file on the default branch that names each check
  a result receipt answers, one **check entry** to a line: the check's name, its
  command and, where it has one, its declaration for reuse: that the check's
  answer turns on no service, local or remote, and on no clock or chance
  (ENG-42). A check
  entry's digest, its **entry digest**, is the SHA-256 of that line's bytes
  without its line feed, so a result binds to the exact check entry it ran under
  and a changed command is another check entry (ENG-42).
- **Device key list**: The default branch's list of the device keys that may
  sign result receipts (ENG-42).
- **Result**: What a room's seats established: a check passing or failing on a
  **tree** (git's snapshot of a commit's files), or a claim stated in text. It
  names the intent version and carries one evidence class; it is derived from
  the events it rests on and addressed by the event recording whether its check
  passed or its claim's text.
- **Evidence**: The checks, CI attestations or text a result rests on.
- **Evidence class**: Of a result, ranked: `claim` < `own check` < `witness
  check` < `CI attested` (LANE-05).
- **Own check**: A check whose tool call and tool result capture recorded from
  the editing run's transcript on that run's node, passing or failing by its
  tool result's structural `is_error`, on the latest worktree checkpoint plus
  the edits recorded since, or, for a planned check, on its commit's tree when
  exactly one worktree match before its tool call and exactly one after both say
  `matches` for that commit and tree, no other tool call of any run in that
  worktree ran between them, as REC-29 decides, and none run in the background
  is still running (LANE-05). A result is **unbound** when no tree it was
  executed on is established: for a planned check, REC-27 did not record exactly
  one `matches` before and one after its call for that commit and tree, another
  tool call ran between them, as REC-29 decides, or one in the background may
  still run; for any other own check, the edits since its worktree checkpoint
  are not fully recorded. It counts as a `claim` (LANE-05).
- **File-access report**: What one execution of a check opened, looked up,
  probed and listed, the programs it started, and whether that tracking was
  complete (ENG-48). The watch program writes it; the core only reads it (I4).
  A check run so that its report is written is **watched**.
- **Watch program**: The repository's program that runs one check watched,
  writing its file-access report, or as a restricted check (ENG-48). It is no
  component and ships in no release (ADR-2612231100).
- **Input list**: The facts a passing check's pass rests on, taken from its
  file-access report: each file it opened and each program it started with a
  digest of its contents, each name it looked up or probed with what it found,
  each folder it listed with the names in it, its command and the environment it
  was given (ENG-48). The record holds its digest, not the list; a result
  receipt carries the list.
- **Restricted check**: A check run able to read and start only the files of one
  input list, its build folder and its own temporary folder, beside `/proc`,
  `/sys` and `/dev` devices that hold no file (ENG-48).
- **Reused pass**: A check's earlier pass answering for a tree it did not run
  on, because every fact of its input list holds there and its check entry
  declares what ENG-42 asks for reuse, always marked as reused (ENG-48). On a
  node it answers with the result of an earlier own check of that node; on the
  forge's CI it is an earlier CI run's pass, a forge report and no result.
  Reuse never raises an evidence class (§1.2).
- **Witness check**: A check re-run through the launcher, outside any agent
  context, on a fresh checkout of the exact commit, by a node whose **git
  identity** (the author and commit-signing identities its git configuration
  sets) authored no commit on the branch since it left its base (OWN-18).
- **CI attestation**: A check's exit status for the exact commit, signed by a CI
  key the room's owner enrolled and recorded in the room (LANE-05, LANE-22).
- **Result receipt**: The receipt (Record) of the own-check results the editing
  run's node recorded for one commit, each bound by digest to its check entry in
  the default branch's list of checks and keeping its evidence class, at most
  `own check` (ENG-42; the classes are LANE-05's), with the review outcome
  ENG-28 writes, unchanged, and the digest of the executable that signed it. The
  node's device key signs it or, on an ephemeral node, the token key its access
  token carries, with its token certificate, under a domain tag no principal
  act, post, pin or other receipt carries. It also holds, marked as reused, each
  earlier own-check result that answers a check for that commit, with its input
  list (ENG-48). No CI key signs it, so it is no CI attestation; `parinn
  result-receipt check` checks it with no network (ENG-44).
- **Landing**: Git or the forge merging commits into the repository's default
  branch or a branch the forge protects; a landing is never a verdict. A branch
  lands when its head lands.
- **Landing link**: The qualified link from a landed commit to a room, carrying
  a proof class, derived from the record alone (LANE-06).
- **Proof class**: Of a landing link. Proven: `same commit`, `same patch`, `same
  tree`. Not proven: `likely`, `asserted`, and `not proven` with a reason
  (LANE-06).
- **Room trailer**: The `ParleyInn-Room:` line ParleyInn adds to the message of
  each commit on a room's branch, naming the room; each `ParleyInn-Link:` line
  is a trailer link (LANE-28).
- **Qualified links**: Every link is named by what it connects: a branch link
  (room to branch), a pull-request link (branch to its pull request, derived by
  ParleyInn from forge bridge events), an issue link (room to forge issue), a
  criterion link (result to criterion), a range link (post or pin to an address
  range), a parent link (subagent run to parent run, naming the parent run's
  `Agent` tool call once that call's tool result names the subagent's agent id,
  and no other tool result or run of its harness session claims it, nor any tool
  result names it as continued, REC-02), a
  delegation link (delegating run to the delegate's run, under a delegation
  grant), an invite link (which connects nothing: it carries an access token), a
  landing link and a trailer link (commit to a pin, post or marked range).
  "Link" never stands alone, except in the link act (Room act).
- **Comparison**: A side-by-side view of two branches: each one's exposure,
  results and evidence. It picks no winner.
- **Outcome**: What a room's runs have produced so far: the heads of the
  branches it names, their results and evidence, as verdicts assess them.
- **Presentation**: What a seat put in the outcome window, such as a dev
  server's URL, a build artifact, a file or a diff, with the seat and branch
  (VIEW-22).
- **Verdict**: A person's `met`, `not met` or `needs changes` on one criterion:
  a `verdict` pin, recorded as a neutral principal act bound to the intent
  version, the heads of every branch the room names on the recording node, and
  the results and evidence shown (OWN-27). It goes stale when one of them
  changes, never because the room names a branch it does not list, on another
  node or later. A newer verdict of the same person on the same criterion
  supersedes it. Service accounts contribute evidence instead.
