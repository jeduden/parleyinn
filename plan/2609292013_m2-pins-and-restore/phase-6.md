---
n: 6
title: "Uninstall turns capture off first and offers every artifact"
status: "🔳"
result: false
---
# Phase 6: `parinn uninstall` turns capture off first and offers every artifact

Requirements. ADM-02's uninstall half. `parinn uninstall` needs a terminal.
It records the widening principal act that turns capture off (OWN-11)
before it removes anything. It removes exactly the registrations install
added. It lists every artifact ParleyInn wrote outside the store, with an
offer to remove it. It removes the ones the principal names, audits each it
leaves, and offers
`purge` as the only removal of the store's content. When ParleyInn refuses
the act, nothing changes and the refusal names the harness's own plugin
removal. Invariants I7 and I6 hold it.

Design. The act is `capture_off`, widening by default, taken through the
gate every act takes: a terminal, the authenticator managed policy
requires, and no open residual risk. Registrations reverse at the value
level, so the principal's other entries stay and a file install wrote
reads back as it was. Each artifact left in place counts under
`uninstall_left`.

BDD coverage decision: `@ADM-02` stays `@pending`. Its steps name the
plugin registration (ADM-01, a later phase) and the removal of a managed
policy mid-scenario; binding them needs the plugin bundle. The unit tests
in the core prove each refusal, the reversal and the audit meanwhile. No
`@S<n>` scenario applies.

RED. Unit tests of `uninstall` fail because it is no verb.

GREEN. The verb, the `capture_off` act and the `uninstall_left` counter.

Gate. The `install` unit tests pass at full coverage; fmt, clippy and
`mdsmith check .` pass.
