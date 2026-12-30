#!/usr/bin/env python3
"""Real Codex app-server with a loopback-only, scripted Responses endpoint.

Runs in the temporary working directory supplied by tests/process/native.rs.
No user credentials or external model calls are required.
"""
import json
import loopback
import os
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path.cwd()
if sys.argv[1:3] == ["app-server", "generate-json-schema"]:
    loopback.probe("codex")
ACP = Path(sys.argv[0]).stem == "codex-acp"
HOME = ROOT / ("test-acp-home" if ACP else "test-home")
HOME.mkdir(exist_ok=True)
LOG = ROOT / ("acp.jsonl" if ACP else "protocol.jsonl")


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        if self.headers.get("Content-Encoding") == "zstd":
            data = subprocess.check_output(["zstd", "-dq"], input=data)
        req = json.loads(data)
        tools = [t.get("name") for t in req["tools"]]
        history = req["input"]
        with LOG.open("a") as f:
            print(json.dumps(dict(tools=tools, history=history), ensure_ascii=False), file=f)
        seq = len(LOG.read_text().splitlines())
        last = history[-1]
        if (ROOT / "wrap-up").exists() and seq == 1:
            item = dict(type="function_call", id="fc_wrap1", call_id="wrap1",
                        name="together_history", arguments="{}")
        elif (ROOT / "wrap-up").exists() and seq == 2:
            item = dict(type="function_call", id="fc_wrap2", call_id="wrap2", name="together_direct",
                        arguments=json.dumps({"to": 1, "text": "corrected finding"}))
        elif (ROOT / "relay").exists() and seq == 1:
            item = dict(type="function_call", id="fc_1", call_id="call_1", name="together_direct",
                        arguments=json.dumps({"to": 2, "text": "查阅入口#12"}))
        elif seq == 1:
            name = next((t for t in tools if t and t.endswith("together_discover")), "together_discover")
            item = dict(type="function_call", id="fc_1", call_id="call_1", name=name, arguments="{}")
            for namespace in req["tools"]:
                if namespace.get("type") == "namespace" and any(
                    t.get("name") == name for t in namespace["tools"]
                ):
                    item["namespace"] = namespace["name"]
        else:
            text = "已发现" if last["type"] == "function_call_output" else "已继续"
            if (ROOT / "relay").exists():
                # A final review can follow the report if a teammate is still finishing.
                text = "已核验入口#12" if "凭据#12" in json.dumps(history, ensure_ascii=False) else "[SILENT]"
            item = dict(type="message", id="msg_"+str(seq), role="assistant", status="completed",
                        phase="final_answer", content=[dict(type="output_text", text=text, annotations=[])])
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def send(kind, **kwargs):
            payload = json.dumps(dict(type=kind, **kwargs), ensure_ascii=False)
            self.wfile.write(("event: " + kind + "\ndata: " + payload + "\n\n").encode())

        resp = dict(id="resp_"+str(seq), object="response", model=req["model"], output=[], status="in_progress")
        send("response.created", response=resp)
        output = []
        if seq == 1 and (ROOT / "public-summary").exists():
            reasoning = dict(type="reasoning", id="rs_progress", summary=[])
            send("response.output_item.added", output_index=0, item=reasoning)
            summary = dict(type="summary_text", text="Check available teammates.")
            send("response.reasoning_summary_part.added", item_id=reasoning["id"], output_index=0,
                 summary_index=0, part=dict(type="summary_text", text=""))
            send("response.reasoning_summary_text.delta", item_id=reasoning["id"], output_index=0,
                 summary_index=0, delta=summary["text"])
            reasoning["summary"].append(summary)
            send("response.output_item.done", output_index=0, item=reasoning)
            output.append(reasoning)
        send("response.output_item.added", output_index=len(output), item=item)
        if ACP and item["type"] == "message":
            send("response.output_text.delta", item_id=item["id"], output_index=0, content_index=0, delta=text)
        send("response.output_item.done", output_index=len(output), item=item)
        resp.update(status="completed", output=output + [item], usage=dict(input_tokens=17, output_tokens=12, total_tokens=29))
        send("response.completed", response=resp)


server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
(HOME / "config.toml").write_text(f'''
model = "gpt-5.2"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "read-only"
[model_providers.fixture]
name = "fixture"
base_url = "http://127.0.0.1:{server.server_port}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
''')
env = dict(PATH=os.environ["PATH"], CODEX_HOME=str(HOME), HOME=str(HOME), LANG="en_US.UTF-8")
if ACP:
    import shutil

    # The fixture only models Responses API turns. Ask the test client to
    # review each action, instead of asking a second model to assess it.
    env.update(
        INITIAL_AGENT_MODE="read-only",
        CODEX_PATH=shutil.which("codex"),
        OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}/v1",
    )
    proc = subprocess.Popen(["codex-acp"], env=loopback.isolated(env), stdin=subprocess.PIPE, text=True)
    for line in sys.stdin:
        msg = json.loads(line)
        for spec in msg.get("params", {}).get("mcpServers", []):
            path = Path(spec["command"])
            if path.parent.name == "deps":
                spec["command"] = str(path.parent.parent / loopback.BINARY)
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()
    proc.stdin.close()
    sys.exit(proc.wait())
sys.exit(subprocess.call([loopback.program("codex"), "app-server"], env=loopback.isolated(env)))
