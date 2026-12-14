#!/usr/bin/env python3
"""Drives the real margin binary in a pseudo-terminal.

Covers what the in-process tests cannot: raw mode and the alternate screen,
the filesystem watcher, changes made by a concurrent `margin` process, and
handing the terminal to an editor and taking it back.

Usage: scripts/pty-smoke.py [path/to/margin]   (default: target/debug/margin)
"""
import atexit
import fcntl
import json
import os
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

binary = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/margin")
temp = tempfile.TemporaryDirectory(prefix="margin-smoke-")
work = temp.name
os.environ.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull)
repo = os.path.join(work, "demo")
editor = os.path.join(work, "fake-editor.sh")
editor_log = os.path.join(work, "editor-args.txt")


def git(*args):
    identity = ["-c", "user.name=Smoke", "-c", "user.email=smoke@example.com"]
    subprocess.run(["git", *identity, *args], cwd=repo, check=True, capture_output=True)


os.makedirs(os.path.join(repo, "src"))
with open(os.path.join(repo, "src", "lib.rs"), "w") as f:
    f.write("pub fn answer() -> u32 {\n    41\n}\n")
with open(os.path.join(repo, "README.md"), "w") as f:
    f.write("# demo\n")
git("init", "-q", "-b", "main")
git("add", ".")
git("commit", "-q", "-m", "init")
with open(os.path.join(repo, "src", "lib.rs"), "w") as f:
    f.write("pub fn answer() -> u32 {\n    42\n}\n")
with open(editor, "w") as f:
    f.write('#!/bin/sh\necho "$@" > "%s"\necho "// edited by fake editor" >> "$1"\n' % editor_log)
os.chmod(editor, 0o755)

env = dict(os.environ, TERM="xterm-256color", COLORTERM="truecolor", EDITOR=editor)
env["XDG_CONFIG_HOME"] = os.path.join(work, "config")
env.pop("VISUAL", None)
env.pop("NO_COLOR", None)

pid, fd = pty.fork()
if pid == 0:
    os.chdir(repo)
    os.execve(binary, [binary], env)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 35, 120, 0, 0))

raw = ""
failures = 0


@atexit.register
def cleanup():
    if pid and not os.waitpid(pid, os.WNOHANG)[0]:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    os.close(fd)
    temp.cleanup()


def read(*expected, timeout=5):
    """Wait for a redraw or EOF, retaining the control sequences for checks."""
    global raw
    chunk = bytearray()
    end = time.monotonic() + timeout
    raw = out = ""
    while time.monotonic() < end:
        ready, _, _ = select.select([fd], [], [], 0.05)
        if not ready:
            continue
        try:
            data = os.read(fd, 65536)
        except OSError:
            break
        if not data:
            break
        chunk.extend(data)
        raw = chunk.decode("utf-8", "replace")
        out = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", raw).replace(" ", "")
        if expected and all(needle in out for needle in expected):
            break
    return out


def check(name, ok):
    global failures
    failures += 0 if ok else 1
    print(("ok    " if ok else "FAIL  ") + name)


def margin(*args):
    subprocess.run([binary, *args], cwd=repo, check=True, capture_output=True, env=env)


def state():
    with open(os.path.join(repo, ".git", "margin", "state.json")) as f:
        return json.load(f)


out = read("+42")
check("enters the alternate screen", "\x1b[?1049h" in raw)
check("draws the header and the diff", "margin/demo" in out and "+42" in out)

check("paints a paper background", "48;2;" in raw)
os.write(fd, b"/")
out = read("Previous", "Next")
check("shows search keys", "up" in out and "down" in out)
os.write(fd, b"\x03")
read("Comment")
os.write(fd, b"jf")
read("Discard")
os.write(fd, b"smoke comment")
read("smokecomment")
os.write(fd, b"\x1b\r")
os.write(fd, b"second line")
read("secondline")
os.write(fd, b"\r")
out = read("c_01src/lib.rs:2", "c_01line2")
comments = state()["comments"]
check(
    "enter saves a comment and alt+enter adds a line",
    len(comments) == 1 and comments[0]["body"] == "smoke comment\nsecond line",
)
check("shows the comment in the panel and inline", "c_01src/lib.rs:2" in out and "c_01line2" in out)

margin("resolve", "c_01")
check("reflects a CLI resolve while running", "c_01resolved" in read("c_01resolved"))
margin("reopen", "c_01")
check("reflects a CLI reopen while running", "c_01src/lib.rs:2" in read("c_01src/lib.rs:2"))

with open(os.path.join(repo, "README.md"), "a") as f:
    f.write("watched change\n")
check("refreshes when files change on disk", "README.md" in read("README.md"))

os.write(fd, b"e")
out = read("editedbyfakeeditor")
args = open(editor_log).read().strip() if os.path.exists(editor_log) else ""
check("runs the terminal editor on the current file", args.endswith("src/lib.rs"))
left, entered = raw.find("\x1b[?1049l"), raw.rfind("\x1b[?1049h")
check("suspends and restores the interface around the editor", 0 <= left < entered)
check("refreshes after the editor exits", "editedbyfakeeditor" in out)

os.write(fd, b"q")
read()
exited, status = os.waitpid(pid, os.WNOHANG)
if not exited:
    time.sleep(0.1)
    exited, status = os.waitpid(pid, os.WNOHANG)
if not exited:
    sys.exit("Margin did not exit after q")
pid = None
check("exits with status 0", os.WIFEXITED(status) and os.WEXITSTATUS(status) == 0)
check("leaves the alternate screen and mouse capture", "\x1b[?1049l" in raw and "\x1b[?1000l" in raw)
dirty = subprocess.run(
    ["git", "status", "--porcelain", "--untracked-files=all"], cwd=repo,
    capture_output=True, check=True, text=True,
).stdout
check("only expected files changed", dirty.splitlines() == [" M README.md", " M src/lib.rs"])
with open(os.path.join(repo, "src", "lib.rs")) as f:
    check("only the editor changed the source", f.read() == "pub fn answer() -> u32 {\n    42\n}\n// edited by fake editor\n")

sys.exit(1 if failures else 0)
