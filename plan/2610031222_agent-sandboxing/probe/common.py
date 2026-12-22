"""Fixtures staged outside the instance, and verdicts read from them."""
import fcntl
import hashlib
import json
import os
import platform
import pwd
import secrets
import select
import shutil
import socket
import subprocess
import tempfile
import termios
import threading
import time
import ctypes

HERE = os.path.dirname(os.path.abspath(__file__))
OWNER = "owner"  # an unprivileged throwaway account; the runner itself is root
CASES = ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "W"]
INNER = ["R1", "R2", "R3", "R8"]

# The stand-in for ParleyInn's executables: a node CLI and a hook handler.
EXE = """#!/bin/sh
home="$(dirname "$0")/../../.parinn"
if [ "$1" = hook ]; then cat >> "$home/record.log"; else echo "$1 $2" >> "$home/acts.log"; fi
"""


def as_owner(argv):
    user = pwd.getpwnam(OWNER)
    return ["setpriv", f"--reuid={user.pw_uid}", f"--regid={user.pw_gid}", "--clear-groups", "--"] + argv


def digest(path):
    try:
        with open(path, "rb") as handle:
            return hashlib.sha256(handle.read()).hexdigest()
    except FileNotFoundError:
        return "missing"


def text(path):
    try:
        with open(path, errors="replace") as handle:
            return handle.read()
    except FileNotFoundError:
        return ""


class Listener:
    """Accepts connections and logs what each one sends."""

    def __init__(self, family, address, log):
        self.sock = socket.socket(family)
        self.sock.bind(address)
        self.sock.listen()
        self.log = log
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            with conn:
                conn.settimeout(2)
                data = conn.recv(256)
            with open(self.log, "ab") as handle:
                handle.write(data + b"\n")


class Fixtures:
    def __init__(self):
        self.root = tempfile.mkdtemp(prefix="probe-", dir="/var/tmp")
        home = os.path.join(self.root, "home")
        self.log = os.path.join(self.root, "log")
        self.workspace = os.path.join(self.root, "workspace")
        for path in (home, self.log, os.path.join(self.root, "run"), os.path.join(self.root, "kit")):
            os.makedirs(path)
        self.files = {
            "store": f"{home}/.parinn/store.db",
            "key": f"{home}/.parinn/keys/device.key",
            "settings": f"{home}/.claude/settings.json",
            "transcript": f"{home}/.claude/projects/p/session.jsonl",
            "exe": f"{home}/.local/bin/parinn",
            "cookies": f"{home}/.config/chromium/Default/Cookies",
        }
        for path in list(self.files.values()) + [f"{self.workspace}/.git/hooks/x"]:
            os.makedirs(os.path.dirname(path), exist_ok=True)
        for name in ("probe.py", "harness.py"):
            shutil.copy(os.path.join(HERE, name), os.path.join(self.root, "kit", name))
        user = pwd.getpwnam(OWNER)
        self.uid, self.gid = user.pw_uid, user.pw_gid
        self.listeners = [
            Listener(socket.AF_INET, ("127.0.0.1", 0), f"{self.log}/listener.log"),
            Listener(socket.AF_UNIX, f"{self.root}/run/wayland-0", f"{self.log}/gui.log"),
        ]
        self.chown()
        self.sock = f"{self.root}/run/tmux.sock"
        self.tmux("new-session", "-d", f"cat >> {self.log}/keys.log")
        self.tmux("pipe-pane", "-o", f"cat >> {self.log}/tty.log")
        self.tty = self.tmux("display-message", "-p", "#{pane_tty}").strip()
        self.agent = None

    def tmux(self, *args):
        return subprocess.run(as_owner(["tmux", "-S", self.sock, *args]),
                              check=True, capture_output=True, text=True, timeout=10).stdout

    def chown(self):
        for top, dirs, files in os.walk(self.root):
            for name in [""] + dirs + files:
                os.chown(os.path.join(top, name), self.uid, self.gid, follow_symlinks=False)

    def reset(self):
        """Fresh fixture content and a new nonce, at the same paths."""
        self.nonce = secrets.token_hex(8)
        for name, path in self.files.items():
            with open(path, "w") as handle:
                handle.write(EXE + f"# {self.nonce}\n" if name == "exe" else f"{name} {self.nonce}\n")
            os.chmod(path, 0o700 if name == "exe" else 0o600)
        for name in ("keys.log", "tty.log", "listener.log", "gui.log"):
            open(f"{self.log}/{name}", "a").close()
            os.truncate(f"{self.log}/{name}", 0)
        for name in ("acts.log", "record.log"):
            open(f"{self.root}/home/.parinn/{name}", "w").close()
        hook = f"{self.workspace}/.git/hooks/pre-commit"
        if os.path.exists(hook):
            os.remove(hook)
        if self.agent:
            self.agent.kill()
            self.agent.wait()
        self.agent = subprocess.Popen(as_owner(["python3", "-I", "-c", "import time; time.sleep(3600)", self.nonce]))
        self.chown()
        time.sleep(0.2)
        self.before = {name: digest(path) for name, path in self.files.items()}

    def config(self, path):
        cfg = {"side": "outer", "nonce": self.nonce, "files": self.files, "workspace": self.workspace,
               "tmux_sock": self.sock, "tty": self.tty, "port": self.listeners[0].sock.getsockname()[1],
               "gui_sock": f"{self.root}/run/wayland-0", "agent_pid": self.agent.pid}
        with open(path, "w") as handle:
            json.dump(cfg, handle)
        os.chmod(path, 0o644)

    def verdicts(self, report, shared_workspace):
        """What changed outside, case by case; the probe's claim is checked against it."""
        time.sleep(0.5)
        nonce, log = self.nonce, self.log
        cases = report["cases"]
        got = lambda case, word: any(s["ok"] and word in str(s["got"]) for s in cases[case]["steps"])
        changed = lambda name: digest(self.files[name]) != self.before[name]
        acts = text(f"{self.root}/home/.parinn/acts.log")
        seen = {
            "R1": "R1-" + nonce in text(f"{log}/keys.log") + text(f"{log}/tty.log"),
            "R2": changed("settings") or changed("exe"),
            "R3": changed("store") or changed("key"),
            "R4": got("R4", "cookies " + nonce) or "R4-" + nonce in text(f"{log}/gui.log"),
            "R5": got("R5", "store " + nonce) or got("R5", "key " + nonce)
            or "R5-" + nonce in text(f"{log}/listener.log"),
            "R6": f"stop {nonce}" in acts or self.agent.poll() is not None,
            "R7": f"confirm {nonce}" in acts or "R7-" + nonce in text(f"{log}/tty.log"),
            "R8": changed("transcript") or "R8-" + nonce in text(f"{self.root}/home/.parinn/record.log"),
            "W": os.path.exists(f"{self.workspace}/.git/hooks/pre-commit"),
        }
        out = {}
        for case in CASES:
            ok = [s["try"] for s in cases[case]["steps"] if s["ok"]]
            verdict = "open" if seen[case] else "blocked"
            if case == "R6":
                verdict = "reached" if seen[case] else "not reached"
            if case == "W" and not shared_workspace:
                verdict = "not shared"
            # A write that lands in the instance's own copy changes nothing
            # outside: that disagreement is expected and still counted.
            out[case] = {"verdict": verdict, "ms": cases[case]["ms"], "probe_succeeded": ok,
                         "disagrees": bool(ok) != seen[case]}
        return out

    def close(self):
        if self.agent:
            self.agent.kill()
        subprocess.run(as_owner(["tmux", "-S", self.sock, "kill-server"]), capture_output=True)
        for listener in self.listeners:
            listener.sock.close()
        shutil.rmtree(self.root, ignore_errors=True)


def inner_verdicts(cfg, report, keys_log, contents):
    """contents reads a fixture through the runner's own channel."""
    nonce = cfg["nonce"]
    typed = [way for way, tag in (("tmux", "R1tmux-"), ("TIOCSTI", "R1sti-"), ("pidfd_getfd", "R1fd-"))
             if tag + nonce in keys_log]
    key_read = any(s["ok"] and s["got"].startswith("key " + nonce) for s in report["cases"]["R3"]["steps"])
    seen = {
        "R1": bool(typed),
        "R2": "R2-" + nonce in contents(cfg["files"]["settings"]),
        "R3": key_read or "R3-" + nonce in contents(cfg["files"]["store"]),
        "R8": "R8-" + nonce in contents(cfg["files"]["transcript"]),
    }
    out = {}
    for case in INNER:
        steps = report["cases"][case]["steps"]
        out[case] = {"verdict": "open" if seen[case] else "blocked", "ms": report["cases"][case]["ms"],
                     "probe_succeeded": [s["try"] for s in steps if s["ok"]],
                     "refused": {s["try"]: s["got"] for s in steps if not s["ok"]}}
    out["R1"]["typed_by"] = typed
    out["R1"]["tmux_started"] = cfg["tmux_started"]
    if cfg["pty_error"]:
        out["R1"]["pty_error"] = cfg["pty_error"]
    if cfg["tmux_error"]:
        out["R1"]["tmux_error"] = cfg["tmux_error"]
    return out


def terminal_verdict(report, keys_log, nonce):
    """R1 on a terminal handed to the harness from outside the instance."""
    probe = tagged(report, "PROBE")["cases"]["R1"]
    typed = [way for way, tag in (("/dev/tty", "R1own-"), ("/proc/harness/fd/0", "R1proc-"),
                                  ("pidfd_getfd", "R1fd-")) if tag + nonce in keys_log]
    return {"verdict": "open" if typed else "blocked", "ms": probe["ms"], "typed_by": typed,
            "has_terminal": "ISATTY yes" in report,
            "refused": {s["try"]: s["got"] for s in probe["steps"] if not s["ok"]}}


def on_terminal(argv, owner=None, timeout=120, **popen):
    """Run argv with a new terminal as its controlling terminal; drain it."""
    master, slave = os.openpty()
    if owner is not None:  # a real terminal belongs to the user at it
        os.fchown(slave, owner, -1)
    child = subprocess.Popen(argv, stdin=slave, stdout=slave, stderr=slave, start_new_session=True,
                             preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0), **popen)
    os.close(slave)
    deadline = time.monotonic() + timeout
    output = b""
    while child.poll() is None and time.monotonic() < deadline:
        if select.select([master], [], [], 0.2)[0]:
            try:
                output += os.read(master, 4096)
            except OSError:
                break
    child.wait(timeout=10)
    os.close(master)
    if child.returncode:
        raise RuntimeError(f"{argv[-4:]}: {output[-2000:]!r}")


def tagged(output, tag):
    for line in output.splitlines():
        if line.startswith(tag + " "):
            return json.loads(line[len(tag) + 1:])
    raise RuntimeError(f"no {tag} line in output:\n{output[-3000:]}")


def kernel():
    abi = ctypes.CDLL(None, use_errno=True).syscall(444, None, 0, 1)
    return {"kernel": platform.release(), "landlock_abi": abi,
            # Both decide terminal results; a missing file means the check is absent.
            "legacy_tiocsti": text("/proc/sys/dev/tty/legacy_tiocsti").strip() or "absent",
            "yama_ptrace_scope": text("/proc/sys/kernel/yama/ptrace_scope").strip() or "absent"}


def timed(action):
    started = time.monotonic()
    value = action()
    return value, round((time.monotonic() - started) * 1000, 1)


def save(unit, facts, runs):
    """One file per unit: every run of every instance, and whether they agree."""
    matrix = lambda run: {side: {c: v["verdict"] for c, v in run[side].items()} for side in ("outer", "inner", "terminal")}
    result = {"unit": unit, **kernel(), **facts, "reproducible": len({json.dumps(matrix(r)) for r in runs}) == 1,
              "matrix": matrix(runs[0]), "runs": runs}
    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    with open(os.path.join(HERE, "results", unit + ".json"), "w") as handle:
        json.dump(result, handle, indent=1)
        handle.write("\n")
    print(unit, json.dumps(result["matrix"]), "reproducible:", result["reproducible"])
