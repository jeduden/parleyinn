Feature: Observability (OPS)

  The scenarios for SRS §5.10, one per requirement, tagged with its id,
  priority and traced invariants. A scenario still tagged @pending is
  declared but not yet written: its steps are bound when the plan that
  implements the requirement lands.

  @OPS-01 @P0 @I6
  Scenario Outline: every degraded operation is audited and counted
    Given an isolated ParleyInn home
    And an agent run with a Claude Code transcript "run-a"
    When <operation>
    Then an audit entry records "<expected>"
    And the entry that feeds "<counter>" names its operation and cause and stands for <cases> like cases, all of the second it gives
    And the counter "<counter>" increases by <cases>

    Examples:
      | operation                                                                                   | expected  | counter              | cases |
      | the hook "UserPromptSubmit" runs with a malformed JSON object                               | rejected  | hook_rejected        | 1     |
      | the transcript contains an AWS secret key and is ingested                                   | redacted  | redactions           | 1     |
      | the hook "SessionStart" runs past its 150 ms hook budget                                    | timed-out | hook_budget_exceeded | 1     |
      | the agent calls the MCP tool "event_expand" with a range above 8,000 estimated model tokens | truncated | recall_truncated     | 1     |
      | the hook "SessionStart" runs with an unreadable transcript path                             | failed    | hook_failed          | 1     |
      | the hook "SessionStart" runs with source "compact" and 2 pins over the pin budget           | dropped   | restore_pin_omitted  | 2     |

  @OPS-02 @P0 @I6
  Scenario: the audit log is an append-only hash-chained JSONL file that rotates with chain continuation
    Given an isolated ParleyInn home
    And an audit log that has reached its rotation size
    When the person runs "parinn counter ack" at a terminal
    Then the file "audit/audit-000002.jsonl" is created with mode 0600
    And its first entry's previous hash equals the hash of the last entry in "audit/audit-000001.jsonl"
    And every entry is RFC 8785 canonical JSON whose SHA-256 chain verifies with "parinn verify"
    When an append to "audit/audit-000002.jsonl" is cut short
    And the person runs "parinn doctor"
    Then the command exits 1
    And it names "audit-000002.jsonl" as ending in an unfinished entry
    When the person runs "parinn counter ack" at a terminal
    Then the file "audit/audit-000003.jsonl" is created with mode 0600
    And its first entry notes the length and SHA-256 of the unfinished entry in "audit/audit-000002.jsonl", whose bytes have not changed
    When the person runs "parinn verify"
    Then the command exits 0
    When a byte of the unfinished entry in "audit/audit-000002.jsonl" is changed
    And the person runs "parinn verify"
    Then the command exits 3

  @OPS-03 @P0 @I6
  Scenario: doctor fails while a failure counter has risen since the counters were last acknowledged, or the device key's recovery key is not the one to keep
    Given an isolated ParleyInn home
    And the person has acknowledged the counters at a terminal with "parinn counter ack", a neutral principal act
    When the hook "UserPromptSubmit" runs with a malformed JSON object
    And the person runs "parinn doctor"
    Then the command exits 1
    When the agent's tool call runs "parinn counter ack" with its standard input and output not a terminal
    Then the command exits 1
    When the person runs "parinn doctor"
    Then the command exits 1
    When the person runs "parinn counter ack" at a terminal
    And the person runs "parinn doctor"
    Then the command exits 0
    When the recovery key's entry in the key store holds another node's recovery key
    And the person runs "parinn doctor"
    Then the command exits 1
    And "parinn status" shows the recovery key as "mismatched"
    When the recovery key's entry in the key store is emptied
    And the person runs "parinn counter ack" at a terminal
    And the person runs "parinn doctor"
    Then the command exits 1
    And "parinn status" shows the recovery key as "missing"
    When the recovery key's entry in the key store cannot be read
    And the person runs "parinn doctor"
    Then the command exits 1
    And "parinn status" shows the recovery key as "unreadable"

  @OPS-04 @P1 @I6 @pending
  Scenario: the canary writes through the hook path and recalls through MCP
    Given an isolated ParleyInn home
    And deployment mode "automation"
    When the person runs "parinn canary"
    Then the command exits 0
    And the canary event was written through capture's ingest path and recalled through the MCP server's tool "event_search"
    Given the MCP recall path is broken
    When the person runs "parinn canary"
    Then the command exits 1

  @OPS-05 @P1 @I2 @I4
  Scenario Outline: structured JSON logs go to a local file or stderr and nowhere else, and a hook handler logs only to the home's log file
    Given an isolated ParleyInn home
    And logging is configured to <target>
    When the person runs "parinn ingest --all"
    Then every line written to <target> is a JSON object with "time", "level" and "msg"
    And the process opened no network connection
    When the hook "SessionStart" runs with an unreadable transcript path
    Then the hook handler writes nothing to stderr and opens no network connection
    And the home's log file records the failure as a JSON object with "time", "level" and "msg"

    Examples:
      | target                    |
      | the file "logs/parinn.jsonl" |
      | stderr                    |

  @OPS-06 @P1 @I6 @pending
  Scenario Outline: every failure of a component outside the core reaches the home's audit log and a named counter
    Given an isolated ParleyInn home
    And "<component>" is running
    When an operation of "<component>" is <expected>
    Then the home's audit log records the operation as "<expected>"
    And a named counter for it increases by 1
    And "parinn status" shows the failure outside any browser

    Examples:
      | component           | expected  |
      | room-view component | rejected  |
      | room-view component | coalesced |
      | launcher            | timed-out |
      | peer component      | dropped   |
      | publish component   | failed    |
      | bridge component    | failed    |

  @OPS-07 @P0 @I6
  Scenario Outline: every principal act taken on the node is noted in the audit log, and one the log takes no entry for stands, fails its operation and gets its entry once the log takes one
    Given an isolated ParleyInn home
    And a node on which every principal act a verb takes is permitted
    When the person takes the principal act of "<verb>" at a terminal
    Then the audit log holds one new entry of a principal act, which names the operation "<operation>" and says "<what the act did>"
    And that entry names the act's address, holds none of the act's content and feeds no counter
    And "parinn doctor" names no act owed its audit entry
    When the audit log takes no entry and the person takes the principal act of "<verb>" at a terminal
    Then the act stands in the record without an audit entry, and the verb fails naming its address
    And "parinn doctor" exits 1 and names that act as owed its audit entry
    When the audit log takes entries again and the person runs "parinn rebuild"
    Then the audit log holds one entry of that act
    And "parinn doctor" names no act owed its audit entry
    When the store still holds that act's entry as owed, as after a kill before it was struck off, and the person runs "parinn ingest"
    Then the audit log holds one entry of that act
    And "parinn doctor" names no act owed its audit entry

    Examples:
      | verb                                  | operation                | what the act did          |
      | parinn configuration accept           | configuration accept     | configuration accepted    |
      | parinn risk-acceptance record         | risk-acceptance record   | residual risks accepted   |
      | parinn risk-acceptance withdraw       | risk-acceptance withdraw | risk acceptance withdrawn |
      | parinn ingest --path                  | ingest                   | transcript path named     |
      | parinn uninstall                      | uninstall                | capture turned off        |
      | parinn capture on                     | capture on               | capture turned on         |
      | parinn counter ack                    | counter ack              | counters acknowledged     |
      | parinn pin add                        | pin add                  | pin added                 |
      | parinn pin edit                       | pin edit                 | pin edited                |
      | parinn pin unpin                      | pin unpin                | pin unpinned              |
      | parinn quarantine add                 | quarantine add           | quarantine added          |
      | parinn quarantine release             | quarantine release       | quarantine released       |
      | parinn repository bind                | repository bind          | repository identity bound |
