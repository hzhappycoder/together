#!/usr/bin/env python3
"""Run installed Gemini CLI against a scripted local Gemini endpoint."""
import json
import loopback
import os
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path.cwd()
HOME = ROOT / "test-home"
CONFIG = HOME / ".gemini"
CONFIG.mkdir(parents=True, exist_ok=True)
LOG = ROOT / "protocol.jsonl"
(CONFIG / "trustedFolders.json").write_text(json.dumps({str(ROOT):"TRUST_FOLDER"}))


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"models":[]}')

    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        tools = [d["name"] for t in req.get("tools", []) for d in t.get("functionDeclarations", [])]
        history = req.get("contents",[])
        with LOG.open("a") as f:
            print(json.dumps(dict(path=self.path,tools=tools,history=history),ensure_ascii=False),file=f)
        relay = (ROOT / "relay").exists()
        action = "together_direct" if relay else "together_discover"
        discovery = next((t for t in tools if t.endswith(action)), None)
        part = dict(text="[SILENT]" if relay else ("已查询" if discovery else "测试"))
        if discovery and not any("functionResponse" in p for p in history[-1]["parts"]):
            args = {"to": 1, "text": "凭据#12"} if relay else {}
            part=dict(functionCall=dict(name=discovery,args=args))
        result=dict(candidates=[dict(content=dict(role="model", parts=[part]),finishReason="STOP",index=0)],
                    usageMetadata=dict(promptTokenCount=42,candidatesTokenCount=7,totalTokenCount=49))
        if "countTokens" in self.path:
            result=dict(totalTokens=42)
        self.send_response(200)
        stream="streamGenerateContent" in self.path
        self.send_header("Content-Type", "text/event-stream" if stream else "application/json")
        self.end_headers()
        data=json.dumps(result, ensure_ascii=False)
        self.wfile.write((("data: "+data+"\n\n") if stream else data).encode())


server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{server.server_port}"
(CONFIG / "settings.json").write_text(json.dumps({
    "security":{"auth":{"selectedType":"gemini-api-key"}},
    "general":{"enableAutoUpdate":False},"telemetry":{"enabled":False},
    "model":{"name":"gemini-2.5-flash"}}))
env=dict(HOME=str(HOME),GEMINI_CLI_HOME=str(HOME),PATH=os.environ["PATH"],
         GEMINI_API_KEY="local-test-only",GOOGLE_GEMINI_BASE_URL=url,
         NO_PROXY="127.0.0.1,localhost",LANG="en_US.UTF-8")
proc=subprocess.Popen([loopback.program("gemini"),"--acp"],env=loopback.isolated(env),stdin=subprocess.PIPE,text=True)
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
