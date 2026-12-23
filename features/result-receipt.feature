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
    When the agent runs "parinn result-receipt plan" on a commit
    Then it names the checks "fmt" and "unit" and starts no program
    And no check that an earlier passing own check answers as a reused result is named to run
    When each check runs as its own tool call of the editing run, "fmt" passing and "unit" failing
    And the agent runs "parinn result-receipt make" on that commit
    Then it first runs the ingest "parinn ingest --all" runs, itself and starting no program, and compares the record as one snapshot holds it
    And the result receipt opens with the result receipt's domain tag and is signed by the token key, with its token certificate
    And it holds the commit, its tree, both results bound to the commit's tree and to their check entries in the list of checks by each entry's digest, the SHA-256 of its line's bytes without the line feed, each of evidence class "own check", the review outcome as written, the digests of the list of checks and the reviewer definitions, and the digest of the executable that signed it
    And it names the earlier result receipt it follows
    And it shows which results were reused and which ran fresh, each reused result with the tree it ran on, its input list and that list's digest
    And an input list with no own check in the record behind it answers nothing
    When a transcript under the transcript roots cannot be ingested, or a hook observation of a harness session whose transcript is not found waits outside the record
    And the agent runs "parinn result-receipt make" on that commit again
    Then every result of the new result receipt is unbound and signed as "claim", named on stderr by its check's name with why, never its command, for the check to be run again, and counted and audited under "result_receipt_unbound"
    And neither command opened a socket or started a program

  @ENG-43 @P1 @pending
  Scenario: the GitHub action is a stable interface that runs nothing the pull request supplies
    Given a parinn release with its GitHub action, both signed through Sigstore with provenance
    And a pull request whose tree carries its own list of checks, its own keys and its own parinn executable
    When the default branch's workflow runs the action on the pull request's head
    Then the action runs the executable, the list of checks, the keys and what each key may answer of the default branch, never those of the pull request
    And it refuses an executable whose digest the default branch does not lock or whose Sigstore identity is not the release workflow's
    And it holds no model credential and no permission to write, and posts no forge approval
    And its inputs, outputs and exit statuses are those its documentation names, and a release that changes one follows semantic versioning and keeps a deprecated one for at least one minor release

  @ENG-44 @P1 @pending
  Scenario Outline: a result receipt is checked with no network, and each failing line is a refusal or a gap
    Given a result receipt signed for a pull request's head by a key the default branch lists
    When the receipt is changed so that <change>
    And "parinn result-receipt check" runs on it with no network, no agent and no model credential
    Then it reports <outcome>, counted and named with its reason
    And the check opened no socket and started no program

    Examples:
      | change                                                       | outcome                                 |
      | nothing                                                      | an accepted receipt                     |
      | one signed byte differs                                      | a refusal                               |
      | its domain tag is a principal act's                          | a refusal                               |
      | its signing key is not on the default branch's list          | a refusal                               |
      | a token key signs, certified by a listed device key          | an accepted receipt                     |
      | a token key signs, its certificate signed by an unlisted key | a refusal                               |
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
      | a reused result's input list does not match its digest       | a refusal                               |
      | a reused result's check entry declares no such reuse         | a refusal                               |
      | a file a reused result rests on differs in the tree          | a refusal                               |
      | a name a reused result found absent is in the tree           | a refusal                               |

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
    Given a check whose entry on the default branch declares that it uses no local service
    And a watch program of the repository that writes the check's file-access report, and a core that only reads it
    When the check passes watched, and passes again as a restricted check of its input list
    Then its pass is stored by the contents of the files it rests on
    When another tree changes no file, name or listed folder of the input list
    Then the pass answers the check as a reused result, marked as reused, naming the run it came from, with its evidence class unraised
    When a tree changes a file of the input list
    Then the check runs as a restricted check of that list
    And if that fails, the check runs again watched without restriction, and that outcome is the check's
    And a new input list counts only after a restricted check of it passes
    And at most eight input lists are kept for the check
    When the check gives a pass and a failure for the same facts
    Then it is not reused again until a person allows it, and the stop is counted and named with its reason
    When a watched check ends in which <doubt>
    Then no pass of it is stored for reuse, and that is counted and named with its reason
    When the forge's CI runs on a pull request
    Then it reuses only a pass of a run on the default branch or of that pull request
    And it reuses none on a change to a path "CODEOWNERS" names
    And it runs at least one in ten of the passes it would reuse, and one that then fails stops all reuse until a person allows it
    And no workflow that runs with the default branch's rights on the pull request's code may write where passes are kept
    And a run on the default branch runs every check

    Examples:
      | doubt                                                      |
      | it failed                                                  |
      | it timed out                                               |
      | it was killed                                              |
      | it needed a retry                                          |
      | it ran no test                                             |
      | an input changed while it ran                              |
      | it was handed a file already open                          |
      | it left a process behind                                   |
      | it read another checkout or shared a build folder with one |
      | its tracking cannot be shown complete                      |
      | its check entry declares no freedom from local services    |
