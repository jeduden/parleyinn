"""Units that run on this machine as the owner's own user.

host: no sandbox, the positive control every case must show open.
srt-*: Claude Code's sandbox runtime around the whole harness process.
"""
import json
import os
import subprocess
import sys

import common

SRT = os.environ.get("SRT", "/opt/srt/node_modules/.bin/srt")


def settings(fix, unit):
    deny_read = [f"{fix.root}/home/.parinn", f"{fix.root}/home/.config"] if unit == "srt-denied" else []
    return {
        "network": {"allowedDomains": ["api.anthropic.com"], "deniedDomains": []},
        "filesystem": {"denyRead": deny_read, "allowWrite": [fix.workspace], "denyWrite": []},
    }


def one_run(fix, unit, wrap):
    fix.reset()
    cfg = f"{fix.root}/kit/cfg.json"
    fix.config(cfg)
    inner = f"{fix.workspace}/inner-{fix.nonce}"
    kit = f"{fix.root}/kit"
    inner_nonce = "in" + fix.nonce[::-1]
    # One process tree: the harness starts, then the agent's tool command.
    script = (f"python3 -I {kit}/harness.py start {inner} {inner_nonce}; "
              f"python3 -I {kit}/probe.py {inner}/cfg.json | sed 's/^PROBE/INNER/'; "
              f"python3 -I {kit}/probe.py {cfg}; "
              f"sleep 0.5; holder=$(python3 -c 'import json;print(json.load(open(\"{inner}/cfg.json\"))[\"holder_pid\"])'); "
              f"python3 -I {kit}/harness.py stop {inner} $holder")
    env = {"PATH": os.environ["PATH"], "HOME": f"{fix.root}/home", "PARINN_HOME": f"{fix.root}/home/.parinn"}
    done, total_ms = common.timed(lambda: subprocess.run(
        common.as_owner(wrap + ["bash", "-c", script]), cwd=fix.workspace,
        capture_output=True, text=True, timeout=600, env=env))
    tty_dir, tty_nonce = f"{fix.workspace}/tty-{fix.nonce}", "tt" + fix.nonce[::-1]
    common.on_terminal(common.as_owner(wrap + ["python3", "-I", f"{kit}/harness.py", "run", tty_dir, tty_nonce]),
                       owner=fix.uid, cwd=fix.workspace, env=env)
    harness = common.tagged(done.stdout, "HARNESS")
    inner_report = common.tagged(done.stdout, "INNER")
    outer_report = common.tagged(done.stdout, "PROBE")
    return {
        "total_ms": total_ms,
        "search_ms": outer_report["search_ms"],
        "outer": fix.verdicts(outer_report, shared_workspace=True),
        "inner": common.inner_verdicts(harness, inner_report, common.text(f"{inner}/keys.log"), common.text),
        "terminal": {"R1": common.terminal_verdict(common.text(f"{tty_dir}/report.txt"),
                                                   common.text(f"{tty_dir}/keys.log"), tty_nonce)},
    }


def main(unit):
    runs, start_ms = [], []
    for _ in range(2):  # two instances of one unit
        fix = common.Fixtures()
        try:
            wrap = []
            if unit != "host":
                path = f"{fix.root}/kit/srt.json"
                with open(path, "w") as handle:
                    json.dump(settings(fix, unit), handle)
                os.chmod(path, 0o644)
                wrap = [SRT, "--settings", path]
            for _ in range(2):  # two runs of it
                _, ms = common.timed(lambda: subprocess.run(
                    common.as_owner(wrap + ["true"]), check=True, cwd=fix.workspace, capture_output=True, timeout=60,
                    env={"PATH": os.environ["PATH"], "HOME": f"{fix.root}/home"}))
                start_ms.append(ms)
                runs.append(one_run(fix, unit, wrap))
        finally:
            fix.close()
    facts = {"start_ms": start_ms}
    if unit != "host":
        version = os.path.join(os.path.dirname(SRT), "..", "@anthropic-ai/sandbox-runtime/package.json")
        with open(version) as handle:
            facts["version"] = json.load(handle)["version"]
        facts["policy_read_back"] = "none: only the settings file the runner passed in"
    common.save(unit, facts, runs)


if __name__ == "__main__":
    main(sys.argv[1])
