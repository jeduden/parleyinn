Feature: Short-term and long-term seals, and the digest they and the record rest on
  # REC-30 to REC-32. REC-18 and REC-19 are in record.feature.

  @REC-30 @P1 @I6 @I8 @I10 @pending
  Scenario Outline: a long-term seal adds a post-quantum signature at the moments that must last, never delays a short-term seal, and follows a setting that a key rotation changes
    Given an isolated ParleyInn home
    And a witnessed run whose writer recorded an event, signed by its seat key, declaring the algorithm set Ed25519 and ML-DSA-87
    When the run appends events for 12 minutes and then stops
    Then each unsealed append is covered by a short-term seal within 2 s, an Ed25519 signature over the writer id, the seq and the chain head
    And a long-term seal, holding an Ed25519 and an ML-DSA-87 signature over the same bytes and naming both algorithms, was made at the run's stop and, while the run was active, every 5 minutes, the default interval
    And a long-term seal is also made at a seat-key rotation and before "<way out>" leaves the node
    And a long-term seal whose signing fails or overruns its budget is counted and audited, no short-term seal is delayed, and the next trigger tries again
    And "parinn status" shows the age of the writer's oldest short-term seal newer than its newest long-term seal
    And a verifier refuses a seal whose algorithm set the seat key does not declare, and a seal with one signature removed, and each refusal is counted and audited
    When the long-term algorithm setting is changed to a registry entry and the seat key is rotated
    Then the seals made before the rotation stay verifiable
    And the interval is a setting, a value above 1 hour is refused, and managed policy fixes it when it says so

    Examples:
      | way out                    |
      | a peer offer               |
      | a bundle                   |
      | a backup or an export      |

  @REC-31 @P1 @I1 @I10 @pending
  Scenario: every digest of the record is SHA-384 and names its hash, and a digest of an unknown hash is refused and counted
    Given an isolated ParleyInn home
    And a record of 40 events with seals and a canonical digest of a derived artifact
    When the person runs "parinn verify"
    Then the command exits 0
    And every digest of the hash chain, the commitments, the seals and the canonical digest is SHA-384, the range digest PRV-13 names, the audit chain's, a result receipt's and the release executable's stay SHA-256
    And "meta" records the hash and its encoding version
    And the registry reserves SHA3-384 and SHA-512 and no digest of either is accepted until its own version ships
    When one digest of the chain is rewritten to name a hash the verifier does not know
    And the person runs "parinn verify"
    Then the command exits 3, refuses that digest, and an audit entry and the failure count record the refusal

  @REC-32 @P0 @I1 @I6 @I8 @I10 @pending
  Scenario: the record is hashed and signed over strict MessagePack, and a second spelling is refused and counted
    Given an isolated ParleyInn home
    And a record of 40 events, one ingested from a transcript line whose tool input holds the float 0.1 and the integer 9007199254740993, and a canonical digest of a derived artifact
    When the person runs "parinn verify"
    Then the command exits 0
    And the hash chain, the commitments, the signed bytes and the canonical digest are each taken over the MessagePack encoding of the structured value
    And decoding each stored encoding and encoding the result gives the same bytes
    And that event's content holds both numbers digit for digit
    And a transcript line with a string past 64 MiB is recorded whole, verified in parts and never kept whole in memory
    And a hook observation and an MCP call value holding the same two numbers keep them digit for digit too
    And the audit chain's entries stay RFC 8785 JSON
    And an append whose value has no MessagePack encoding is refused, and an audit entry and the failure count record the refusal
    And a stored header nested 193 deep, one declaring a length past its bytes and one longer than 64 MiB outside event content are each refused before their value is built, with an audit entry and the failure count
    When one stored header is rewritten as a second spelling of the same value, with a longer integer form
    And the person runs "parinn verify"
    Then the command exits 3, refuses those bytes, and an audit entry and the failure count record the refusal
