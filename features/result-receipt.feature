Feature: Engineering quality: result receipts (ENG)

  The scenarios for the requirements of SRS §10 on result receipts, one
  per requirement, tagged with its id and priority; the engineering
  requirements carry no Traces field. They live beside
  engineering.feature, which holds the rest of §10. A scenario still
  tagged @pending is declared but not yet written: its steps are bound
  when the plan that implements the requirement lands.

  @ENG-42 @P1 @pending
  Scenario: the editing node signs a result receipt of the own checks it recorded for a commit
    Given an isolated ParleyInn home on an ephemeral node with a token key and its token certificate
    And a repository whose default branch lists the checks "fmt" and "unit" and the device key that certified the token key
    And the entry of "fmt" declares what ENG-42 asks for reuse
    And an earlier passing own check of "fmt" whose tool result holds the digest of its input list
    When the agent runs "parinn result-receipt plan" on a commit
    Then it names "unit" to run, names "fmt" apart as reused and starts no program
    When "unit" runs as its own tool call of the editing run and fails
    And the agent runs "parinn result-receipt make" on that commit
    Then it first runs the ingest "parinn ingest --all" runs, itself and starting no program, and compares the record as one snapshot holds it
    And the result receipt opens with the result receipt's domain tag and is signed by the token key, with its token certificate
    And it holds the commit, its tree, the result of "unit" bound to the commit's tree, both results bound to their check entries in the list of checks by each entry's digest, the SHA-256 of its line's bytes without the line feed, each of evidence class "own check", the review outcome as written, the digests of the list of checks and the reviewer definitions, and the digest of the executable that signed it
    And it names the earlier result receipt it follows
    And it shows which results were reused and which ran fresh, each reused pass with its run, the tree it ran on, its input list and that list's digest
    And an input list whose digest that own check's tool result does not hold answers nothing
    When a transcript under the transcript roots cannot be ingested, or a hook observation of a harness session whose transcript is not found waits outside the record
    And the agent runs "parinn result-receipt make" on that commit again
    Then every result of the new result receipt is unbound and signed as "claim", named on stderr by its check's name with why, never its command, for the check to be run again, and counted and audited under "result_receipt_unbound"
    And neither command opened a socket or started a program
    And the default branch's device key list, under ".github/", holds one device key to a line, never one key per node, with its public keys, each naming its algorithm

  @ENG-43 @P1 @pending
  Scenario: the GitHub action is a stable interface that runs nothing the pull request supplies
    Given a parinn release with its GitHub action, both signed through Sigstore with provenance
    And a pull request whose tree carries its own list of checks, its own device key list and its own parinn executable
    When the default branch's workflow runs the action on the pull request's head
    Then the action runs the executable, the list of checks, the device key list and what each of its keys may answer of the default branch, never those of the pull request
    And it refuses an executable whose digest the default branch does not lock or whose Sigstore identity is not the release workflow's
    And it holds no model credential and no permission to write, and posts no forge approval
    And its inputs, outputs and exit statuses are those its documentation names, and a release that changes one follows semantic versioning and keeps a deprecated one for at least one minor release

  @ENG-44 @P1 @pending
  Scenario Outline: a result receipt is checked with no network, and each failing line is a refusal or a gap
    Given a result receipt signed for a pull request's head by a key the default branch lists
    When the receipt, or what it is checked against, is changed so that <change>
    And "parinn result-receipt check" runs on it with no network, no agent and no model credential
    Then it reports <outcome>, counted and named with its reason
    And the check opened no socket and started no program

    Examples:
      | change                                                       | outcome                                 |
      | nothing                                                      | an accepted receipt                     |
      | one signed byte differs                                      | a refusal                               |
      | its domain tag is a principal act's                          | a refusal                               |
      | its signing key is not on the default branch's list          | a refusal                               |
      | it is signed with Ed25519 alone                              | a refusal                               |
      | its key's line of the device key list has no ML-DSA-87 key   | a refusal                               |
      | a token key signs, certified by a listed device key          | an accepted receipt                     |
      | a token key signs, its certificate signed by an unlisted key | a refusal                               |
      | a token key signs, its certificate signed with Ed25519 alone | a refusal                               |
      | its executable digest is not one the default branch locks    | a refusal                               |
      | its list of checks is not the default branch's               | a refusal                               |
      | its commit is not the head under check                       | a refusal                               |
      | its tree is not its commit's tree                            | a refusal                               |
      | its reviewer definitions are not the default branch's        | a refusal                               |
      | a field the strict schema does not know is added             | a refusal                               |
      | it exceeds its size cap                                      | a refusal                               |
      | its review outcome approves on the author's own key          | the author's own word, no approval      |
      | a result's entry digest differs from the default branch's    | a gap for that check                    |
      | a required check has no passing own check                    | a gap for that check                    |
      | its review outcome fails the default branch's decision code  | a refusal                               |
      | an earlier result receipt it names is missing                | a refusal                               |
      | an earlier receipt gave another answer for the same input    | a refusal                               |
      | it carries a reused pass whose facts hold on the tree        | an accepted receipt                     |
      | a reused pass's input list does not match its digest         | a refusal                               |
      | a reused pass's check entry declares no reuse                | a refusal                               |
      | a file a reused pass rests on differs in the tree            | a refusal                               |
      | a name a reused pass found absent is in the tree             | a refusal                               |
      | a folder a reused pass listed holds another name             | a refusal                               |

  @ENG-45 @P1 @pending
  Scenario: the default branch's checks and review run again after every landing, and a contradiction stops result receipts
    Given a pull request that landed on a result receipt answering the check "unit" with a pass
    When the default branch's checks run again on the landed tree and "unit" fails for the same inputs
    Then the workflow opens a forge issue naming the receipt, its signing key, the check "unit" and both exit statuses
    When a later pull request's result receipt is checked before that issue is closed
    Then it answers no check, and every check of that pull request runs on the forge's CI
    When that issue is closed while the default branch still fails
    Then a result receipt still answers no check
    When the default branch's review runs again on the landed change and raises a blocking finding the receipt's review outcome did not hold
    Then the workflow opens a forge issue naming the receipt and the finding, counts it, and stops no result receipt
    And the second review holds a model credential of its own, its agents write nothing, and the workflow holds no permission to write but to open a forge issue

  @ENG-48 @P1 @pending
  Scenario Outline: an earlier pass answers a check for another tree only while everything it rests on holds
    Given a check whose entry on the default branch declares what ENG-42 asks for reuse
    And a watch program of the repository that writes the check's file-access report, and a core that only reads it
    When the check passes watched, and passes again as a restricted check of its input list
    Then the report holds what it opened, looked up, probed and listed, with a file's size where no digest tells it, and each program it started with its interpreter and loader
    And its pass is stored by the contents of the files it rests on, and its tool result holds the input list's digest
    When another tree holds every fact of the input list
    Then the pass answers the check as a reused pass, marked as reused, naming the run it came from, with its evidence class unraised
    When a tree changes only the contents of a file of the input list
    Then the check runs as a restricted check of that list
    And each file it tries to read or start is refused but those of that list, its build folder and its own temporary folder, beside /proc, /sys and /dev devices that hold no file
    And it stores no pass when its build folder holds a build at its start
    And if that fails, the check runs again watched in the same tool call, that outcome is the check's, and the failure is no retry and no answer
    And a new input list counts only after a restricted check of it passes
    When a tree adds a name the check found absent, or a name to a folder it listed
    Then the check runs watched
    When its command, a program it started or its environment differs
    Then the pass does not answer it
    When a ninth input list that names other things is kept for the check
    Then only the eight used last answer it
    When the check gives a pass and a failure for the same facts
    Then it is not reused again under that check entry, and the stop is counted and named with its reason
    When a watched check is one where <doubt>
    Then no pass of it is stored for reuse, and that is counted and named with its reason

    Examples:
      | doubt                                                      |
      | it failed                                                  |
      | it timed out                                               |
      | it was killed                                              |
      | it needed a retry                                          |
      | it is a test check that ran no test                        |
      | an input changed while it ran                              |
      | it was handed a file already open                          |
      | it left a process behind                                   |
      | it read another checkout or shared a build folder with one |
      | its tracking cannot be shown complete                      |

  @ENG-49 @P1 @pending
  Scenario: the forge's CI reuses only passes a pull request cannot forge, and a wrong one stops reuse
    Given passes kept from CI runs on the default branch, on this pull request and on another pull request
    When the forge's CI runs on the pull request
    Then it takes the watch program and the code that keeps and reuses passes from the default branch
    And it reuses only a pass of the default branch or of this pull request
    And neither the code under check nor a workflow that runs it with the default branch's rights can write where passes are kept
    And it runs at least one in ten, rounded up, of the passes it would reuse
    And it reuses none on a change to a path "CODEOWNERS" names
    When a check so run fails, or one fails on the default branch for facts a reused pass answered
    Then the workflow opens a forge issue, and CI reuses no pass until the default branch passes the check and that issue is closed
    And the stop is counted and named with its reason
    And a CI run on the default branch runs every check
