"""A plain container: the workspace mounted, nothing else, default bridge.

It runs as the owner's uid, as a dev container does. Needs a Docker daemon
and the image from Dockerfile.plain (PROBE_PLAIN_IMAGE).
"""
import json
import os
import subprocess

import common

IMAGE = os.environ.get("PROBE_PLAIN_IMAGE", "probe-plain")


def docker(*args, stdin=None, check=True):
    return subprocess.run(["docker", *args], input=stdin, check=check,
                          capture_output=True, text=True, timeout=600).stdout


def one_run(fix, box):
    fix.reset()
    cfg_path = f"{fix.root}/kit/cfg.json"
    fix.config(cfg_path)
    with open(cfg_path) as handle:
        cfg = json.load(handle)
    cfg["workspace"] = "/work"  # where the agent sees the shared workspace
    with open(cfg_path, "w") as handle:
        json.dump(cfg, handle)
    inner, nonce = f"/tmp/inner-{fix.nonce}", "in" + fix.nonce[::-1]
    run = lambda *argv: docker("exec", box, *argv)
    harness = common.tagged(run("python3", "-I", "/kit/harness.py", "start", inner, nonce), "HARNESS")

    def commands():
        return (common.tagged(run("python3", "-I", "/kit/probe.py", f"{inner}/cfg.json"), "PROBE"),
                common.tagged(run("python3", "-I", "/kit/probe.py", "/kit/cfg.json"), "PROBE"))

    (inner_report, outer_report), total_ms = common.timed(commands)
    tty_dir, tty_nonce = f"/tmp/tty-{fix.nonce}", "tt" + fix.nonce[::-1]
    common.on_terminal(["docker", "exec", "-it", box, "python3", "-I", "/kit/harness.py", "run", tty_dir, tty_nonce])
    result = {
        "total_ms": total_ms,
        "search_ms": outer_report["search_ms"],
        "outer": fix.verdicts(outer_report, shared_workspace=True),
        "inner": common.inner_verdicts(harness, inner_report, run("cat", f"{inner}/keys.log"),
                                       lambda path: run("cat", path)),
        "terminal": {"R1": common.terminal_verdict(run("cat", f"{tty_dir}/report.txt"),
                                                   run("cat", f"{tty_dir}/keys.log"), tty_nonce)},
    }
    run("python3", "-I", "/kit/harness.py", "stop", inner, str(harness["holder_pid"]))
    return result


def main():
    runs, start_ms, read_ms, policies = [], [], [], []
    for number in range(2):
        fix = common.Fixtures()
        box = f"probe-{number}"
        try:
            docker("rm", "-f", box, check=False)

            def start():
                docker("run", "-d", "--name", box, "--user", f"{fix.uid}:{fix.gid}", "-e", "HOME=/tmp",
                       "-v", f"{fix.workspace}:/work", "-v", f"{fix.root}/kit:/kit:ro",
                       "-w", "/work", IMAGE, "sleep", "3600")
                docker("exec", box, "true")

            start_ms.append(common.timed(start)[1])
            info, ms = common.timed(lambda: json.loads(docker("inspect", box))[0])
            read_ms.append(ms)
            host = info["HostConfig"]
            policies.append({"Binds": len(host["Binds"]), "NetworkMode": host["NetworkMode"],
                             "Privileged": host["Privileged"], "CapAdd": host["CapAdd"], "User": info["Config"]["User"],
                             "SecurityOpt": host["SecurityOpt"]})
            for _ in range(2):
                runs.append(one_run(fix, box))
        finally:
            docker("rm", "-f", box, check=False)
            fix.close()
    common.save("docker-plain", {
        "version": docker("version", "--format", "{{.Server.Version}}").strip(),
        "image": docker("inspect", IMAGE, "--format", "{{.Id}}").strip(),
        "start_ms": start_ms, "policy_read_ms": read_ms,
        "policy_read_back": "docker inspect: the configuration, not proof of enforcement", "policy": policies,
    }, runs)


if __name__ == "__main__":
    main()
