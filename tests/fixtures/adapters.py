#!/usr/bin/env python3
"""Strict stand-ins for stdio framing, local tools, permission decisions and cancellation."""

import json
import os
from pathlib import Path
import select
import socket
import sys
import time

args = sys.argv[1:]
root = Path.cwd()
mode = (root / "mode").read_text() if (root / "mode").exists() else "probe"
assert not any("secret_input" in s for s in args)


def write(**payload):
    print(json.dumps(payload, ensure_ascii=False), flush=True)


def read():
    return json.loads(input())


def arg(flag):
    return args[args.index(flag) + 1]


def mcp(endpoint, **request):
    if os.name == "nt":
        assert endpoint.startswith(r"\\.\pipe\together-")
        with open(endpoint, "r+b", buffering=0) as pipe:
            pipe.write((json.dumps(request) + "\n").encode())
            return pipe.readline().decode().strip()
    with socket.socket(socket.AF_UNIX) as client:
        client.connect(endpoint)
        client.sendall((json.dumps(request) + "\n").encode())
        return client.makefile().readline().strip()


def ready(endpoint):
    assert mcp(endpoint, method="tools/list") == "ok"


def discover(endpoint):
    result = json.loads(mcp(endpoint, name="together_discover", arguments={}))
    assert not result["isError"] and "同伴" in result["content"][0]["text"]


def active():
    (root / "active").touch()


# Dedicated instruction routing scenarios. Log only synthetic test data.
case_path = root / "scenario.json"
case = json.loads(case_path.read_text()) if case_path.exists() else {}


def record(**data):
    with (root / "routing.jsonl").open("a") as f:
        print(json.dumps(data, ensure_ascii=False), file=f)


def instruction_codex():
    req = read()
    assert req["method"] == "initialize"
    write(id=req["id"], result=dict(userAgent="codex-test/1.0"))
    assert read()["method"] == "initialized"
    req = read()
    developer = req["params"].get("developerInstructions", "")
    if req["method"] == "thread/resume":
        assert not developer and req["params"]["threadId"] == "saved"
    else:
        assert req["method"] == "thread/start"
        assert req["params"]["dynamicTools"]
        if developer and case.get("reject"):
            record(rejected="thread/start")
            write(id=req["id"], error=dict(code=-32602, message=case["reject"]))
            retry = read()
            del req["params"]["developerInstructions"]
            assert retry["method"] == "thread/start" and req["params"] == retry["params"]
            req, developer = retry, ""
    write(id=req["id"], result=dict(thread=dict(id="saved")))
    req = read()
    assert req["method"] == "turn/start" and req["params"]["threadId"] == "saved"
    record(user=req["params"]["input"][0]["text"], developer=developer)
    write(id=req["id"], result=dict(turn=dict(id="t")))
    write(method="item/completed", params=dict(item=dict(type="agentMessage", text="ready")))
    write(method="turn/completed", params=dict(turn=dict(id="t", status="completed")))


def launch_file():
    assert "ROLE_345" not in str(args)
    for option in ("--append-system-prompt-file", "--append-system-prompt", "--agent-file"):
        if option in args:
            path = Path(arg(option))
            if case.get("old_cli"):
                print(f"unknown option {option}", file=sys.stderr, flush=True)
                sys.exit(2)
            break
    else:
        files = json.loads(os.getenv("OPENCODE_CONFIG_CONTENT", "{}")).get("instructions", [])
        if not files:
            return ""
        path = Path(files[-1])
        option = "instructions"
    assert path.is_absolute() and path.parent != root
    if os.name != "nt":
        assert path.stat().st_mode & 0o777 == 0o600
        assert path.parent.stat().st_mode & 0o777 == 0o700
    record(file=str(path), flag=option)
    return path.read_text()


def instruction_acp():
    startup = launch_file()
    req = read()
    assert req["method"] == "initialize"
    sessions = {"resume": {}}
    if "standard" in case:
        sessions["systemPrompt"] = case["standard"]
    hello = dict(protocolVersion=1, agentInfo=dict(name=case["name"], version=case["version"]),
                 agentCapabilities=dict(sessionCapabilities=sessions, loadSession=case.get("load", False)))
    write(id=req["id"], result=hello)
    for line in sys.stdin:
        req = json.loads(line)
        assert req["method"] in ("session/new", "session/load", "session/resume")
        p = req["params"]
        if req["method"] != "session/new":
            assert p["sessionId"] == "saved"
        standard = p.get("systemPrompt")
        if standard:
            assert not startup and standard["mode"] == "append"
            assert len(standard["content"]) == 1 and standard["content"][0]["type"] == "text"
            if case.get("reject"):
                record(rejected=req["method"])
                write(id=req["id"], error=dict(code=-32602, message=case["reject"]))
                continue
        servers = p["mcpServers"]
        slow = case.get("slow_tools")
        if servers and not slow:
            ready(servers[0]["args"][1])
        write(id=req["id"], result={"sessionId": "saved"})
        if slow:
            # Cold Kimi sessions can start answering ACP before the MCP child starts.
            assert os.environ.get("KIMI_MCP_STARTUP_WAIT_MS") == case["startup_wait"]
            if os.name == "nt":
                import ctypes
                import msvcrt
                time.sleep(2.25)
                pending = ctypes.c_ulong()
                handle = ctypes.c_void_p(msvcrt.get_osfhandle(sys.stdin.fileno()))
                assert ctypes.windll.kernel32.PeekNamedPipe(handle, None, 0, None, ctypes.byref(pending), None)
                assert pending.value == 0, "prompt before tools/list"
            else:
                assert not select.select([sys.stdin], [], [], 2.25)[0], "prompt before tools/list"
            ready(servers[0]["args"][1])
        method = req["method"]
        req = read()
        extension = ""
        if req["method"] == "_goose/unstable/session/system-prompt/set":
            params = req["params"]
            assert params["key"] == "together" and params["sessionId"] == "saved"
            assert params["mode"] == "append"
            if case.get("no_goose"):
                write(id=req["id"], error=dict(code=-32601, message="Method not found"))
            else:
                extension = params["text"]
                write(id=req["id"], result={})
            req = read()
        assert req["method"] == "session/prompt"
        record(method=method, startup=startup, extension=extension,
               standard=standard["content"][0]["text"] if standard else "",
               user=req["params"]["prompt"][0]["text"])
        if case.get("share_workspace"):
            if "ROLE_345" in startup:
                response = json.loads(mcp(servers[0]["args"][1], name="together_direct",
                                          arguments={"to": 2, "text": "check_672"}))
                assert not response["isError"]
            else:
                assert "ROLE_678" in startup
                active()
            assert read()["method"] == "session/cancel"
            write(id=req["id"], result=dict(stopReason="cancelled"))
            return
        if case.get("fail_turn"):
            write(id=req["id"], error=dict(code=-32602, message="unsupported systemPrompt"))
            return
        write(method="session/update", params=dict(sessionId="saved", update=dict(
            sessionUpdate="agent_message_chunk", content={"type":"text","text":"ready"})))
        write(id=req["id"], result=dict(stopReason="end_turn"))
        return


def stream(amp):
    startup = launch_file() if case else ""
    if amp and args == ["account", "list", "--json"]:
        print(json.dumps({"accounts": [{"active": True}]}, indent=2))
        return
    if amp:
        assert "--stream-json-input" in args and "--no-ide" in args
        assert "--dangerously-allow-all" not in args
        sid = "T-abc"
        resumed = args[:3] == ["threads", "continue", sid]
        if not resumed:
            assert arg("--visibility") == "private"
    else:
        assert arg("--permission-prompt-tool") == "stdio"
        req = read()
        assert req["request"]["subtype"] == "initialize"
        init = dict(
            account={"tokenSource": "test"},
            models=[{"value": "demo", "supportedEffortLevels": ["low"]}],
        )
        write(
            type="control_response",
            response=dict(subtype="success", request_id=req["request_id"], response=init),
        )
        if "--mcp-config" not in args:
            assert "--strict-mcp-config" in args
            return
        sid = "saved"
        resumed = "--resume" in args
        if resumed:
            assert arg("--resume") == sid
    server = json.loads(arg("--mcp-config"))
    endpoint = (server if amp else server["mcpServers"])["together"]["args"][1]
    ready(endpoint)
    msg = read()
    assert msg["type"] == "user" and "secret_input" in str(msg["message"]["content"])
    if case:
        record(user=msg["message"]["content"], startup=startup)
    if amp:
        assert msg["message"]["content"][0]["type"] == "text"
        assert not sys.stdin.read()
    write(type="system", subtype="init", model="demo", session_id=sid)
    write(type="result", subtype="success", result="ignored", parent_tool_use_id="other")
    text = "resumed" if resumed else "ready"
    if mode in ("hold", "hold-other"):
        active()
        if amp:
            time.sleep(20)
            return
        assert read()["request"]["subtype"] == "interrupt"
        if mode == "hold-other":
            sid = "another-session"
    elif mode == "permission":
        write(
            type="control_request",
            request_id="use",
            request=dict(subtype="can_use_tool", tool_name="Bash", input=dict(command="echo hi")),
        )
        decision = read()["response"]["response"]
        text = decision["behavior"]
        if text == "deny":
            (root / "denial").write_text(decision["message"])
    elif mode == "activity":
        write(type="assistant", message=dict(content=[
            dict(type="thinking", thinking="PRIVATE_THOUGHT"),
            dict(type="text", text="Checking records"),
            dict(type="tool_use", name="read", id="one", input={"path":"records.json"})
        ]))
        write(type="user", message=dict(content=[
            dict(type="tool_result", tool_use_id="one", content="42 rows")
        ]))
        discover(endpoint)
    elif mode == "mismatch":
        sid = "T-other"
    else:
        discover(endpoint)
    write(type="result", subtype="success", session_id=sid, result=text, is_error=False)


def pi():
    startup = launch_file() if case else ""
    saved = root / "demo.jsonl"
    resumed = False
    if "--extension" in args:
        extension = Path(arg("--extension")).read_text().splitlines()
        first = extension[0]
        endpoint = json.loads(first.split(" = ")[1].rstrip(";"))
        if mode == "node-pi":
            import subprocess
            subprocess.run(
                ["node", str(Path(__file__).with_name("pi-extension.mjs")), arg("--extension")],
                stdin=subprocess.DEVNULL, check=True, timeout=15,
            )
        else:
            ready(endpoint)
    for line in sys.stdin:
        req = json.loads(line)
        name = req["type"]
        data = {}
        if name == "get_state":
            saved.touch()
            if startup and "count" in case:
                report = Path(arg("--extension")).parent / "instruction-count"
                report.write_text(json.dumps(dict(id=case.get("report_id", "test"), count=case["count"])))
            data = dict(
                sessionId="test",
                sessionFile=str(saved),
                model={"provider": "fixture", "id": "demo"},
            )
        elif name == "get_available_models":
            data = dict(models=[{"provider": "fixture", "id": "demo", "reasoning": True}])
        elif name == "switch_session":
            assert req["sessionPath"] == str(saved)
            resumed = True
        write(type="response", success=True, command=name, id=req["id"], data=data)
        if name != "prompt":
            continue
        assert "secret_input" in req["message"]
        if case:
            record(user=req["message"], startup=startup)
        text = "resumed" if resumed else "ready"
        if mode == "hold":
            active()
            assert read()["type"] == "abort"
            write(type="agent_settled", aborted=True)
            break
        if mode == "permission":
            write(
                type="extension_ui_request",
                id="perm",
                method="confirm",
                title="bash",
                message="echo hi",
            )
            text = "allow" if read()["confirmed"] else "deny"
            if text == "deny":
                line = next(line for line in extension if line.startswith("const permissionDenied = "))
                (root / "denial").write_text(json.loads(line.split(" = ", 1)[1].rstrip(";")))
        elif mode == "activity":
            write(type="message_end", message=dict(role="assistant", content=[
                dict(type="thinking", thinking="PRIVATE_THOUGHT"),
                dict(type="text", text="Checking records"),
                dict(type="toolCall", name="read", id="one")
            ]))
            write(type="tool_execution_start", toolCallId="one", toolName="read", args={"path":"records.json"})
            write(type="tool_execution_end", toolCallId="one", toolName="read", result={"content":"42 rows"})
            discover(endpoint)
        elif mode != "node-pi":
            discover(endpoint)
        write(
            type="message_end",
            message=dict(
                role="assistant",
                content=[dict(type="thinking", thinking="private"), dict(type="text", text=text)],
                stopReason="stop",
            ),
        )
        write(type="agent_end", willRetry=False)
        write(type="agent_settled", aborted=False)
        break


def acp():
    if mode == "Muse":
        assert os.getenv("MUSE_EXPERIMENTAL_ACP") == "on"
    if mode == "VtCode":
        assert os.getenv("VT_ACP_ENABLED") == os.getenv("VT_ACP_ZED_ENABLED") == "1"
    req = read()
    assert req["method"] == "initialize"
    assert req["params"]["clientCapabilities"]["fs"] == {
        "readTextFile": False,
        "writeTextFile": False,
    }
    write(
        id=req["id"],
        result={
            "protocolVersion": 1,
            "authMethods": [{"id": "cursor_login"}],
            "agentCapabilities": {"sessionCapabilities": {"resume": {}}},
        },
    )
    req = read()
    if mode == "Cursor":
        assert req["method"] == "authenticate" and req["params"]["methodId"] == "cursor_login"
        write(id=req["id"], result={})
        req = read()
    assert req["method"] in ("session/new", "session/resume")
    resumed = req["method"] == "session/resume"
    if resumed:
        assert req["params"]["sessionId"] == "saved"
        if mode == "login":
            write(id=req["id"], error={"code": -32000, "message": "Not authenticated"})
            return
        if mode == "mismatch":
            write(id=req["id"], result={"sessionId": "other"})
            return
    servers = req["params"]["mcpServers"]
    if mode in ("OpenClaw", "PiAcp", "DeepAgents", "Ante", "probe"):
        assert servers == []
    else:
        assert len(servers) == 1 and servers[0]["name"] == "together"
        endpoint = servers[0]["args"][1]
        ready(endpoint)
    session = {
        "sessionId": "saved",
        "models": {"availableModels": [{"modelId": "demo"}]},
        "_meta": {"piAcp": {"startupInfo": "pi startup"}},
    }
    if mode == "localized-effort":
        session["configOptions"] = [{"id": "effort", "options": [{"value": "low"}]}]
    write(id=req["id"], result=session)
    if mode == "probe":
        return
    if mode == "localized-effort":
        change = read()
        assert change["method"] == "session/set_config_option"
        assert change["params"] == {"sessionId": "saved", "configId": "effort", "value": "low"}
        write(id=change["id"], result={"configOptions": [{"id": "effort", "currentValue": "low"}]})
    (root / "args").write_text(json.dumps(args))
    req = read()
    if mode == "Goose":
        assert req["method"] == "_goose/unstable/session/system-prompt/set"
        assert req["params"]["sessionId"] == "saved" and req["params"]["mode"] == "append"
        write(id=req["id"], error={"code": -32601, "message": "Method not found"})
        req = read()
    assert (
        req["method"] == "session/prompt" and "secret_input" in req["params"]["prompt"][0]["text"]
    )
    if mode in ("OpenClaw", "PiAcp", "DeepAgents", "Ante"):
        assert "together_discover" not in req["params"]["prompt"][0]["text"]
    else:
        if mode in ("split-approval", "crush-approval", "codex-approval"):

            def permit(session, call_id, **extra):
                fields = dict(kind="other", status="pending") if mode == "codex-approval" else {}
                fields.update(extra)
                write(
                    id=30,
                    method="session/request_permission",
                    params=dict(
                        sessionId=session,
                        toolCall={"toolCallId": call_id, **fields},
                        options=[{"kind": "allow_once", "optionId": "once"}],
                    ),
                )
                return read()["result"]["outcome"]

            def detail(call_id, status):
                write(
                    method="session/update",
                    params=dict(
                        sessionId="saved",
                        update=dict(
                            sessionUpdate="tool_call",
                            toolCallId=call_id,
                            title="mcp_together.together_discover",
                            kind="other",
                            status=status,
                            rawInput={"check": "current call"},
                        ),
                    ),
                )

            detail("closed", "in_progress")
            detail("closed", "completed")
            if mode == "codex-approval":
                for key, fields in [
                    ("wrong-kind", dict(kind="edit")),
                    ("done", dict(status="completed")),
                    ("other-title", dict(title="different")),
                    ("duplicate", {}),
                    ("", {}),
                ]:
                    detail(key, "in_progress")
                    if key == "duplicate":
                        detail(key, "in_progress")
                    assert permit("saved", key, **fields)["outcome"] == "cancelled"
                    assert permit("saved", key)["outcome"] == "cancelled"
            if mode == "crush-approval":

                def update(call_id, title, **fields):
                    write(
                        method="session/update",
                        params=dict(
                            sessionId="saved",
                            update=dict(toolCallId=call_id, title=title, kind="other", **fields),
                        ),
                    )

                for key in ("stale", "empty", "different", "current"):
                    if key != "stale":
                        update(
                            key, "together_discover", sessionUpdate="tool_call", status="pending"
                        )
                    if key != "empty":
                        update(
                            key,
                            "other" if key == "different" else "together_discover",
                            sessionUpdate="tool_call_update",
                            rawInput={"check": "current call"},
                        )
                    if key != "current":
                        assert permit("saved", key)["outcome"] == "cancelled"
            else:
                detail("current", "in_progress")
            assert permit("other", "current")["outcome"] == "cancelled"
            assert permit("saved", "closed")["outcome"] == "cancelled"
            assert permit("saved", "current")["optionId"] == "once"
            assert permit("saved", "current")["outcome"] == "cancelled"
        if mode == "Qwen":
            write(
                id=10,
                method="session/request_permission",
                params={
                    "sessionId": "saved",
                    "toolCall": {
                        "_meta": {"toolName": "mcp__together__together_discover"},
                        "rawInput": {},
                    },
                    "options": [{"kind": "allow_once", "optionId": "once"}],
                },
            )
            assert read()["result"]["outcome"]["optionId"] == "once"
        discover(endpoint)
    chunks = [("other", "ignored"), ("saved", "resumed" if resumed else "ready")]
    if mode == "PiAcp":
        chunks.insert(1, ("saved", "pi startup"))
    for session, text in chunks:
        write(
            method="session/update",
            params=dict(
                sessionId=session,
                update={
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text},
                },
            ),
        )
    write(id=req["id"], result={"stopReason": "end_turn"})


def codearts():
    assert "--manual" in args and "--auto" not in args and "--full-access" not in args
    config = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])
    endpoint = config["mcp"]["together"]["command"][2]
    ready(endpoint)
    text = sys.stdin.read()
    assert "secret_input" in text
    sid = "ses_demo"
    if "--session" in args:
        assert arg("--session") == sid
    if mode == "mismatch":
        sid = "ses_other"
    write(type="step_start", sessionID=sid, part={"id": "first"})
    write(type="text", sessionID=sid, part={"text": "unfinished"})
    if mode == "hold":
        active()
        time.sleep(20)
        return
    if mode == "incomplete":
        return
    write(type="tool_use", sessionID=sid, part={
        "id": "check", "tool": "read", "state": {"status": "completed", "output": "42 rows"}
    })
    discover(endpoint)
    write(type="step_finish", sessionID=sid, part={"reason": "tool-calls"})
    write(type="step_start", sessionID=sid, part={"id": "second"})
    write(type="reasoning", sessionID=sid, part={"text": "private"})
    write(type="text", sessionID=sid, part={"text": "resumed" if "--session" in args else "ready"})
    write(type="step_finish", sessionID=sid, part={"reason": "stop"})
    if mode == "exit-error":
        sys.exit(1)


def zulu():
    assert arg("--display") == "task-json" and arg("--mode") == "Ask"
    assert "--disable-auto-approve" in args and "--disable-hooks" in args
    assert arg("--on-requires-action") == "fail"
    (root / "launcher_prompt").write_text(arg("--query"))
    req = Path(arg("--attach-file"))
    assert os.name == "nt" or not (req.parent.stat().st_mode & 0o077)
    assert "secret_input" in req.read_text() and "together_discover" not in req.read_text()
    (root / "request_path").write_text(str(req))
    if mode == "hold":
        active()
        time.sleep(20)
        return
    sid = "conversation-1"
    if "--conversation" in args:
        assert arg("--conversation") == sid
    write(
        conversationId="other" if mode == "mismatch" else sid,
        status="exception" if mode == "incomplete" else "ok",
        content="resumed" if "--conversation" in args else "ready",
    )
    if mode == "exit-error":
        sys.exit(1)


def rovo():
    from http.server import BaseHTTPRequestHandler
    from socketserver import ThreadingTCPServer

    token = os.environ["ROVODEV_SERVE_SESSION_TOKEN"]
    assert len(token) == 36 and token not in str(args)
    assert args[3:] == ["--respect-configured-permissions"]

    class Rovo(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def read_payload(self):
            assert self.headers["Authorization"] == "Bearer " + token
            return json.loads(
                self.rfile.read(int(self.headers.get("Content-Length", "0"))) or b"{}"
            )

        def send(self, payload, session=False):
            self.send_response(200)
            if session:
                self.send_header("x-session-id", "rv_one")
            self.end_headers()
            self.wfile.write(json.dumps(payload).encode())

        def do_POST(self):
            if self.path != "/v3/set_chat_message":
                assert self.headers.get("Content-Length") == "0"
                assert not self.headers.get("Transfer-Encoding")
            data = self.read_payload()
            if self.path == "/v3/sessions/create":
                assert not (root / "saved").exists()
                (root / "saved").touch()
                self.send({}, True)
            elif self.path == "/v3/sessions/rv_one/restore":
                assert (root / "saved").exists()
                self.server.resumed = True
                self.send({})
            elif self.path == "/v3/set_chat_message":
                assert (
                    "secret_input" in data["message"] and "together_discover" not in data["message"]
                )
                assert data["context"] == []
                assert self.server.ask and self.server.model
                (root / "sent").touch()
                self.send({})
            elif self.path == "/v3/cancel":
                self.send({"cancelled": mode == "hold"})
            else:
                self.send_error(400)

        def do_PUT(self):
            data = self.read_payload()
            if self.path == "/v3/agent-mode":
                assert data == {"mode": "ask"}
                self.server.ask = True
                self.send({"mode": "default"} if mode == "refuse_ask" else data)
            elif self.path == "/v3/agent-model":
                assert data == {"model_id": "demo"}
                self.server.model = True
                self.send(data)
            else:
                self.send_error(400)

        def do_GET(self):
            self.read_payload()
            if self.path == "/healthcheck":
                self.send({"status": "entitlement check failed" if mode == "auth" else "healthy"})
            elif self.path == "/v3/agent-models":
                self.send({"models": [{"model_id": "demo"}]})
            elif self.path == "/v3/sessions/current_session":
                self.send(
                    {"workspace_path": str(root), "id": "other" if mode == "mismatch" else "rv_one"}
                )
            elif (
                self.path
                == "/v3/stream_chat?pause_on_call_tools_start=true&enable_deferred_tools=true"
            ):
                assert (root / "sent").exists()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                if mode in ("hold", "unconfirmed"):
                    active()
                    time.sleep(60)
                    return
                self.event("part_start", part=dict(part_kind="thinking", content="private"))
                self.event("part_start", part=dict(part_kind="text", content="re"))
                self.event(
                    "part_delta",
                    delta=dict(
                        part_delta_kind="text",
                        content_delta="sumed" if self.server.resumed else "ady",
                    ),
                )
                if mode == "incomplete":
                    return
                if mode == "tool":
                    self.event("on_call_tools_start")
                self.event("close")
            else:
                self.send_error(400)

        def event(self, name, **data):
            self.wfile.write(f"event: {name}\ndata: {json.dumps(data)}\n\n".encode())

    # HTTPServer looks up the host name before it starts listening. This
    # numeric loopback endpoint must be ready even when DNS is unavailable.
    with ThreadingTCPServer(("127.0.0.1", int(args[2])), Rovo) as server:
        server.daemon_threads = True
        server.resumed = False
        server.serve_forever()


def oz():
    assert arg("--output-format") == "ndjson"
    assert "--share" not in args and "--conversation" not in args
    (root / "launcher_prompt").write_text(arg("--prompt"))
    config = Path(arg("--file"))
    assert os.name == "nt" or config.parent.stat().st_mode & 0o077 == 0
    data = json.loads(config.read_text())
    assert "secret_input" in data["base_prompt"] and data["model_id"] == "demo"
    assert "together_discover" in data["base_prompt"]
    endpoint = data["mcp_servers"]["together"]["args"][1]
    ready(endpoint)
    (root / "config_path").write_text(str(config))
    write(type="system", event_type="conversation_started", conversation_id="cloud")
    write(type="agent", text="working")
    if mode == "normal":
        write(type="tool_call", tool="mcp", tool_call_id="lookup", arguments={"path": "records.json"})
    else:
        write(type="tool_call", tool="mcp")
    discover(endpoint)
    if mode == "normal":
        write(type="tool_result", tool_call_id="lookup", result="42 rows")
    else:
        write(type="tool_result", tool="mcp")
    write(type="agent_reasoning", text="private")
    if mode != "incomplete":
        write(type="agent", text="ready")
    if mode == "exit-error":
        sys.exit(1)


if case.get("codex"):
    instruction_codex()
elif case.get("name"):
    instruction_acp()
elif args == ["whoami", "--output-format", "json"]:
    write(uid="test", type="user")
elif args[:2] == ["agent", "run"]:
    oz()
elif args[:2] == ["rovodev", "serve"]:
    rovo()
elif args == ["status"]:
    print("状态：已登录")
elif args[:2] == ["run", "--format"]:
    codearts()
elif args[:2] == ["run", "--mode"]:
    zulu()
elif "--mode" in args and arg("--mode") == "rpc":
    pi()
elif "--input-format" in args:
    stream(False)
elif "--execute" in args or args[:2] == ["account", "list"]:
    stream(True)
elif args == ["--version"]:
    print("1.2.3")
elif "--readonly" in args or "--message-file" in args:
    if "--message-file" in args:
        request = Path(arg("--message-file"))
        assert request.is_file() and request.parent != root and not sys.stdin.read()
        text = request.read_text()
    else:
        text = sys.stdin.read()
    if mode == "group-context":
        batch = json.loads(text.split("\n")[-1])
        record(user=batch)
        # A public card or a mention must never authorize a direct reply to a group.
        write(together_reply_to=batch["new_messages"][0]["id"], text="unsent")
        sys.exit(0)
    if mode in ("explicit", "ordinary"):
        msg = json.loads(text.split("\n")[-1])["new_messages"][0]
        assert msg["text"] == "帮忙检查" and msg["from"] == 1
        if mode == "explicit":
            write(together_reply_to=msg["id"], text="证据")
        else:
            print("普通工作记录")
        sys.exit(0)
    assert "secret_input" in text and "together_discover" not in text
    if "--message-file" in args:
        assert arg("--chat-mode") == "ask"
        Path(arg("--llm-history-file")).write_text(
            "TO LLM now\nUSER secret_input\nLLM RESPONSE now\nASSISTANT ready\n"
        )
        print("not the reply")
    else:
        print("ready")
    if mode == "exit-error":
        sys.exit(1)
else:
    acp()
