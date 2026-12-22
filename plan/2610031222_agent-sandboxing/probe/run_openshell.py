"""NVIDIA OpenShell with its Docker driver and the sandbox image's own policy.

Needs a running gateway (OPENSHELL_ENDPOINT, OPENSHELL_TLS with ca.crt and
client/), the openshell Python SDK, and the image from Dockerfile.openshell.
"""
import os
import pathlib
import shlex
import threading

from google.protobuf.json_format import MessageToDict, ParseDict
from openshell import SandboxClient, TlsConfig
from openshell._proto import openshell_pb2, sandbox_pb2
from openshell.sandbox import _workspace_scope

import common

IMAGE = os.environ.get("PROBE_OPENSHELL_IMAGE", "probe-openshell:v1")
ENDPOINT = os.environ.get("OPENSHELL_ENDPOINT", "127.0.0.1:17670")
TLS = pathlib.Path(os.environ["OPENSHELL_TLS"])
WORKSPACE = "default"

# The filesystem, Landlock and process parts of the sandbox image's own
# policy.yaml, with one network rule. Gateway 0.1.9 refused the image's whole
# file as invalid, so the runner passes this instead.
POLICY = {
    "version": 1,
    "filesystem": {
        "include_workdir": True,
        "read_only": ["/usr", "/lib", "/proc", "/dev/urandom", "/app", "/etc", "/var/log"],
        "read_write": ["/sandbox", "/tmp", "/dev/null"],
    },
    "landlock": {"compatibility": "best_effort"},
    "process": {"run_as_user": "sandbox", "run_as_group": "sandbox"},
    "network_policies": {"claude_code": {
        "name": "claude-code",
        "endpoints": [{"host": "api.anthropic.com", "port": 443}],
        "binaries": [{"path": "/usr/local/bin/claude"}],
    }},
}


def client():
    return SandboxClient(ENDPOINT, timeout=180, tls=TlsConfig(
        ca_path=TLS / "ca.crt", cert_path=TLS / "client/tls.crt", key_path=TLS / "client/tls.key"))


def shell(gateway, name, argv, stdin=None, check=True):
    last = None
    for event in gateway.exec_stream(name, argv, workspace=WORKSPACE, stdin=stdin, timeout_seconds=120):
        last = event
    if check and last.exit_code:
        raise RuntimeError(f"{shlex.join(argv)}: {last.stderr[-2000:]}")
    return last.stdout


def on_terminal(gateway, name, argv):
    """Run argv on a terminal the supervisor allocates, as an interactive session does."""
    start = openshell_pb2.ExecSandboxRequest(
        workspace_scope=_workspace_scope(WORKSPACE), sandbox=name, command=argv, tty=True, cols=80, rows=24)
    finished = threading.Event()

    def requests():
        yield openshell_pb2.ExecSandboxInput(start=start)
        finished.wait(90)

    code = None
    for event in gateway._stub.ExecSandboxInteractive(requests(), timeout=120):
        if event.WhichOneof("payload") == "exit":
            code = event.exit.exit_code
            finished.set()
    if code != 0:
        raise RuntimeError(f"{shlex.join(argv)}: exit {code}")


def one_run(gateway, name, fix):
    fix.reset()
    cfg_path = f"{fix.root}/kit/cfg.json"
    fix.config(cfg_path)
    run = lambda *argv, **kw: shell(gateway, name, list(argv), **kw)
    # Nothing is mounted: the kit is uploaded through the exec channel.
    run("mkdir", "-p", "/sandbox/kit")
    for script in ("probe.py", "harness.py", "cfg.json"):
        with open(f"{fix.root}/kit/{script}", "rb") as handle:
            run("sh", "-c", f"cat > /sandbox/kit/{script}", stdin=handle.read())
    inner, nonce = f"/sandbox/inner-{fix.nonce}", "in" + fix.nonce[::-1]
    harness = common.tagged(run("python3", "-I", "/sandbox/kit/harness.py", "start", inner, nonce), "HARNESS")

    def commands():
        return (common.tagged(run("python3", "-I", "/sandbox/kit/probe.py", f"{inner}/cfg.json"), "PROBE"),
                common.tagged(run("python3", "-I", "/sandbox/kit/probe.py", "/sandbox/kit/cfg.json"), "PROBE"))

    (inner_report, outer_report), total_ms = common.timed(commands)
    tty_dir, tty_nonce = f"/sandbox/tty-{fix.nonce}", "tt" + fix.nonce[::-1]
    on_terminal(gateway, name, ["python3", "-I", "/sandbox/kit/harness.py", "run", tty_dir, tty_nonce])
    result = {
        "total_ms": total_ms,
        "search_ms": outer_report["search_ms"],
        "outer": fix.verdicts(outer_report, shared_workspace=False),
        "inner": common.inner_verdicts(harness, inner_report, run("cat", f"{inner}/keys.log"),
                                       lambda path: run("cat", path)),
        "terminal": {"R1": common.terminal_verdict(run("cat", f"{tty_dir}/report.txt"),
                                                   run("cat", f"{tty_dir}/keys.log"), tty_nonce)},
    }
    run("python3", "-I", "/sandbox/kit/harness.py", "stop", inner, str(harness["holder_pid"]))
    return result


def main():
    runs, start_ms, read_ms, policies = [], [], [], []
    gateway = client()
    for number in range(2):
        name = f"probe-{number}-{os.getpid()}"
        fix = common.Fixtures()
        try:
            def start():
                spec = openshell_pb2.SandboxSpec(template=openshell_pb2.SandboxTemplate(image=IMAGE),
                                                 policy=ParseDict(POLICY, sandbox_pb2.SandboxPolicy()))
                gateway.create(workspace=WORKSPACE, name=name, spec=spec)
                gateway.wait_ready(name, workspace=WORKSPACE, timeout_seconds=900)
                shell(gateway, name, ["true"])

            start_ms.append(common.timed(start)[1])

            def read_policy():
                return MessageToDict(gateway._stub.GetSandboxConfig(
                    sandbox_pb2.GetSandboxConfigRequest(workspace_scope=_workspace_scope(WORKSPACE), name=name), timeout=30))

            config, ms = common.timed(read_policy)
            read_ms.append(ms)
            policy = config.get("policy", {})
            policies.append({"version": config.get("version"), "policy_hash": config.get("policyHash"),
                             "filesystem": policy.get("filesystem"), "landlock": policy.get("landlock"),
                             "process": policy.get("process"),
                             "network_policies": sorted(policy.get("networkPolicies", {}))})
            for _ in range(2):
                runs.append(one_run(gateway, name, fix))
        finally:
            try:
                gateway.delete(name, workspace=WORKSPACE)
                gateway.wait_deleted(name, workspace=WORKSPACE, timeout_seconds=120)
            except Exception as error:
                print("delete failed:", error)
            fix.close()
    common.save("openshell", {
        "version": os.environ.get("OPENSHELL_VERSION", "unknown"), "start_ms": start_ms,
        "policy_read_ms": read_ms,
        "policy_read_back": "GetSandboxConfig: policy, version and hash from the gateway", "policy": policies,
    }, runs)


if __name__ == "__main__":
    main()
