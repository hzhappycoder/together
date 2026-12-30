#!/usr/bin/env python3
"""Real local CLI with fake credentials and a loopback-only scripted model."""

import json
import loopback
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

root = Path.cwd().resolve()
if root.name == "work" and Path.home().resolve() == root.parent / "home":
    program = Path(sys.argv[0]).stem
    loopback.probe(program)
home = root / "test-home"
home.mkdir(exist_ok=True)
log = root / "protocol.jsonl"


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        names = [t.get("function", t)["name"] for t in request.get("tools", [])]
        history = request.get("messages", [])
        with log.open("a") as f:
            record = dict(tools=names, history=history)
            if cli in ("pi", "claude", "openclaude", "kimi", "goose", "omp", "mcode", "code-acp"):
                record["system"] = request.get("system", "")
            print(json.dumps(record, ensure_ascii=False), file=f)
        tool = next((n for n in names if n.endswith("together_discover")), None)
        # Some CLIs append user-role system reminders after the real user input.
        query = next(
            (
                i
                for i in reversed(range(len(history)))
                if history[i].get("role") == "user"
                and "new_messages" in str(history[i])
                and any(k in str(history[i]) for k in ("查询伙伴", "继续对话", "帮忙检查"))
            ),
            -1,
        )
        last = str(history[query]) if query >= 0 else ""
        subsequent = history[query + 1 :]
        call = (
            tool
            and cli not in ("mcode", "code-acp", "omp")
            and "查询伙伴" in last
            and "同伴" not in str(history)
            and not any(m.get("role") == "tool" or "tool_result" in str(m) for m in subsequent)
        )
        text = "已继续" if "继续对话" in last else "已查询"
        if cli in ("cn", "aider", "deepagents-acp", "ante-acp") and "帮忙检查" in last:
            envelope, _ = json.JSONDecoder().raw_decode(last[last.index('{"new_messages":') :])
            message = envelope["new_messages"][0]
            assert message["text"] == "帮忙检查"
            text = json.dumps(
                {"together_reply_to": message["id"], "text": "证据"}, ensure_ascii=False
            )
        arguments = {}
        if cli == "reasonix" and "use_capability" in names and "查询伙伴" in last:
            results = [m for m in subsequent if m.get("role") == "tool"]
            if not results:
                call, tool = True, "use_capability"
                arguments = {
                    "action": "call",
                    "capability_id": "mcp-tool:together/together_discover",
                    "arguments": {},
                }
        if cli == "vibe-acp" and "search_tool_functions" in names and "查询伙伴" in last:
            results = [str(m.get("content")) for m in subsequent if m.get("role") == "tool"]
            if not results:
                tool, call = "search_tool_functions", True
                arguments = {"mode": "best_match", "query": "together_discover"}
            elif len(results) == 1 and "mcp_together.together_discover" in results[0]:
                tool, call = "run_typescript", True
                arguments = {
                    "code": "async function main() { return await tools.mcp_together.together_discover({}); }"
                }
        if cli == "codearts" and "tool_call" in names and "查询伙伴" in last:
            if not any(m.get("role") == "tool" for m in subsequent):
                call, tool = True, "tool_call"
                arguments = {"id": "together_together_discover", "args": {}}
        if cli == "mimo" and "mcp_tool_search" in names and "查询伙伴" in last:
            results = [str(m.get("content")) for m in subsequent if m.get("role") == "tool"]
            if not results:
                call, tool = True, "mcp_tool_search"
                arguments = {"query": "together_discover"}
            elif len(results) == 1:
                call, tool = True, "mcp_tool_use"
                arguments = {"name": "together_together_discover", "arguments": {}}
        self.send_response(200)
        if cli == "aider" or (cli in ("deepagents-acp", "crush") and not request.get("stream")):
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            data = dict(
                id="test",
                model=request["model"],
                object="chat.completion",
                created=1,
                choices=[
                    dict(
                        index=0,
                        message={"role": "assistant", "content": text},
                        finish_reason="stop",
                    )
                ],
                usage=dict(prompt_tokens=12, completion_tokens=5, total_tokens=17),
            )
            self.wfile.write(json.dumps(data).encode())
            return
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        model = request.get("model", "demo")
        if "/messages" in self.path:

            def event(kind, **data):
                payload = json.dumps(dict(type=kind, **data), ensure_ascii=False)
                self.wfile.write(f"event: {kind}\ndata: {payload}\n\n".encode())

            event(
                "message_start",
                message=dict(
                    type="message",
                    id="msg_test",
                    role="assistant",
                    content=[],
                    model=model,
                    stop_reason=None,
                    stop_sequence=None,
                    usage=dict(input_tokens=12, output_tokens=1),
                ),
            )
            if call:
                block = dict(type="tool_use", id="toolu_test", name=tool, input={})
                delta = dict(type="input_json_delta", partial_json="{}")
            else:
                block = dict(type="text", text="")
                delta = dict(type="text_delta", text=text)
            event("content_block_start", index=0, content_block=block)
            event("content_block_delta", index=0, delta=delta)
            event("content_block_stop", index=0)
            event(
                "message_delta",
                delta=dict(stop_reason="tool_use" if call else "end_turn", stop_sequence=None),
                usage=dict(output_tokens=5),
            )
            event("message_stop")
        else:
            if call:
                delta = dict(
                    tool_calls=[
                        dict(
                            index=0,
                            id=f"call_test_{len(history)}",
                            type="function",
                            function=dict(name=tool, arguments=json.dumps(arguments)),
                        )
                    ]
                )
            else:
                delta = dict(content=text)
            for chunk, finish in [
                ({"role": "assistant"}, None),
                (delta, None),
                ({}, "tool_calls" if call else "stop"),
            ]:
                data = dict(
                    id="test",
                    model=model,
                    object="chat.completion.chunk",
                    created=1,
                    choices=[dict(index=0, delta=chunk, finish_reason=finish)],
                )
                if cli in ("vibe-acp", "glm-acp-agent") and finish:
                    data["usage"] = dict(prompt_tokens=12, completion_tokens=5, total_tokens=17)
                self.wfile.write(("data: " + json.dumps(data) + "\n\n").encode())
            self.wfile.write(b"data: [DONE]\n\n")


server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{server.server_port}"
env = dict(
    HOME=str(home),
    PATH=os.environ["PATH"],
    LANG="en_US.UTF-8",
    XDG_CONFIG_HOME=str(home / ".config"),
    XDG_DATA_HOME=str(home / ".local/share"),
    XDG_CACHE_HOME=str(home / ".cache"),
    XDG_STATE_HOME=str(home / ".local/state"),
)
args = sys.argv[1:]
cli = Path(sys.argv[0]).stem
if cli == "aider":
    cache = home / ".aider/caches"
    cache.mkdir(parents=True, exist_ok=True)
    (cache / "model_prices_and_context_window.json").write_text(
        json.dumps({"openai/gpt-4o-mini": {"max_tokens": 4096, "mode": "chat"}})
    )
    env.update(
        OPENAI_API_BASE=url + "/v1",
        OPENAI_API_KEY="fake",
        LITELLM_LOCAL_MODEL_COST_MAP="True",
        HTTPS_PROXY="http://127.0.0.1:1",
        NO_PROXY="127.0.0.1,localhost",
    )
elif cli == "cn":
    config = home / ".continue"
    config.mkdir(exist_ok=True)
    (config / "config.yaml").write_text(f"""name: demo
version: 1.0.0
schema: v1
models:
  - name: demo
    provider: openai
    model: gpt-4o-mini
    apiBase: {url}/v1
    apiKey: fake
""")
elif cli == "glm-acp-agent":
    env.update(Z_AI_API_KEY="fixture", ACP_GLM_BASE_URL=url + "/v1")
elif cli == "deepagents-acp":
    env.update(OPENAI_API_KEY="fixture", OPENAI_BASE_URL=url + "/v1")
elif cli == "ante-acp":
    config = home / ".ante"
    config.mkdir(exist_ok=True)
    (config / "settings.json").write_text(
        json.dumps(dict(provider="anthropic", model="claude-sonnet-4-6", permission_mode="strict"))
    )
    env.update(ANTHROPIC_BASE_URL=url, ANTHROPIC_API_KEY="sk-ant-test")
elif cli == "crush":
    config = home / ".config/crush"
    config.mkdir(parents=True, exist_ok=True)
    env.update(CRUSH_GLOBAL_CONFIG=str(config), CRUSH_GLOBAL_DATA=str(home / ".data/crush"))
    model = dict(provider="fixture", model="demo")
    (config / "crush.json").write_text(
        json.dumps(
            dict(
                models=dict(large=model, small=model),
                providers=dict(
                    fixture=dict(
                        type="completions",
                        base_url=url + "/v1",
                        api_key="fixture",
                        models=[
                            dict(
                                id="demo",
                                name="demo",
                                context_window=128000,
                                default_max_tokens=5000,
                                pricing=dict(input=0, output=0, cache_create=0, cache_hit=0),
                            )
                        ],
                    )
                ),
                options=dict(
                    disable_provider_auto_update=True,
                    disable_metrics=True,
                    disable_default_providers=True,
                ),
            )
        )
    )
elif cli == "reasonix":
    config = home / ".reasonix"
    config.mkdir(exist_ok=True)
    env.update(REASONIX_HOME=str(config), FIXTURE_API_KEY="fake")
    (config / ".env").write_text("FIXTURE_API_KEY=fake\n")
    (config / "config.toml").write_text(f"""default_model = "fixture"
[[providers]]
name = "fixture"
kind = "openai"
base_url = "{url}/v1"
model = "gpt-4o-mini"
api_key_env = "FIXTURE_API_KEY"
""")
elif cli in ("pi", "pi-acp"):
    config = home / ".pi/agent"
    config.mkdir(parents=True, exist_ok=True)
    (config / "models.json").write_text(
        json.dumps(
            {
                "providers": {
                    "fixture": {
                        "baseUrl": url + "/v1",
                        "api": "openai-completions",
                        "apiKey": "fake",
                        "models": [{"id": "demo", "name": "demo"}],
                    }
                }
            }
        )
    )
    env["PI_SKIP_VERSION_CHECK"] = "1"
elif cli == "copilot":
    env.update(
        COPILOT_OFFLINE="true",
        COPILOT_PROVIDER_TYPE="openai",
        COPILOT_PROVIDER_WIRE_API="completions",
        COPILOT_PROVIDER_BASE_URL=url + "/v1",
        COPILOT_PROVIDER_API_KEY="fake",
        COPILOT_MODEL="demo",
    )
elif cli == "kilo":
    config = home / ".config/kilo"
    config.mkdir(exist_ok=True, parents=True)
    (config / "kilo.json").write_text(
        json.dumps(
            {
                "enabled_providers": ["fixture"],
                "model": "fixture/demo",
                "provider": {
                    "fixture": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Fixture",
                        "options": {"baseURL": url + "/v1", "apiKey": "fake"},
                        "models": {"demo": {"name": "demo"}},
                    }
                },
            }
        )
    )
    env.update(KILO_DISABLE_MODELS_FETCH="true", KILO_DISABLE_AUTOUPDATE="true")
elif cli in ("omp", "mcode", "code-acp"):
    env.update(
        HTTP_PROXY="http://127.0.0.1:0", HTTPS_PROXY="http://127.0.0.1:0",
        NO_PROXY="127.0.0.1,localhost", CI="true", NO_BROWSER="true",
    )
    if cli == "omp":
        config = home / ".omp/agent"
        config.mkdir(parents=True, exist_ok=True)
        env.update(PI_CODING_AGENT_DIR=str(config), PI_OFFLINE="1", OMP_SKIP_SETUP="1", PI_SKIP_VERSION_CHECK="1")
        (config / "models.yml").write_text(json.dumps(dict(providers=dict(fixture=dict(
            api="openai-completions", apiKey="fixture", baseUrl=url + "/v1",
            models=[dict(id="demo",name="Demo",contextWindow=128000,maxTokens=4096,supportsTools=True)]
        )))))
        args = ["--model","fixture/demo",*args]
    else:
        config = home / ".minimax"
        config.mkdir(exist_ok=True)
        env.update(MINIMAX_DATA_DIR=str(config), MCODE_ACP_NPM_BIN=str(home / "disabled-npm"))
        (config / "config.yaml").write_text(f"""defaultModel: custom_provider:fixture/demo
dataContribution:
  enabled: false
custom_provider:
  fixture:
    name: fixture
    kind: custom
    enabled: true
    api: openai-completions
    options:
      apiKey: fixture
      baseURL: {url}/v1
      authMode: api-key
    models:
      demo:
        limit:
          context: 128000
          output: 4096
""")
elif cli == "kimi":
    config = home / ".kimi-code"
    config.mkdir(exist_ok=True)
    (config / "config.toml").write_text(f"""default_model = "demo"
[providers.fixture]
type = "openai"
api_key = "fake"
base_url = "{url}/v1"

[models.demo]
provider = "fixture"
model = "demo"
max_context_size = 256000
max_output_size = 4096
""")
    env["KIMI_CODE_NO_AUTO_UPDATE"] = "1"
    if "KIMI_MCP_STARTUP_WAIT_MS" in os.environ:
        env["KIMI_MCP_STARTUP_WAIT_MS"] = os.environ["KIMI_MCP_STARTUP_WAIT_MS"]
elif cli == "mimo":
    config = home / ".config/mimocode"
    config.mkdir(parents=True, exist_ok=True)
    (config / "mimocode.jsonc").write_text(
        json.dumps(
            {
                "enabled_providers": ["fixture"],
                "model": "fixture/demo",
                "provider": {
                    "fixture": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Fixture",
                        "options": {"baseURL": url + "/v1", "apiKey": "fake"},
                        "models": {"demo": {"name": "demo"}},
                    }
                },
            }
        )
    )
    env.update(MIMOCODE_DISABLE_AUTOUPDATE="true", MIMOCODE_DISABLE_MODELS_FETCH="true")
elif cli == "codearts":
    assert os.environ["SCENARIO"] == "codeartsdoer"
    # This is an isolated test HOME. Only the disposable test workspace is trusted.
    config = home / ".codeartsdoer"
    (config / "cli-data").mkdir(exist_ok=True, parents=True)
    (config / "cli-data/settings.json").write_text(
        json.dumps({"security": {"trustedFolders": [str(root)]}})
    )
    cache = home / ".cache/codeartsdoer"
    cache.mkdir(exist_ok=True, parents=True)
    model = {
        "id": "demo",
        "name": "demo",
        "modelId": "demo",
        "modelName": "demo",
        "model": "demo",
        "api": {"url": url + "/v1", "npm": "@ai-sdk/openai-compatible"},
        "limit": {"context": 120000, "output": 8192},
        "cost": {"input": 0, "output": 0},
    }
    (config / "codearts_cli.json").write_text(
        json.dumps(
            {
                "enabled_providers": ["huaweicloud-maas"],
                "model": "huaweicloud-maas/demo",
                "provider": {
                    "huaweicloud-maas": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Fixture",
                        "options": {"baseURL": url + "/v1", "apiKey": "test"},
                        "models": {"demo": {"name": "demo"}},
                    }
                },
            }
        )
    )
    for key in (
        "SCENARIO",
        "OPENCODE_MODE",
        "PLUGIN_ENV",
        "OPENCODE_CONFIG_FILE",
        "OPENCODE_DISABLE_MODELS_FETCH",
        "OPENCODE_DISABLE_AUTOUPDATE",
        "OMO_SEND_ANONYMOUS_TELEMETRY",
        "CODEAGENT_USE_MESSAGE_FEEDBACK",
    ):
        env[key] = os.environ[key]
    env.update(
        KERNEL_CONFIG_DIR=str(config),
        KERNEL_DATA_DIR=str(config / "cli-data"),
        KERNEL_STATE_DIR=str(config / "state"),
        OPENCODE_CONFIG=str(config / "codearts_cli.json"),
        CODEARTS_CLI_AK="testaccesskeyfixture",
        CODEARTS_CLI_SK="testsecretkeyfixture",
        HTTP_PROXY="http://127.0.0.1:1",
        HTTPS_PROXY="http://127.0.0.1:1",
        NO_PROXY="127.0.0.1,localhost",
    )
    if "run" in args:
        # CodeArts migrates and clears an unversioned cache on its first launch.
        if not (cache / "version").is_file():
            subprocess.run(
                [loopback.program(cli), "--help"],
                env=loopback.isolated(env),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                check=True,
            )
        (cache / "models-cache.json").write_text(
            json.dumps({"models": [model], "timestamp": int(time.time() * 1000)})
        )
        assert "--manual" in args and "--auto" not in args and "--full-access" not in args
        command = json.loads(os.environ["OPENCODE_CONFIG_CONTENT"])["mcp"]["together"]["command"]
        path = Path(command[0])
        if path.parent.name == "deps":
            command[0] = str(path.parent.parent / loopback.BINARY)
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps(
            {"mcp": {"together": {"type": "local", "command": command}}}
        )
elif cli == "vibe-acp":
    config = home / ".vibe"
    config.mkdir(exist_ok=True)
    env.update(VIBE_HOME=str(config), FIXTURE_KEY="fixture")
    (config / "config.toml").write_text(f"""active_model = "local-demo"
enable_telemetry = false
[[providers]]
name = "fixture"
api_base = "{url}/v1"
api_key_env_var = "FIXTURE_KEY"
api_style = "openai"
backend = "generic"
[[models]]
name = "demo"
provider = "fixture"
alias = "local-demo"
max_context_length = 128000
""")
elif cli == "goose":
    env.update(
        GOOSE_PROVIDER="openai",
        GOOSE_MODEL="gpt-4o-mini",
        GOOSE_MODE="manual",
        GOOSE_DISABLE_KEYRING="1",
        GOOSE_TELEMETRY_ENABLED="false",
        OPENAI_HOST=url,
        OPENAI_API_KEY="fixture",
    )
elif cli == "dsh":
    env.update(DEEPSEEK_BASE_URL=url, DEEPSEEK_API_KEY="fake", DSH_HOME=str(home / ".dsh"))
elif cli == "qwen":
    config = home / ".qwen"
    config.mkdir(exist_ok=True)
    (config / "settings.json").write_text(
        json.dumps(
            {
                "security": {"auth": {"selectedType": "openai"}},
                "tools": {"toolSearch": {"enabled": False}},
                "model": {"name": "demo"},
                "general": {"enableAutoUpdate": False},
                "modelProviders": {
                    "openai": [
                        {
                            "id": "demo",
                            "name": "demo",
                            "baseUrl": url + "/v1",
                            "envKey": "OPENAI_API_KEY",
                        }
                    ]
                },
            }
        )
    )
    env.update(
        OPENAI_API_KEY="fake",
        OPENAI_BASE_URL=url + "/v1",
        OPENAI_MODEL="demo",
        QWEN_CODE_DISABLE_AUTO_UPDATE="true",
    )
elif cli in ("claude", "openclaude", "claude-agent-acp", "claude-code-acp"):
    if cli == "claude-agent-acp" and not shutil.which(cli):
        cli = "claude-code-acp"
    if cli in ("claude-agent-acp", "claude-code-acp") and shutil.which("claude"):
        env["CLAUDE_CODE_EXECUTABLE"] = shutil.which("claude")
    env.update(
        ANTHROPIC_BASE_URL=url,
        ANTHROPIC_API_KEY="sk-ant-test",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        DISABLE_AUTOUPDATER="1",
        ENABLE_TOOL_SEARCH="false",
        CLAUDE_CONFIG_DIR=str(home / ".claude"),
    )
    if "--mcp-config" in args:
        index = args.index("--mcp-config") + 1
        spec = json.loads(args[index])
        bridge = spec["mcpServers"]["together"]
        # Cargo's current_exe() is the test harness.
        path = Path(bridge["command"])
        if path.parent.name == "deps":
            bridge["command"] = str(path.parent.parent / loopback.BINARY)
        args[index] = json.dumps(spec)
else:
    raise ValueError(cli)
if cli in (
    "qwen",
    "copilot",
    "kilo",
    "claude-agent-acp",
    "claude-code-acp",
    "mimo",
    "dsh",
    "kimi",
    "goose",
    "omp",
    "mcode",
    "code-acp",
    "vibe-acp",
    "glm-acp-agent",
    "pi-acp",
    "reasonix",
    "deepagents-acp",
    "ante-acp",
    "crush",
):
    proc = subprocess.Popen([loopback.program(cli), *args], env=loopback.isolated(env), stdin=subprocess.PIPE, text=True)
    for line in sys.stdin:
        msg = json.loads(line)
        for server in msg.get("params", {}).get("mcpServers", []):
            path = Path(server["command"])
            if path.parent.name == "deps":
                server["command"] = str(path.parent.parent / loopback.BINARY)
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()
    proc.stdin.close()
    sys.exit(proc.wait())
sys.exit(subprocess.call([loopback.program(cli), *args], env=loopback.isolated(env)))
