#!/usr/bin/env python3
"""Real OpenCode ACP in a temporary home, talking to a local test provider."""
import json
import loopback
import os
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path.cwd().resolve()
if ROOT.name == "work" and Path.home().resolve() == ROOT.parent / "home":
    # Run isolated capability checks as-is, without injecting a test provider.
    loopback.probe("opencode")
HOME = ROOT / "test-home"
CONFIG = HOME / ".config/opencode"
CONFIG.mkdir(parents=True, exist_ok=True)
LOG = ROOT / "protocol.jsonl"


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        tools = [t["function"]["name"] for t in data.get("tools", [])]
        history = data["messages"]
        with LOG.open("a") as f:
            print(json.dumps(dict(tools=tools, history=history), ensure_ascii=False), file=f)
        relay = (ROOT / "relay").exists()
        progress = (ROOT / "public-progress").exists()
        if progress:
            action, params = "together_progress", {"text": "Two alerts need verification."}
        elif relay:
            action, params = "together_direct", {"to": 3, "text": "核对测试材料#12"}
        else:
            action, params = "together_discover", {}
        discovery = next((t for t in tools if t.endswith(action)), None)
        args = json.dumps(params)
        if "execute" in tools and "- together" in history[0]["content"]:
            discovery="execute"
            args=json.dumps(dict(code=f"return await tools.together.{action}({args})"))
        if discovery and history[-1]["role"] != "tool":
            delta = {"tool_calls":[{"index":0,"id":"call_demo","type":"function","function":{"name":discovery,"arguments":args}}]}
            reason = "tool_calls"
        else:
            delta = {"content":"[SILENT]" if relay else ("已查询" if discovery else "输出")}
            reason = "stop"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        chunks = [({"role":"assistant"},None)]
        if progress and reason == "tool_calls":
            chunks.append(({"reasoning_content":"PRIVATE_TEST"},None))
        for chunk, finish in chunks + [(delta,None),({},reason)]:
            data = dict(id="demo", model="demo", object="chat.completion.chunk", created=1,
                        choices=[dict(index=0,delta=chunk,finish_reason=finish)])
            self.wfile.write(("data: " + json.dumps(data,ensure_ascii=False) + "\n\n").encode())
            if "reasoning_content" in chunk:
                self.wfile.flush()
                deadline = time.monotonic() + 5
                while not (ROOT / "phase-seen").exists() and time.monotonic() < deadline:
                    time.sleep(.02)
        self.wfile.write(b"data: [DONE]\n\n")


server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{server.server_port}/v1"
(CONFIG / "opencode.json").write_text(json.dumps({
    "enabled_providers":["fixture"],"model":"fixture/demo",
    "provider":{"fixture":{"npm":"@ai-sdk/openai-compatible","name":"fixture",
    "options":{"baseURL":url,"apiKey":"test"},"models":{"demo":{"name":"demo"}}}}}))
home = str(HOME)
env=dict(HOME=home,XDG_CONFIG_HOME=home+'/.config',XDG_DATA_HOME=home+'/.local/share',
         XDG_CACHE_HOME=home+'/.cache',XDG_STATE_HOME=home+'/.local/state',
         PATH=os.environ['PATH'],OPENCODE_DISABLE_MODELS_FETCH='true',OPENCODE_DISABLE_AUTOUPDATE='true')
# Forward only the private instructions file. Keep provider settings and credentials isolated.
if "OPENCODE_CONFIG_CONTENT" in os.environ:
    config = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])
    files = config.get("instructions", [])
    if files and Path(files[-1]).name == "together.md":
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps({"instructions": [files[-1]]})
# Integration tests are run by Cargo's harness, not by the desktop binary.
proc=subprocess.Popen([loopback.program("opencode"),"acp"],env=loopback.isolated(env),stdin=subprocess.PIPE,text=True)
for line in sys.stdin:
    msg=json.loads(line)
    for server in msg.get("params",{}).get("mcpServers",[]):
        path=Path(server["command"])
        if path.parent.name=="deps":
            server["command"]=str(path.parent.parent/loopback.BINARY)
    proc.stdin.write(json.dumps(msg)+"\n")
    proc.stdin.flush()
proc.stdin.close()
sys.exit(proc.wait())
