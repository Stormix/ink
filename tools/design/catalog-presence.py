"""Keep two local CLI participants connected until the disposable demo renders."""
import json
import subprocess
import sys
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def participants(output):
    lines = []
    for line in output:
        lines.append(line)
        if line.rstrip() == "}":
            return [p["name"] for p in json.loads("".join(lines))["presence"] if not p["human"]]
    raise RuntimeError("The demo agent exited before setting presence")


def disconnect(clients):
    while clients:
        client = clients.pop()
        try:
            client.communicate(timeout=3)
        except subprocess.TimeoutExpired:
            client.kill()
            client.wait(timeout=3)


def capture(work, out):
    group = uuid.uuid4().hex
    flags = dict(cwd=work, creationflags=subprocess.CREATE_NO_WINDOW, text=True)
    cli = [work / "ink-cli.exe", "--pipe", group, "--name"]
    args = [work / "ink.exe", "--demo", "--pipe", group, "--", "--size", "1280x820",
            "--scale", "1", "--settle", "--at", "3", "--realtime",
            "--script", f"{out}.events.json", "--snap", f"{out}.png", "--tree", f"{out}.tree.json"]
    editor = subprocess.Popen(args, stdin=subprocess.DEVNULL, **flags)
    clients = []
    try:
        # Discovery succeeds only after the isolated demo registers.
        deadline = time.monotonic() + 2
        while editor.poll() is None and time.monotonic() < deadline:
            ready = subprocess.run([*cli, "Ready", "-c", ".documents"], stdin=subprocess.DEVNULL,
                                   capture_output=True, timeout=3, **flags)
            if not ready.returncode:
                break
        else:
            raise RuntimeError("The private demo failed to register")
        # Slots follow connection order, but the activity list sorts by random session ID.
        with ThreadPoolExecutor(max_workers=1) as reader:
            while time.monotonic() < deadline:
                for name, presence in (("Vale", {"selection": ["artist"]}),
                                       ("Noa", {"selection": ["title"], "cursor": {"x": 32, "y": 323}})):
                    agent = subprocess.Popen([*cli, name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, **flags)
                    clients.append(agent)
                    agent.stdin.write(".call set_presence " + json.dumps(presence) + "\n")
                    agent.stdin.flush()
                    try:
                        names = reader.submit(participants, agent.stdout).result(timeout=deadline - time.monotonic())
                    except TimeoutError:
                        agent.kill()
                        raise RuntimeError("Timed out setting demo presence") from None
                if names == ["Vale", "Noa"]:
                    break
                disconnect(clients)
            else:
                raise RuntimeError("Could not establish Vale, Noa in activity order")
        if editor.wait(timeout=12):
            raise RuntimeError("Presence capture failed")
    finally:
        if editor.poll() is None:
            editor.kill()
            editor.wait(timeout=3)
        disconnect(clients)


if __name__ == "__main__":
    capture(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
