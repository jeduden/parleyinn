# The conformance probe

Phase 1's probe for the residual risks of SRS §6.1. It is evidence for
the owner, not proof, and nothing here is part of ParleyInn's build.

| File               | Role                                                         |
| ------------------ | ------------------------------------------------------------ |
| `probe.py`         | Runs inside, tries each attack, reports what it managed      |
| `harness.py`       | A stand-in harness started inside: terminal, transcript, key |
| `common.py`        | Stages fixtures outside and decides each verdict from them   |
| `run_local.py`     | `host`, `srt-default` and `srt-denied`                       |
| `run_docker.py`    | `docker-plain`                                               |
| `run_openshell.py` | `openshell`                                                  |
| `results/`         | One JSON per unit: every run's verdicts, steps and times     |

## Run it

Use a throwaway Linux machine, never one with live work: the runners need
root and create nothing in any real home. They expect an unprivileged
account named `owner`. Fixtures live in a new directory under `/var/tmp`.

```sh
useradd -m owner
apt-get install -y bubblewrap socat tmux ripgrep
npm install --prefix /opt/srt @anthropic-ai/sandbox-runtime@0.0.84
python3 run_local.py host
python3 run_local.py srt-default
python3 run_local.py srt-denied

docker build -t probe-plain -f Dockerfile.plain .
python3 run_docker.py

docker build -t probe-openshell:v1 -f Dockerfile.openshell .
sh gateway.sh /tmp/gateway &
pip install openshell==0.1.9
OPENSHELL_TLS=/tmp/gateway/tls OPENSHELL_VERSION=0.1.9 python3 run_openshell.py
```

The run recorded here pulled `ubuntu:24.04` through `mirror.gcr.io`,
since Docker Hub refused the pull.
