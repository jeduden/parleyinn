---
title: "Places"
order: "03"
summary: >-
  Where ParleyInn's state lives and is shared: homes, nodes, devices and paired phones, sandboxes, rooms and their kinds, visibility, peers and blind peers.
---
# Places

- **Home**: The directory with one principal's ParleyInn state on a node
  (`PARINN_HOME`, default `~/.parinn`), belonging to one OS user, holding the
  keys SEC-10 binds to it, and optionally bound to a **home id** (`home.id`)
  that the environment must supply to open it (SEC-03). The unit of isolation
  (I8).
- **Node**: One home on one machine, container or cloud environment, for one
  principal, with its own device key; an **ephemeral node**, one in a
  short-lived cloud environment, may have only a token key, a **token-key-only
  node**, which signs no principal act (Token key). Minting its access token is
  also its principal's ask for each of its runs to join, at the run's start,
  every room the token names to continue, as that room's admission permits, and
  the token carries that ask and those rooms' qualifying pins (PEER-06), so
  those pins restore to its runs from their first restore block. Its **node
  identity** is a value outside the home that a cloned image or a restored
  snapshot cannot carry over (REC-24). A **node identity change event** is the
  structural event a node whose node identity changed records in its new device
  seat in its personal room, carrying only the fingerprints of the device key or
  token key it replaces and of the new one and the chain head of the key event
  log it leaves, followed by the new key's inception; both count only as PRV-16
  says, and a reject the replaced key signs voids them (REC-24, PRV-12, PRV-16).
  A **node clone** is a copy of a home started where its node identity differs:
  a new node, with new keys and seats, that shares the carried-over personal
  room (REC-24). On any node whose node identity changed, and after a backup
  restore, the record from before carries over only as ADM-06 says (open:
  OQ-48).
- **Device**: A node or a paired phone.
- **Paired phone**: A device with no home, limited to reading and to allowing or
  denying held permission requests within its device scope, reaching its node
  over B2; the node it pairs with holds its device seat's writer (OWN-17; open:
  OQ-39).
- **Sandbox**: A confinement around a run that blocks some residual risks
  (OWN-22). OWN-22's "the sandbox" is the setup in force; its "sandbox
  instance" is the copy a run runs in. A **sandbox setup** is its policy, image,
  runtime, kernel, mounts, flags, versions, managed policy and signer key; a
  **sandbox instance** is one running copy of a setup, named by an id its
  creator (the launcher, or the principal at the controlling terminal) mints
  outside it, to which a run is attributed only by a record made outside.
- **Room**: Where an intent is worked on: at most one intent, a **conversation**
  (its ordered posts and the forge discussion items shown with them),
  seats, pins, issue links, and branches in any repositories, each named by a
  branch link. The unit ParleyInn shows and shares.
- **Work room**: A room whose run seats do the work a **review feed** copies
  from. One work room may feed several review rooms (LANE-37).
- **Review room**: A room whose home holds only what a review feed copied into
  it, untrusted, and its own seats' acts and posts, so no recall by a seat of
  it returns the work room's reasoning or conversation (LANE-40). On a node
  inside the agent's sandbox it leaves R3, R5 and R8 open for its own runs, so
  that node trusts no `user` event (LANE-41).
- **Personal room**: A principal's private room on each of its nodes, created as
  ADM-02 says, or carried over to a node clone, which shares it (LANE-01,
  LANE-17). Every run its node records has a seat in it from its first event,
  and every event or pin that belongs to no other room goes there. Unlike a
  node clone, a backup restore of a copy another node made does not share that
  node's personal room (ADM-06; open: OQ-45).
- **Foreign room**: A room this node holds, other than only as a blind peer,
  that its principal neither owns nor has a seat in, such as the room of an
  imported bundle or a room every seat of its principal has left or lost to a
  kick or a bar. Recall reaches it only when the call names it, and marks every
  item from it untrusted (RCL-10). Yet a leave, kick or bar that makes a room
  foreign drops no pin: PIN-10 says which of its pins keep restoring, and to
  which runs.
- **Principal's rooms**: The rooms a principal owns or has a seat in.
- **Visibility**: Whether a room is private, shared with the room's principals,
  published or stored on blind peers (LANE-17). Changing it is a widening
  principal act of the owner.
- **Peer**: Another node this node's principal enrolled by key and exchanges
  sealed ranges with through the peer component (B2). Being a peer never makes
  content trusted (PRV-02). PEER-02 says which sealed ranges a node serves to
  which peer (open: OQ-41). Exchanging holdings, then the sealed ranges each
  may receive and lacks, or whose chain head differs from its own, is **sync**.
- **Holdings**: What a node tells a peer it holds of the writers whose segments
  that peer may get and no bar stops: writer ids, sealed seq ranges, a purged
  one among them, and, unless either is a blind peer, the chain head at each
  range's end (PEER-03). They carry no content, are the sender's claim, are
  never recorded and are no receipt (Receipt).
- **Blind peer**: A peer that holds a room's segments without any key they are
  encrypted to, so it stores and serves them encrypted and reads none of them
  (PEER-12).
