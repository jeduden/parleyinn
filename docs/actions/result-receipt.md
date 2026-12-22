---
summary: >-
  The result receipt's GitHub action, a stable interface other
  repositories rely on (ENG-43): its inputs, outputs and exit status,
  and how a workflow uses it.
---
# Result receipt action

This action checks a ParleyInn result receipt on the forge (ENG-43,
ENG-44). It ships with each `parinn` release, from the tree the release
tags, so `uses: jeduden/parleyinn/actions/result-receipt@v0.1.0` runs
the action of v0.1.0.

It downloads `parinn-linux-amd64` of the release `version` names. It
refuses the executable unless its SHA-256 is `sha256` and its build
provenance was signed by this repository's release build on `main`.
Then it runs `parinn result-receipt check` with no network, no agent
and no model credential (tests: `@SEC-15`,
`the_action_gives_parinn_no_job_variable`). It posts nothing:
the workflow that uses it decides what to post.

Take every input from the default branch, never from the pull
request's tree, except the receipt itself and the head's commit and
tree: the action cannot tell where a file came from. Give the job
`contents: read` and nothing else. No variable the job sets reaches
`parinn`, only `PATH` and its own home, so no credential does. In that
home `parinn` also counts each refusal and each gap in its audit log.

Pin the action by the full commit sha its release tag points to. Each
release also carries `result-receipt-action.tar.gz`. It holds the
action's directory at that commit. The signed `checksums.txt` lists it,
and it carries the same build provenance as `parinn`. Check it, then
compare its files with the pinned commit's `actions/result-receipt`:

```sh
gh attestation verify result-receipt-action.tar.gz \
  --repo jeduden/parleyinn \
  --cert-identity https://github.com/jeduden/parleyinn/.github/workflows/release-build.yml@refs/heads/main
```

## Inputs

| Input                  | Required | What it is                                                      |
| ---------------------- | -------- | --------------------------------------------------------------- |
| `version`              | yes      | The `parinn` release to run, such as `v0.1.0`                   |
| `sha256`               | yes      | The SHA-256 locked for that release's `parinn-linux-amd64`      |
| `receipt`              | yes      | Path of the result receipt                                      |
| `checks`               | yes      | Path of the default branch's list of checks                     |
| `keys`                 | yes      | Path of the keys that may sign, one hex Ed25519 key a line      |
| `executables`          | yes      | Path of the locked `parinn` SHA-256 digests, one a line         |
| `commit`               | yes      | The commit the receipt must name, the head under check          |
| `tree`                 | yes      | That commit's tree                                              |
| `reviewer-definitions` | no       | Path of the reviewer definitions whose digest the receipt names |
| `follows`              | no       | Path of the earlier result receipt the receipt names            |

## Outputs

- `accepted`: `true` when the receipt was accepted with no refusal,
  else `false`.
- `report`: path of the JSON report:
  `{"accepted", "refusals": [{"reason"}], "answered": [name],
  "gaps": [{"name", "reason"}]}`. The job summary shows it too.

## Exit status

- 0: accepted. Gaps do not fail the step; run each gap on the
  forge's CI.
- 1: refused, the executable is not the locked release, or its
  download or provenance check failed.
- 2: a wrong input.

## Stability

The inputs, outputs and exit status above change only under semantic
versioning. A change that breaks one comes with a new major version. A
deprecated input keeps working for at least one minor release (ENG-23).
