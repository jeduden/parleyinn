---
name: test-pyramid
description: >-
  The layers of ParleyInn's test pyramid and the floors held on them.
  Loaded by review agents through their front matter. Do not invoke it
  directly.
user-invocable: false
---
# test-pyramid

## The pyramid

- **Unit:** the tests beside the code, in the `tests.rs` next to each
  module. Most behaviour is proven here, fast and isolated.
- **Integration:** a crate's `tests/` targets. They prove a public API
  against real files, the repository checkout or a process boundary.
- **End-to-end:** the `bdd` scenario runner and every `tests/e2e*`
  target. They prove requirements through the entry points.
- `cargo run -p coverage` reports line coverage per crate for each
  test layer and the tests each layer holds. It fails a crate below
  99% from unit tests, and an inverted pyramid. Read the policy in
  [docs/testing.md](../../../docs/testing.md).
