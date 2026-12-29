---
summary: >-
  How to report a vulnerability in ParleyInn privately, the 90-day
  coordinated disclosure policy, which versions get fixes, and how to
  verify a release (ENG-24, ENG-20).
---
# Security policy

ParleyInn stores long agent histories and feeds recalled content back to
a model. Its invariants are security claims: no automatic path from
untrusted content to the model, isolation per principal, and no network
in the core with every other component inside its declared boundary
(test:
`the_core_executable_links_only_crates_its_reach_allows`). A way to break
one is a vulnerability. See the
[threat model](docs/srs/06a-threat-model.md).

## Reporting a vulnerability

Do not open a public issue. Report privately through GitHub's
private vulnerability reporting:
<https://github.com/jeduden/parleyinn/security/advisories/new>.

Include the version or commit, the steps to reproduce, and the
invariant or requirement id you believe is broken. We confirm
receipt within five working days.

## Disclosure policy

We follow a 90-day coordinated disclosure policy. We aim to ship a
fix within 90 days of the report. We publish the advisory when the
fix ships, or when the 90 days end, whichever comes first. We will
agree on an earlier or later date with the reporter when the case
calls for it.

Maintainers handle a report by the
[incident response runbook](docs/security/incident-response.md).

## Supported versions

Security fixes are backported to the latest minor release. Older minor
releases get no fixes; upgrade to the latest.

## Purged content

`parinn purge` removes content from the store and its payload files and
overwrites the storage it frees (SEC-14). On an SSD that is no guarantee of
physical erasure: the drive may keep old blocks. Without encryption at rest,
physical erasure on SSDs is not guaranteed.

## Verifying a release

Each release attaches a `checksums.txt` signed keylessly with
Sigstore, with its Sigstore bundle, build provenance for every binary,
and an SPDX SBOM. A release runs only from `main`, so each signer is
pinned to its exact workflow at `refs/heads/main`: the build provenance
to `release-build.yml`, the checksums and the SBOM to `release.yml`. An
attestation a branch made names that branch, and fails. In short:

```sh
commit="$(gh api repos/jeduden/parleyinn/commits/v0.1.0 --jq .sha)"
gh attestation verify parinn-linux-amd64 --repo jeduden/parleyinn \
  --cert-identity https://github.com/jeduden/parleyinn/.github/workflows/release-build.yml@refs/heads/main \
  --source-ref refs/heads/main --source-digest "$commit" \
  --deny-self-hosted-runners
cosign verify-blob --bundle checksums.txt.sigstore.json \
  --certificate-identity https://github.com/jeduden/parleyinn/.github/workflows/release.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  checksums.txt
sha256sum -c checksums.txt --ignore-missing
```

Replace `v0.1.0` with the release's tag: `--source-digest` ties the
provenance to the commit that tag names, so a binary attested from
`main` at another commit fails. The SBOM attestation verifies the same
way. Use the `release.yml` identity and
`--predicate-type https://spdx.dev/Document/v2.3`.
The result receipt action's archive, `result-receipt-action.tar.gz`,
verifies like a binary, with the `release-build.yml` identity.

## Post-quantum signatures

Release signing is classical: Sigstore keyless signatures, build
provenance and the SBOM attestation. ParleyInn adds no post-quantum
signature of its own to a release, and will use Sigstore's once its
public services ship it.
