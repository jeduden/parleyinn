Feature: Trust through a principal key, and where a revocation cuts a key
  # PRV-10. The other PRV scenarios are in provenance.feature.

  @PRV-10 @P1 @I2 @I8 @pending
  Scenario Outline: an "operator" event from another node is trusted only through a key chain rooted in the principal key of this node's principal
    Given an isolated ParleyInn home
    And this principal's offline principal key certified the device key of its node on a laptop with scope "allow, deny, pin" and maximum rule level "act when told", and the device key of its paired phone with the scope "allow, deny"
    And the laptop's device key certified a token key that certified the device seat key and a run seat key of a token-key-only ephemeral node, limited to an access token's rooms, that node's own personal room and the access token's expiry
    When an event <event> arrives from another node
    Then the event is <expected>
    And the token-key-only node, whose device seat its token key certified, signs no principal act and no expire act
    And an unstamped constraint pin from the device seat of a token-key-only node, this principal's or one of a principal its trust grant covers, in a room whose pins restore to this principal's agents, is stated in their restore blocks only by count, room id and key fingerprint, with no text, audited
    And the paired phone may read, and allow or deny held permission requests, and nothing else
    And a service account's principal key that a person, another service account or managed policy listing it certified counts as that service account's own principal, while only a principal key never certified counts as a person's, and a service account whose certificate is revoked stays a service account
    And a service-account certificate counts only once the certified principal key countersigns it, and each managed-policy listing and each removal of one is recorded as a structural event that enters the node's key set
    And every revocation of a device key, a seat key or an access token is a signed event that replicates like any other, and names, for each writer whose seat key the revoked key is or certified, itself or through a token key, the last seq it accepts and the chain head there
    And two nodes that hold the same revocations, none refusing another, accept the same events of the revoked key, whether an event or the revocation reached each node first
    And of two revocations of one key that both count, neither refusing the other, the lowest seq holds for each writer, and a writer one of them does not name has no accepted event
    And an event past that seq that the node already held stays in its record and in the search index, which recall reads, untrusted and shown as past the revocation, and counts in no other derived artifact
    And a key or certificate the revoked key issued counts only when an accepted event records it
    And revoking the laptop's device key shows, before it is confirmed, which pins and acts this node holds that it stops counting
    And a revocation of a seat key or an access token keeps the class OWN-11 gives it, and is a widening principal act when the last seq it names for a writer removes a pin from a restore block
    And a seat key the laptop's device key certified for a room chains principal key → device key → seat key
    And a seat certificate the laptop's device key made before the principal key certified it stays valid, and its seat key chains the same way
    And a post from a device seat of this principal, on this node or another, whose device key the principal key certified, is trusted within that key's scope
    And a principal act the laptop's device key signed, and a post or pin from a device seat it certified, derives the same trust level on each node of this principal holding the same writer logs
    And an "operator" event a writer of another principal wrote is untrusted
    And a device key certified by a service account's principal key that this principal's principal key certified does not chain to this principal's principal key, since a chain runs through device, token or seat certificates and never through another principal key
    And a "revoked" key event of a key on the current key event log, signed by its principal key, carries the device seat writer's chain head, and that key's certificate records after it count for nothing (PRV-12, PRV-16)
    And a recorded I2 security review of this requirement exists before it ships

    Examples:
      | event                                                                                                                              | expected                                                                                   |
      | by the token-key-only node's run seat key, adding a constraint pin within its access token's rooms                                 | untrusted until a principal stamps it from one of its devices whose device scope allows it |
      | by the token-key-only node's device seat key, adding a constraint pin within its access token's rooms                              | untrusted until a principal stamps it from one of its devices whose device scope allows it |
      | by the laptop's device key, stamping a version of that pin                                                                         | trusted                                                                                    |
      | by the device seat key of a token-key-only node of a principal this principal trusts by a trust grant, adding a constraint pin     | untrusted until a principal stamps it from one of its devices whose device scope allows it |
      | by the laptop's device key, an act outside its scope                                                                               | untrusted                                                                                  |
      | by the laptop's device key, setting an action class to "act without asking"                                                        | untrusted                                                                                  |
      | by the token-key-only node's run seat key, past the last seq the access token's revocation names for its writer                    | refused and audited                                                                        |
      | by a seat key the laptop's revoked device key certified, past the last seq the revocation names for its writer                     | refused and audited                                                                        |
      | by the laptop's revoked device key, an act within its scope, up to the last seq the revocation names                               | trusted                                                                                    |
      | by the laptop's revoked device key, stamping a pin version past the last seq the revocation names                                  | refused and audited                                                                        |
      | by a seat key the laptop's revoked device key certified, in a writer the revocation does not name                                  | refused and audited                                                                        |
      | by a seat key the laptop's revoked device key certified, in a writer whose chain head differs at the last seq the revocation names | refused and audited                                                                        |
      | by the device seat key the laptop's revoked device key certified, adding a constraint pin up to the last seq the revocation names  | trusted                                                                                    |
      | by the phone's device key, allowing a held permission request                                                                      | trusted                                                                                    |
      | by the phone's device key, adding a pin                                                                                            | untrusted                                                                                  |
