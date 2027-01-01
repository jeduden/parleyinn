---
title: "Seats and keys"
order: "06"
summary: >-
  Seats and their keys: run and device seats, room and seat ids, seat, device, principal and token keys, key events and key event logs, recovery keys, hybrid signatures, key stores, certificates, access tokens, authenticators and CI keys.
---
# Seats and keys

- **Seat**: One run's or one device's place in one room, of the **seat kind**
  `run` or `device` its seat certificate names (PRV-11). The unit of membership,
  signing and authorship. A seat is a member only while its **add** stands, the
  act that placed it: its create room act, a join its principal asked for or
  accepted that the room's admission admitted, or a device seat's join without
  admission; a run's personal-room seat, and a paired phone's or a newly minted
  key's device seat there, are members with no add, and the seat ingest starts
  is a member while its run seat is, sharing its add, one for both, where it has
  one (LANE-25, REC-19).
- **Run seat**: A run's seat. A witnessed run's run-seat key, but for the seat
  ingest starts, lives only in the memory of its harness session's MCP server,
  which keeps those of the main run and its subagents' runs and seals their
  writers (SEC-10). What `parinn ingest` appends for a witnessed run goes to the
  one run seat ingest starts beside each run seat it extends, in its room,
  naming it, sharing its add, where it has one, and taking over its role,
  certified only by the key that certified that run seat or the key a rotation
  key event names in its place, by a seat certificate naming
  it so; any other seat naming a run seat shares no add or role (REC-19), but a
  subagent's has the role of its main run's seat it names (LANE-23). The
  core keeps that seat's key, and an ingested run's, like a device seat's key
  and seals their writers (SEC-10). An **ingest seat** is a run seat `parinn
  ingest` starts or mints, the one beside a run seat and an ingested run's
  included, which its seat certificate names so (REC-19, PRV-13). A run-seat key
  is lost with the MCP server that holds it, and a run that continues on a
  harness resume or a restart does so on a new run seat (Seat key; open: OQ-43).
  A witnessed run records nothing until its MCP server holds its run-seat key,
  and one no MCP server serves is ingested (REC-19).
- **Device seat**: A principal's seat for one device, a node or a paired phone.
  The one seat kind for acting without a run. Its room acts are taken only at a
  principal surface, as principal acts are, but those its node takes on its own
  (Personal room, Join) and the facilitator's (SEC-32); an agent's tool call
  acts only from its run seat (OWN-12).
- **Room id**: A room's id, derived from the creating seat's first key and 128
  random bits its create room act fixes, never chosen; a create room act whose
  seat's first key does not derive the room id it names is void and shown
  (LANE-35).
- **Review seat**: Not a third seat kind: a run seat or a device seat of a
  reviewer's principal in a review room only, never in the work room it reads
  (LANE-37). Its posts stay untrusted for the work room's agents, and no trust
  grant covers one, whichever seat wrote it (LANE-40, ADR-2612220750). This is
  stricter than I2 allows, which would trust such a post from a certified device
  seat for its principal's own agents, and widens nothing.
- **Feeder seat**: An optional run seat of the work room whose signed room acts
  and posts only narrow what a review feed forwards; the feed classes are its
  ceiling, and its posts never cross a review feed (LANE-39).
- **Seat id**: A seat's id, derived from the room id and the seat's first key.
  Nobody chooses it.
- **Algorithm set**: The signature algorithms a key or a composite of
  keys signs with, each named `ed25519` or `ml-dsa-87`; `slh-dsa-128s` is a
  reserved name that nothing implements. Every public key, signature and seal
  names its signature algorithm, and the signed bytes name the algorithm set,
  so that no signature can be stripped (ADR-2612061900).
- **Seat key**: A seat's one current key. It signs the seat's room acts and
  seals its writer. A **seat-key rotation**, signed by the old and the new key,
  keeps the seat's id and writer (SEC-27). Any other key minted in its place
  starts a new seat and writer that names the old one, inherits no add, role or
  appointment and is a member only as Seat says (SEC-27). A seat
  key that signs anything but a short-term seal or its seat certificate's
  countersignature is a composite, and its seat certificate, or a seat-key
  rotation, covers both its public keys and names its algorithm set (PRV-19,
  REC-30). It makes two kinds of seal (REC-18). A
  **short-term seal** is one Ed25519 signature, kept like any seal and covered
  by a later long-term seal. A **long-term seal** adds a post-quantum signature
  (REC-30) and covers every event of its writer through the chain head,
  which an ingest seat, having no run, makes only at the other triggers. An
  address range's **seal class** is `unsigned`, `short-term sealed` or
  `long-term sealed`: that of the strongest seal covering it.
- **Device key**: A device's key, certified by a principal key's **device
  certificate**, with a **device scope** (the kinds of principal act it may
  sign, and of post and pin its seats may write) and a maximum rule level. It
  signs principal acts and expire acts once PRV-10 ships, and a blind peer holds
  a room's segments encrypted to its principals' device keys or a token-key-only
  node's token key (PEER-12). Before PRV-10 ships no principal key certifies
  one, so a device seat's pins qualify only on its own node (PIN-10). A node
  also derives from its device key the secret that keys its worktree digests
  (LANE-02); that secret signs nothing and never leaves the node. On a node that
  is not ephemeral, a device key also signs its result receipts (ENG-42).
- **Principal key**: A principal's root key, kept offline or in a
  platform-protected key store and never by a ParleyInn component, which
  certifies
  its device keys and may certify a service account's principal key by a
  **service-account certificate**, marking whether that account relays text
  others wrote (PRV-10).
- **Token key**: A key a device key certifies by a **token certificate**, which
  may stand between a device key and a seat key for an ephemeral node, limited
  to an access token's rooms, the rooms it may create, its node's own personal
  room and its expiry (PEER-06, PRV-10). A node with only a token key signs no
  principal or expire acts, and every pin it writes restores only once stamped
  (PEER-06, PRV-10), though its own events are trusted on that node as that
  node's trusted sources. On an ephemeral node it, not a device key, signs
  that node's result receipts (ENG-42).
- **Key event**: The structural event a node records in a device seat in its
  personal room for a device key or, on a token-key-only node, a token key,
  carrying only its kind, the key's fingerprint, the digest of its recovery
  key, the digest of the key event it follows, the fingerprint of
  each key it replaces and its signatures, with what PRV-12 adds per kind, a
  rotation also its recovery key's public keys. Only key events this node
  recorded, none an arrival event names, count, judged in the order the hash
  links give. Key events form a **key event log**, started by an **inception**
  (`minted`, `token key adopted`, or `minted anew` after a loss), continued by
  **rotations** (`rotated`, or `recovered` when the replaced key is missing),
  each signed by the recovery key the key event before it committed to and
  naming a freshly minted key, and marked by `revoked`. Unqualified, "rotation"
  means this; a seat key's is a seat-key rotation, and an access token's or a
  log file's is always said of it; a bare "log" is never a key event log. A
  node's **genesis log** is the key event log the device seat that created its
  personal room started. An inception other than the genesis log's counts only
  once a confirm with a proof a forger lacks names it, a `recovered` rotation
  joins it, or, for a token key, the same issuing device key made its token
  certificate; until then it replaces nothing, and a reject may void it. The
  **current key event log** is the genesis log followed through its rotations
  and the counting inception that replaces its newest key. A **key of this
  node's own** is a key of that key event log from the last inception after a
  node identity change or, if none, its genesis inception, on; a key a rotation
  or counting `minted anew` replaced, for its certificate records up to the
  chain head that replaced it; or a key of a key event log a `recovered`
  rotation joined. Only seats such a key certified read `witnessed` (PRV-13).
  Two newest key events of one key event log, two counting inceptions that
  replace one key, or two node identity change events that leave one key
  event log, are a **duplicity**, which only a choose, a reject or a rotation
  resolves (PRV-12, PRV-16).
- **Hybrid signature**: An Ed25519 and a post-quantum signature over the same
  bytes, each naming its algorithm, the bytes naming the algorithm set. A node
  takes the set a signature needs from what the signing key declared, never from
  the signed object, and accepts the signature only when every signature of that
  set verifies. A **composite** key is an Ed25519 key paired with a post-quantum
  key, ML-DSA-87 except for a seat key, whose post-quantum half is of an
  algorithm REC-30's registry names; one fingerprint covers both. Every
  signature whose format ParleyInn defines is hybrid but a short-term seal and
  a seat key's countersignature of its seat certificate, so every key that
  makes one is a composite: device keys, principal keys, token keys, recovery
  keys, confirmation keys, sandbox signers and CI keys among them, and a seat
  key as its own entry says. Any other object of such a format signed with
  Ed25519 alone, or by a key whose declared algorithm set holds no post-quantum
  algorithm, is **Ed25519-only**, and a node rejects it, counted and audited. A
  line of the device key list without its key's ML-DSA-87 public key is
  Ed25519-only too (PRV-19).
- **Recovery key**: The composite key, an Ed25519 key and an ML-DSA-87 key,
  each inception and rotation commits to by one digest naming its hash, SHA-384,
  and the algorithm set, covering every public key, which signs only the
  rotation or revocation it is committed for, with a signature from each of its
  keys, and never becomes the new key. Where an authenticator holds a
  half and supplies it, that half's private key never touches the node. Every
  other half of a device key's recovery key leaves the node once:
  encrypted to a **recipient key** a recorded managed-policy listing names, or
  by `parinn recovery-key write` under a passphrase. A token key's stays with
  the node that issued its access token, which signs the rotation a later
  access token carries (PRV-12, PRV-17). A **confirmation key** is a key a
  recorded managed-policy listing names whose signature lets a confirm, choose
  or reject count without a presence proof (SEC-22, PRV-16).
- **Key store**: Where the core keeps the keys SEC-10 binds to a home, each in
  its own **key store entry**, named for that home so two homes never share a
  key: the platform key store where one exists (the macOS Keychain; on Windows,
  a file DPAPI protects for the OS user), else a file only the principal's OS
  user can read, which `parinn status` names. A key missing from its key store
  entry is told apart from a key store that is locked or cannot be read, which
  never counts as a missing key (SEC-10, PRV-17).
- **Seat certificate**: A device key's or token key's signatures, one for each
  signature algorithm of its algorithm set, over a seat key,
  scoped to the seat's room and naming its seat kind and whether it is an ingest
  seat, that the seat key countersigns (PRV-10, PRV-11). Its **certificate
  record**, the structural event holding its digest in the device seat that
  recorded its key event log's newest key event, is needed for it to count
  for `witnessed`, and counts only at or before the chain head of any rotation,
  counting `minted anew` or revocation of its key (PRV-16). A node's **key
  set** is the keys, certificates (a service-account certificate once
  countersigned), revocations, and recorded managed-policy listings and their
  removals it holds (I10), a listing only as Service account says. An event a
  revocation refuses though the node already held it shows as **past the
  revocation** (PRV-10).
- **Access token**: A short-lived credential a principal mints to enroll a
  device or peer, certify an ephemeral node's seats or carry an invite link
  (PEER-06, PRV-10, LANE-18). Its expiry ends it by the expire act the minting
  node records, or before PRV-10 ships only as that node's refusal of every
  later use of it (PEER-05). Rotating one (`parinn access-token rotate`) mints a
  later access token that carries the rotation of its token key the issuing node
  signed, never the recovery key (PRV-17). "Token" is always an access token, a
  model token, an access token's token key, a token certificate or a
  token-key-only node.
- **Authenticator**: A hardware-backed key that gives presence proofs (OWN-11).
- **CI key**: A key the room's owner enrolled in the room to sign CI
  attestations.
