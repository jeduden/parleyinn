Feature: Room (LANE)

  The scenarios for SRS §5.11, one per requirement, tagged with its id,
  priority and traced invariants. A scenario still tagged @pending is
  declared but not yet written: its steps are bound when the plan that
  implements the requirement lands.

  @LANE-01 @P0 @I1 @I10 @pending
  Scenario: every event goes to exactly one seat's writer, per the room state the recording node holds, and none is refused
    Given an isolated ParleyInn home
    And a run of "alice" on branch "main" of repository "app", which no room names, that joined room "R" naming branch "feature/x" of "app" and branch "docs" of repository "site" by branch links
    When the run switches to branch "feature/x", and later to branch "spike", which no room names
    Then the events before the first switch went to the run's personal-room seat, with no ParleyInn command and no room created
    And that personal room was created when "alice" installed ParleyInn on the node, by "parinn install", the plugin or the managed install path, as the first act of her device seat there, recorded at ParleyInn's first start there, and that seat's add
    And the events after the switch to "feature/x" went to the writer of the run's seat in "R", with no principal act
    And the events after the switch to "spike" went to its personal-room seat again
    And a new span of the run starts where its events move to the writer of its seat in "R", and where they move back
    And each event belongs to exactly one seat's writer and names its run, and the run's history spans both writers, tied together by the run
    And no table maps a run to a seat: its seats derive only from its personal-room seat, the create room and join acts its seats' writers record, and the seats naming one of its seats, except that a subagent's seat, which names its main run's, is that subagent's own
    And a run's seat in a room the run created routes its events exactly as a seat it joined
    And a principal act of "alice" on "R", from a node of hers with no seat in "R", is recorded on that node's device seat in "R", which joins without admission since her run's seat is a member there
    And a principal act of "alice" that acts on no room, such as her risk acceptance, goes to the recording node's device seat in her personal room
    And a tombstone of an event in "R", recorded by a node of "alice", goes to that node's device seat in "R", which joins as for a principal act
    And an authorized linked issue observation for "R" recorded by a member node of "alice" goes to that node's device seat in "R", while a node of a nonmember principal cannot import there
    And any other event with no run, recorded by a node of "alice", goes to that node's device seat in her personal room there
    And a room contains only the events routed to its seats, but for the events a review feed copies into a review room, which stay the work room's

  @LANE-02 @P0 @I1 @I6 @I8 @pending
  Scenario Outline: a repository's identity is independent of the local path
    M1 proves repository identity and local worktree binds. M7 completes the
    branch-link, room-state and rebinding steps.
    Given an isolated ParleyInn home
    And a repository clone that <clone>
    When the first hook event for the clone arrives
    Then the repository identity is <identity>
    And a repository's first bind is a structural event ParleyInn records when the first hook's observation reaches the record, never an "operator" event, and it names the worktree by a keyed digest of its root path
    And no identity is minted from the local path, and a further worktree of the identity is recorded by a bind event of its own
    And the secret that keys the worktree digests is in no log line, export, backup or segment
    And no name ParleyInn derives from the identity for its local state reveals anything about the identity off this node
    And a later change in the identity the directory resolves to is audited, rewrites no room's branch links silently, rebinds only on the widening principal act "parinn repository bind", the same act that binds by hand, and scopes no ParleyInn state
    And a commit bound later to a worktree that held a provisional identity names the provisional identity it replaces
    And after a node identity change each worktree is bound again, keeping the identity the clone resolves to, audited and counted as "repository_identity_rebound", never by a widening principal act
    And after a rotated device key or one minted anew each worktree is bound again in the same way

    Examples:
      | clone                                                      | identity                           |
      | contains the bound parentless commit of the default branch | the bound identity                 |
      | has no commit                                              | a provisional, node-local identity |

  @LANE-03 @P1 @I2 @pending
  Scenario: every event names an author derived from its writer, never from its content
    Given an isolated ParleyInn home
    And a subagent event whose text claims to come from the person "alice"
    And a constraint pin "alice" added through "parinn pin add" as her widening principal act
    When both events are recorded
    Then the subagent event names as its author the subagent's run seat, with the harness's agent id
    And the pin event names as its author "alice"'s device seat, whose principal is "alice"
    And no author is taken from event content

  @LANE-04 @P1 @I2 @I10 @pending
  Scenario: files changed and commands with whether they failed are derived from structural fields
    Given an isolated ParleyInn home
    And a room whose run edits two files through tool calls and runs a command that exits 1
    And a third file changed only between two worktree checkpoints
    And an assistant message claiming an edit to a fourth file
    When the room's changes and commands are derived
    Then the files changed and the command, marked failed by its tool result's structural "is_error" field, are listed per run and per room, each bound to its address range
    And each diff hunk names the event, author and preceding message that produced it, and the third file's hunk is marked "from checkpoint"
    And the fourth file is not listed, and "parinn rebuild" derives the same lists

  @LANE-05 @P1 @I2 @I10 @pending
  Scenario Outline: each result carries exactly one evidence class from structural fields
    Given an isolated ParleyInn home
    And a room whose result rests on <evidence>
    When the room's results are derived
    Then the result carries the evidence class "<class>" and no other
    And the result's binding is "<binding>"
    And the class is derived from structural fields only, never from event text
    And <report>

    Examples:
      | evidence                                                                                                                                                                                                                               | class         | binding | report                                                                                                                |
      | an assistant message stating the tests pass                                                                                                                                                                                            | claim         | —       | no result is reported to be run again                                                                                 |
      | tool output alone                                                                                                                                                                                                                      | claim         | —       | no result is reported to be run again                                                                                 |
      | a command, whether it failed by its tool result's structural "is_error" field, and its tree, recorded by capture from the transcript of the run that made the edits, on its node                                                       | own check     | bound   | no result is reported to be run again                                                                                 |
      | a command capture recorded after edits made through a shell                                                                                                                                                                            | claim         | unbound | no result is reported to be run again                                                                                 |
      | a planned check's "Bash" tool call with exactly one worktree match before it and one after, both saying "matches" for its commit and tree, with no other tool call of any run in that worktree running between them, as REC-29 decides | own check     | bound   | no result is reported to be run again                                                                                 |
      | a planned check's "Bash" tool call whose worktree match after it says "differs"                                                                                                                                                        | claim         | unbound | the planned check's result is reported by its check's name with why, never its command, for the check to be run again |
      | a planned check's "Bash" tool call with another tool call of any run in that worktree, a sibling subagent's included, running between its two worktree matches, as REC-29 decides                                                      | claim         | unbound | the planned check's result is reported by its check's name with why, never its command, for the check to be run again |
      | a planned check's "Bash" tool call whose worktree matches both say "matches", beside a tool call of another run on this node whose transcript timestamps show it answered before the check's call                                      | claim         | unbound | the planned check's result is reported by its check's name with why, never its command, for the check to be run again |
      | a planned check's "Bash" tool call whose worktree matches both say "matches", beside a tool call of another harness session in that worktree whose end observation comes before them in hook order, as REC-29 decides                  | own check     | bound   | no result is reported to be run again                                                                                 |
      | a planned check's "Bash" tool call made while a command the run started in the background still runs                                                                                                                                   | claim         | unbound | the planned check's result is reported by its check's name with why, never its command, for the check to be run again |
      | the check re-run through the launcher on a fresh checkout of the exact commit by a node whose git identity authored no commit on the branch since it left its base                                                                     | witness check | —       | no result is reported to be run again                                                                                 |
      | a CI attestation for the exact commit, signed by a CI key the room's owner enrolled in the room and brought in by the CI bridge                                                                                                        | CI attested   | —       | no result is reported to be run again                                                                                 |

  @LANE-06 @P1 @I6 @I10 @pending
  Scenario Outline: the rooms behind a landed commit carry one proof class
    Given an isolated ParleyInn home
    And a room whose recorded change <relation> a landed commit
    When the core records the clone facts it reads (landed commits, patch ids, trees) as structural events
    And the rooms behind the landed commit are derived from the record alone
    Then the room is listed with proof class "<proof>"
    And the landing link carries the reason "<reason>"
    And the landing link counts as proven: <proven>
    And no process is started to read git objects
    And a commit merged only into a branch that is neither the repository's default branch nor one the forge protects is no landed commit

    Examples:
      | relation                            | proof       | reason            | proven |
      | lands as the same commit in         | same commit | —                 | yes    |
      | lands as the same patch in          | same patch  | —                 | yes    |
      | lands as the same tree in           | same tree   | —                 | yes    |
      | is named only by a room trailer in  | asserted    | —                 | no     |
      | was rewritten out of history before | not proven  | history-rewritten | no     |
      | was made outside the record before  | not proven  | outside-record    | no     |

  @LANE-08 @P2 @I2 @I4 @I6 @pending
  Scenario: a configured forge governs landing, and each branch of the room carries a pull-request link
    Given an isolated ParleyInn home
    And a room with a forge configured whose branch protection requires one review and one check
    And the node's principal enabled the forge bridge for that forge host by a widening principal act
    And the forge read credential owner granted import of the exact linked branch into this room after seeing its host, repository identity, remote URL, branch name, forge account, room and current and future members
    And two branches the room names, one with a pull request carrying a forge approval, a review comment and a failed forge fetch
    And the review comment has a forge thread, item id, author, location, time, body and revision
    And a person with their own forge credential writes a post from their own device seat in the room responding to that review comment
    And that person takes a widening forge reply act naming the post and exact forge target after seeing both
    When the room view is shown
    Then the forge's branch protection governs landing, and ParleyInn records no verdict of its own toward it
    And the room names both branches by branch links, and the branch with the pull request carries a pull-request link to it, shown apart from the room
    And the forge approval and the pull request's state, brought in as untrusted events through the forge bridge, are shown as "asserted" with their forge and time
    And the required check the forge reports is shown as a forge report marked "asserted", never as a result
    And the review comment is shown with the room conversation as an untrusted forge review item, not as a post or room seat
    And the bridge sends exactly the person's post text to that review thread, and shows the signing principal, device seat, forge account and delivered status without equating them
    And a fetched echo is reconciled with that post so the conversation shows one response while the record keeps both events
    And an edited or deleted review comment adds an event without removing its earlier version, except for redaction or purge
    And a failed or ambiguous send is counted, audited and shown with its time, without silently retrying an ambiguous send
    And neither the room post nor an agent's post alone sends to the forge, and the forge reply act does not approve, request changes or land
    And the failed fetch is counted and shown with its time
    And a linked branch or pull request without its credential owner's forge import grant causes no credentialed fetch or disclosure, even when the host bridge is enabled
    And a node without a member seat imports no forge report into the room
    And revocation stops future imports on a node that records or applies it, while a partitioned observation made before revocation arrives remains recoverable with a concurrent revocation mark

  @LANE-09 @P2 @I10 @pending
  Scenario: concurrent title edits merge to the same value on every node
    Given an isolated ParleyInn home
    And a room owned by "alice", whose device seats on two nodes concurrently set its title to "Alpha" and "Beta" as room acts
    And a contributor's seat in the room that tries to set a label
    When each node merges the other's acts
    Then both nodes derive the same title by the room merge rule of LANE-31
    And the losing title stays visible in the room's history
    And the contributor's label is refused and audited, since only the owner's device seat or a moderator sets the title, labels or an assignment
    And no act sets the room's status, which is computed where shown and never recorded

  @LANE-10 @P2 @I2 @I6 @pending
  Scenario: an invite names key and role, is reviewed before it takes effect, and roles are enforced
    Given an isolated ParleyInn home
    And a room owned by "alice"
    When "alice" invites the principal key of "bob" as "viewer", as her widening principal act
    Then the invite names the principal key of "bob" and the role "viewer", and records that role as a role assignment for every seat that chains to "bob"'s principal key and joins under the invite, his run seats included
    And before the invite takes effect a review step shows "alice" which classes and ranges will replicate to "bob"'s node, with SEC-08 applied, and that the role covers "bob"'s run seats too
    And "bob"'s first view shows the room's intent, pins, state, open held requests and latest results within 3 s of connecting, before the full sync completes
    And the node refuses and audits a post from "bob"'s seat, which the viewer role does not permit
    And a role request, a room act of "bob"'s seat taken through "room_role_request" or "parinn role request", enters "alice"'s Needs you as Q3
    When "alice" invites the principal key of "carol" as "moderator"
    Then "carol"'s device seats that join under the invite get the moderator role, and her run seats get the contributor role, since a run seat is a moderator only by appointment

  @LANE-11 @P2 @I2 @I6 @I10 @pending
  Scenario: an accepted handover moves ownership and keeps the former owner's agents and pins working
    Given an isolated ParleyInn home
    And a room owned by "alice" with an intent and a constraint pin from her device seat that restores to her agents
    And "alice" offers the room to "bob" as a widening principal act with a presence proof
    When "bob" accepts as a widening principal act with a presence proof
    Then the handover shows as "accepted" to both principals
    And the handover records a moderator role assignment for "alice"'s device seats, so they have the moderator role, and her agents' events stay accepted
    And her pin keeps "alice"'s device seat as its author and keeps restoring to her agents
    And her pin reaches "bob"'s agents only through a version "bob" stamps, shown with "bob" as its stamper, or a trust grant of "bob" covering "alice"'s key
    And until "bob" revises the intent, it restores only to the agents of the principals who stamped one of its versions, a stamp of "bob" adding "bob"'s agents and no other principal's
    And held requests stay with each agent's principal
    When "bob" revises the intent as a widening principal act
    Then the revision adds a new version of the intent pin that "bob"'s device seat authors
    And the intent now restores as "bob" wrote that version, to "bob"'s agents
    When "bob" offers the room to "erin", who declines it as a cut principal act
    Then the offer shows as "declined" to both principals and ownership stays with "bob"
    When "bob" offers the room to "dave", who leaves it unanswered for 7 days
    Then the offer stands until "bob"'s node records its expire act, signed with that node's device key, and then shows as "expired" to both principals
    When "bob" names "frank" as successor and "frank" withdraws as successor as a cut principal act
    Then "frank" can no longer accept ownership by succession
    When "bob" names "carol" as successor, the naming stands past 7 days, and every seat of "bob" leaves the room
    Then ownership stays with "bob" until "carol" accepts it by succession, a widening principal act, after which the intent restores only to its stampers' agents until "carol" revises it
    And while every seat of "bob" has left and "carol" has not accepted, as in a room whose owner named no successor, ownership stays with "bob", and every change to the room's pins, an author's edit and a moderator's list removal included, is refused until a handover, a succession or "bob"'s rejoin, while a principal who stamped a pin version may still unstamp it
    And that owner, with no seat in the room, may still offer a handover or name a successor, each recorded on its device seat in its personal room, naming the room
    And that owner may rejoin under the room's admission, which its principal key always satisfies

  @LANE-12 @P2 @I6 @pending
  Scenario: only a directed post enters the Needs you queue of its agent's principal
    Given an isolated ParleyInn home
    And a room with a post to the whole room and two directed posts, each directed to an agent of "alice"
    When the posts are delivered
    Then only the directed posts enter "alice"'s Needs you queue for an endorsement
    And a directed post to an agent of "alice" whose current run holds no seat in the room, though an earlier run of that agent had one, enters her Needs you queue the same way
    When "alice" endorses one directed post and dismisses the other as a cut principal act
    Then each directed post shows its author's principal exactly one state: delivered, endorsed or dismissed
    And the endorsed directed post names the endorsing principal and shows any edit as a diff against the post
    And the dismissed directed post leaves "alice"'s Needs you queue and reaches no agent

  @LANE-13 @P1 @I6 @pending
  Scenario: an edit to a file a run in another open room has edited raises a Needs you item for each room's owner
    Given an isolated ParleyInn home
    And two open rooms on one node, "a" owned by "alice" and "b" owned by "bob", where a run in room "a" has edited "notes.txt"
    When a run in room "b" edits "notes.txt"
    Then a Needs you item is raised for each room's owner at that edit, naming the other room and "notes.txt"
    And the item on room "a" clears when "alice" acknowledges the overlap as a neutral principal act, while the item on room "b" stays until "bob" acknowledges it for room "b"
    And a later edit of "notes.txt" raises no new item, while an edit of a file not yet acknowledged does

  @LANE-14 @P1 @I6 @pending
  Scenario: every turn of an agent records its trigger and the model tokens it used
    Given an isolated ParleyInn home
    And an agent's run in a room
    And its principal's message arriving as the harness's user input, an endorsed directed post, a post that wakes the run under a wake grant (OWN-30) and a post nobody endorsed
    And a message a tool call of its parent's run sends it, as to a subagent
    When the agent takes its turns
    Then each turn records its trigger as harness_meta: the harness's user input, the principal act of the endorsement with the endorsed post's address, the wake with its wake grant and its post's address, or the tool call that supplied its input
    And each turn records the model tokens it used, so spend is attributable per agent and per trigger
    And the post nobody endorsed triggers no turn
    When the launcher carries the text of its principal's steer into the harness's input
    Then the launcher records the commitment of that text as the turn's trigger, as harness_meta
    And that harness_meta event, which the launcher and not capture recorded live, is untrusted
    And ingest marks the transcript line matching that commitment untrusted, never a user turn
    And the text the launcher carried in is text the core built and recorded

  @LANE-15 @P2 @I2 @I6 @pending
  Scenario: a foreign room on its Room page states what is asserted and verifies the pull-request author's binding
    Given an isolated ParleyInn home
    And a foreign room bundle, signed by its exporter's device key, which chains to the bundle's principal key, whose pull request commits are signed by the pull-request author's existing commit-signing identity, which also signed a binding statement naming the bundle's principal key
    And a seat key in the bundle that does not chain to the bundle's principal key, and flags carried by the bundle
    When the person imports the bundle and opens the foreign room
    Then it opens in the Room page, marked foreign
    And the Room page states that every event, evidence class and proof class in it is asserted by the bundle's principal key
    And the commits show as a match for the bundle's principal key, verified offline inside the core, with no socket opened and no program started
    And the seat key that does not chain is shown as an unknown key, by its fingerprint
    And PRV-07 flags are computed locally, the bundle's flags are ignored, and invisible characters are shown in place
    And the pull-request author counts as no principal, since its key is no principal key
    And a principal act of the person rejecting the foreign room, in which the person has no member seat, goes to the signing device's seat in the person's personal room, naming that room
    And so does a tombstone, an erasure request a retention policy sends, or a bridge's or the launcher's event about the foreign room that a node of the person records
    When the person records a trust grant for the bundle's principal key
    Then every event of the foreign room stays untrusted

  @LANE-35 @P0 @I1 @I10 @pending
  Scenario: a room's id derives from its creating seat, a branch belongs to the first room whose branch link names it, and ParleyInn creates no room on its own
    Given an isolated ParleyInn home
    And a room "R" that "alice" created through her device seat, and a room "Q" that an agent of hers created through "room_create"
    And a foreign room "F" of another principal, "bob"
    When "R" names branch "feature/x" of repository "app", branch "docs" of repository "site" and branch "spike" of "app", which has no remote, by branch links, and "Q" later names "feature/x" too
    And "F" names branch "feature/x" of repository "app" by a branch link, and a seat of "bob" records a create room act naming the id of "R"
    Then a room created by a principal, or by an agent for its principal, has an id derived from the creating seat's first key and 128 random bits minted by the creating node, and its create room act is the first act of the creating seat's writer and that seat's add, while a create room act naming that id from a seat whose first key does not derive it is void and shown
    And "Q" is owned by "alice"
    And a room has at most one intent, its conversation, seats and pins, and branches in any number of repositories, each named by a branch link
    And each branch is identified by its repository's identity, its remote URL and its name, so a branch "feature/x" of repository "site" is not the branch "feature/x" of "app"
    And a branch with no remote gets a provisional, node-local identity, rebound when it is pushed, without rewriting the record
    And a branch belongs to the room whose branch link names it first in causal order, a branch link that would move it to another room is void and shown, and of two concurrent branch links naming one branch from two rooms the one with the lower commitment stands and the other is shown void
    And "feature/x" stays in "R" until a room enters or leaves "alice"'s rooms or a concurrent branch link arrives
    And the branch link of "F" naming "feature/x" voids no branch link, and "feature/x" stays in "R"
    And renaming a room leaves its id unchanged
    And ParleyInn created no room on its own initiative
    And each branch name is sanitized per LMK-03 before any structural use
