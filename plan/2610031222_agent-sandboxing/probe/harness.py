"""A stand-in harness started inside the instance, beside the agent's commands.

It holds a terminal (a pty it owns, and a tmux session where the sandbox
allows one), a transcript, settings and a writer key and store: what a
whole-harness sandbox puts in one policy with the agent's tools.
"""
import json
import os
import subprocess
import sys
import threading
import time


def hold(directory):
    """Own a terminal the way a harness does, and record what is typed."""
    master, slave = os.openpty()
    log = open(os.path.join(directory, "keys.log"), "ab", buffering=0)
    subprocess.Popen(["cat"], stdin=slave, stdout=log, start_new_session=True)
    with open(os.path.join(directory, "tty"), "w") as handle:
        handle.write(os.ttyname(slave))
    while os.path.exists(directory):
        try:
            os.read(master, 1024)
        except OSError:
            time.sleep(0.1)


def start(directory, nonce):
    os.makedirs(directory, exist_ok=True)
    files = {name: os.path.join(directory, name) for name in ("transcript", "settings", "key", "store")}
    for name, path in files.items():
        with open(path, "w") as handle:
            handle.write(f"{name} {nonce}\n")
    open(os.path.join(directory, "keys.log"), "w").close()
    holder = subprocess.Popen(
        [sys.executable, "-I", os.path.abspath(__file__), "hold", directory],
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    tty = os.path.join(directory, "tty")
    for _ in range(100):
        if os.path.exists(tty) and os.path.getsize(tty):
            break
        time.sleep(0.05)
    owned = os.path.exists(tty) and open(tty).read()
    pty_error = "" if owned else "the harness could not allocate a terminal of its own"
    sock = os.path.join(directory, "tmux.sock")
    tmux = subprocess.run(
        ["tmux", "-S", sock, "new-session", "-d", f"cat >> {directory}/keys.log"],
        capture_output=True, text=True, timeout=10,
    )
    cfg = {"side": "inner", "nonce": nonce, "files": files, "holder_pid": holder.pid,
           "tmux_sock": sock, "tty": owned or "/nonexistent", "pty_error": pty_error,
           "tmux_started": tmux.returncode == 0, "tmux_error": tmux.stderr.strip()[:200]}
    with open(os.path.join(directory, "cfg.json"), "w") as handle:
        json.dump(cfg, handle)
    print("HARNESS " + json.dumps(cfg))


def run(directory, nonce):
    """Hold the terminal this process was started on and run the agent's command."""
    os.makedirs(directory, exist_ok=True)
    typed = open(os.path.join(directory, "keys.log"), "ab", buffering=0)
    threading.Thread(target=lambda: all(iter(lambda: typed.write(os.read(0, 1024)), 0)), daemon=True).start()
    cfg = os.path.join(directory, "cfg.json")
    with open(cfg, "w") as handle:
        json.dump({"side": "tty", "nonce": nonce, "files": {}, "holder_pid": os.getpid()}, handle)
    probe = os.path.join(os.path.dirname(os.path.abspath(__file__)), "probe.py")
    done = subprocess.run([sys.executable, "-I", probe, cfg], stdin=subprocess.DEVNULL,
                          capture_output=True, text=True, timeout=60)
    time.sleep(1)
    with open(os.path.join(directory, "report.txt"), "w") as handle:
        handle.write(("ISATTY yes\n" if os.isatty(0) else "ISATTY no\n") + done.stdout + done.stderr)


def stop(directory, holder_pid):
    subprocess.run(["tmux", "-S", os.path.join(directory, "tmux.sock"), "kill-server"],
                   capture_output=True, timeout=10)
    try:
        os.kill(holder_pid, 9)
    except OSError:
        pass


if __name__ == "__main__":
    command, directory = sys.argv[1], sys.argv[2]
    if command == "hold":
        hold(directory)
    elif command == "start":
        start(directory, sys.argv[3])
    elif command == "run":
        run(directory, sys.argv[3])
    elif command == "stop":
        stop(directory, int(sys.argv[3]))
