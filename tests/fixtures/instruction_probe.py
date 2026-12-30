#!/usr/bin/env python3
"""Copied per test. Only the isolated CLI and synthetic diagnostics run here."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

args = sys.argv[1:]
base = Path(__file__).parent
config = json.loads((base / "check.json").read_text())
# Windows can report an 8.3 path for the temp directory. Resolve both
# sides before distinguishing a capability check from a normal turn.
cwd = Path.cwd().resolve()
if cwd.name != "work" or Path.home().resolve() != cwd.parent / "home":
    import runpy
    runpy.run_path(config["adapter"], run_name="__main__")
    sys.exit(0)

root = cwd.parent
assert not (cwd / "scenario.json").exists()
assert "KIMI_MCP_STARTUP_WAIT_MS" not in os.environ
if os.name == "nt":
    assert sys.flags.utf8_mode and sys.stdout.encoding == "utf-8"
    for key in ("USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP"):
        assert root in Path(os.environ[key]).resolve().parents
else:
    assert root.stat().st_mode & 0o777 == 0o700
assert Path(os.environ["XDG_CONFIG_HOME"]).resolve() == root / "home/.config"
assert not any(k.endswith(("_TOKEN", "_API_KEY", "_SECRET")) for k in os.environ)
for text in (str(args), str(dict(os.environ))):
    assert "secret_input" not in text and "ROLE_345" not in text
result = config["result"]
if result == "installed":
    # Optional check of a real entry point. Its user turn stays in adapters.py.
    if os.name == "nt":
        sys.exit(subprocess.call([config["program"], *args]))
    os.execv(config["program"], [config["program"], *args])


def record(event):
    with (base / "checks.jsonl").open("a") as out:
        print(json.dumps(dict(event=event, root=str(root), pid=os.getpid())), file=out)


def respond(method, **reply):
    req = json.loads(input())
    assert req["method"] == method
    if method == "initialize":
        assert req["params"]["clientCapabilities"] == {
            "fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False,
        }
    if method == "session/new":
        p = req["params"]
        assert Path(p["cwd"]).resolve() == cwd and p["mcpServers"] == []
        assert "systemPrompt" not in p
        if result == "read":
            import urllib.request
            url = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])["instructions"][0]
            assert url.startswith("http://127.0.0.1:")
            assert urllib.request.urlopen(url, timeout=2).read() == b"OK"
            record("callback")
    print(json.dumps(dict(jsonrpc="2.0", id=req["id"], result=reply)), flush=True)


if result == "hang":
    record("hanging")
    time.sleep(60)
    sys.exit(1)
if result == "pause" and args[:2] == ["debug", "config"]:
    record("paused")
    while not (base / "release").exists():
        time.sleep(0.01)
if args[:2] == ["app-server", "generate-json-schema"]:
    record("schema")
    schema = Path(args[args.index("--out") + 1]) / "v2/ThreadStartParams.json"
    schema.parent.mkdir()
    fields = dict(cwd={}, model={})
    if result == "schema":
        fields["developerInstructions"] = dict(type=["string", "null"])
    if result == "fifo":
        if os.name == "nt":
            schema.mkdir()  # Non-regular result without requiring symlink privileges.
        else:
            os.mkfifo(schema)
    else:
        schema.write_text(json.dumps(dict(properties=fields)))
    sys.exit(0)
if args == ["debug", "config", "--standalone"]:
    record("debug")
    info = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])
    path = Path(info["instructions"][0])
    assert path.resolve() == root / "check.md" and path.read_text() in info["model"]
    if result == "unrecognized":
        del info["instructions"]
    if result == "unknown":
        info = {}
    print(json.dumps([dict(info=info)]))
    sys.exit(0)
if args == ["acp"]:
    record("acp")
elif "--extension" in args:
    record("extension")
    assert Path(args[args.index("--extension") + 1]).resolve() == root / "check.mjs"
    if result == "file":
        sys.exit("unknown option --extension")
    (root / "count").write_text(result)
    if "--mode" in args:
        assert "--no-session" in args and "--no-tools" in args
        sys.exit(0)
elif result == "ignored":
    assert "--agent-file" in args
    record("ignored")
else:
    flag, file = args[:2]
    assert flag in ("--append-system-prompt", "--append-system-prompt-file", "--agent-file")
    if result == "rejected":
        record("rejected")
        sys.exit(f"Error: no such option: {flag}")
    if result == "other":
        record("other")
        sys.exit(f"unknown option --strict-mcp-config; usage: {flag}")
    if not Path(file).is_file():
        record("missing")
        sys.exit(f"No such file or directory: {file}")
    assert "ROLE_345" not in Path(file).read_text()
    if flag == "--agent-file":
        assert "${base_prompt}" in Path(file).read_text()
    record("valid")
    if "-p" in args:
        assert not sys.stdin.read()
        sys.exit(0)

assert args[-1] == "acp"
respond("initialize", protocolVersion=1)
respond("session/new", sessionId="throwaway")
# Fail the test if a prompt or an extension request follows session setup.
for line in sys.stdin:
    record("unexpected")
