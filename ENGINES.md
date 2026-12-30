# Engine connections

Together looks for installed executables. To see the products, protocols and paths it finds on your machine, run `cargo run --locked --example scan`. This scan does not launch engines. A match alone cannot confirm login, model access, tool support or compatibility with a particular CLI version.

[Capability matrix / 引擎能力对照表](#capability-matrix) · [Commands / 启动命令](#discovery-catalog)

## Choosing an assistant

- Choose a connection with collaboration tools if the assistant needs to contact other agents. **Chat only** agents can answer a direct message but cannot initiate collaboration. **Single turn** connections also lack session resumption.
- Codex, Claude Code, Pi and Amp each appear as one product. Automatic selection tries the native connection first. For example, native Pi can register collaboration tools while Pi ACP is limited to chat.
- To troubleshoot a failed connection, check the executable path and sign in through the CLI. Rescan in Settings, then check the connection in the agent editor. A fixed executable or an explicit model or effort pins the selection. Existing sessions keep their original connection.

## Capability matrix

**Choosing an assistant** · For delegation, try native Codex, Claude Code or Pi, or an ACP connection such as Gemini CLI or OpenCode that loads Together's tools. Pi (ACP) is chat only. Warp Oz can delegate, but each task starts fresh. Find the matching executable in the [command catalog](#discovery-catalog).

**选择管家** · 要让管家主动联系伙伴，可选原生 Codex、Claude Code 或 Pi，也可选能加载 Together 协作工具的 Gemini CLI、OpenCode 等 ACP 接入。Pi (ACP) 只能聊天。Warp Oz 能协作，每次任务会开启新会话。具体命令见[接入清单](#discovery-catalog)。

The table describes what Together implements for each connection. **✓** means the adapter supports the feature, **—** means it does not expose it, and **ACP** depends on what the installed CLI advertises or requests. Discovery alone does not verify a connection. Model availability and tool use also depend on login, configuration and workspace trust.

表中列的是 Together 各接入方式实现的能力。**✓** 表示已实现，**—** 表示未提供，**ACP** 表示取决于本机 CLI 声明的能力或发出的请求。扫描找到命令后仍需验证接入。可用模型和工具还取决于账号、配置和工作空间信任设置。

- **Team / 协作** · Native Codex uses dynamic tools, Pi uses an extension and MCP requires the CLI to load Together's local server. Without tools, an assistant can answer you and a teammate can reply to a direct message. Neither can initiate chats or post to groups.
  原生 Codex 使用动态工具，Pi 使用扩展，MCP 需要 CLI 加载 Together 的本地服务。没有协作工具时，管家可回答用户，伙伴可回复私聊，双方均不能主动发起对话或在群里发言。
- **Resume / 续聊** · Reuses the engine session across turns. ACP needs session load or resume support. Together keeps its own local history even for single-turn connections.
  续聊指复用引擎会话。ACP 需要支持加载或恢复会话。单轮接入也会保留 Together 本地聊天记录。
- **Models and effort / 模型与思考强度** · ✓ means Together can request a model list or offer effort levels for supported models. **ID** means you can enter a model ID in the agent editor or keep the CLI default. Deep Agents takes the selected model at launch. Amp applies model selection when starting a thread.
  ✓ 表示可请求模型列表或为支持的模型提供思考强度选项。**ID** 表示可在成员编辑器手填模型标识或沿用 CLI 默认值。Deep Agents 启动时传入模型，Amp 在新建会话时指定模型。
- **Approval / 授权** · **Action** covers supported command, file or tool requests. **ACP** needs an eligible one-time permission request. **Task** lets Warp Oz run commands and change files for that whole task without further prompts. Engines may already have permissions. A dash does not imply read-only access.
  **Action** 表示可逐次确认支持的命令、文件或工具请求。**ACP** 需要引擎发出符合条件的单次授权请求。**Task** 表示授权覆盖整个 Warp Oz 任务，之后可能直接执行命令或修改文件。引擎可能已有权限，授权列的横线不代表只读。

| Connection / 接入 | Team / 协作 | Resume / 续聊 | Models / 模型 | Effort / 思考强度 | Approval / 授权 |
| --- | --- | --- | --- | --- | --- |
| a13n Harness UI | MCP | ACP | ACP | ACP | ACP |
| Aider | — | — | ID | — | — |
| Amp (ACP) | MCP | ACP | ACP | ACP | ACP |
| Amp | MCP | ✓ | ID | — | — |
| Ante | — | — | ACP | ACP | ACP |
| Antigravity | MCP | ACP | ACP | ACP | ACP |
| Augment Code | MCP | ACP | ACP | ACP | ACP |
| Autohand Code | MCP | ACP | ACP | ACP | ACP |
| Baidu Comate Zulu | — | ✓ | ID | — | — |
| BLACKBOX AI | MCP | ACP | ACP | ACP | ACP |
| Claude Agent SDK (ACP) | MCP | ACP | ACP | ACP | ACP |
| Claude Code | MCP | ✓ | ✓ | ✓ | Action |
| Cline | MCP | ACP | ACP | ACP | ACP |
| CodeBuddy | MCP | ACP | ACP | ACP | ACP |
| Codex (ACP) | MCP | ACP | ACP | ACP | ACP |
| Codex | Native | ✓ | ✓ | ✓ | Action |
| Command Code | MCP | ACP | ACP | ACP | ACP |
| Continue | — | — | ID | — | — |
| Corust (ACP) | MCP | ACP | ACP | ACP | ACP |
| Crow CLI | MCP | ACP | ACP | ACP | ACP |
| Crush | MCP | ACP | ACP | ACP | ACP |
| CUGA | MCP | ACP | ACP | ACP | ACP |
| Cursor Agent | MCP | ACP | ACP | ACP | ACP |
| Deep Agents (ACP) | — | — | ACP | — | ACP |
| DeepSeek Harness | MCP | ACP | ACP | ACP | ACP |
| Devin | MCP | ACP | ACP | ACP | ACP |
| DimCode | MCP | ACP | ACP | ACP | ACP |
| Dirac | MCP | ACP | ACP | ACP | ACP |
| Empryo | MCP | ACP | ACP | ACP | ACP |
| Factory Droid | MCP | ACP | ACP | ACP | ACP |
| Fast Agent (ACP) | MCP | ACP | ACP | ACP | ACP |
| Gemini CLI | MCP | ACP | ACP | ACP | ACP |
| GitHub Copilot CLI | MCP | ACP | ACP | ACP | ACP |
| GitLab Duo | MCP | ACP | ACP | ACP | ACP |
| GLM (ACP) | MCP | ACP | ACP | ACP | ACP |
| Goose | MCP | ACP | ACP | ACP | ACP |
| Grok Build | MCP | ACP | ACP | ACP | ACP |
| Harn | MCP | ACP | ACP | ACP | ACP |
| Hermes Agent | MCP | ACP | ACP | ACP | ACP |
| Huawei CodeArts | MCP | ✓ | ID | — | — |
| IBM Bob | MCP | ACP | ACP | ACP | ACP |
| iFlow CLI | MCP | ACP | ACP | ACP | ACP |
| Imagera Code | MCP | ACP | ACP | ACP | ACP |
| Inferpal | MCP | ACP | ACP | ACP | ACP |
| JCode | MCP | ACP | ACP | ACP | ACP |
| JetBrains Junie | MCP | ACP | ACP | ACP | ACP |
| Kilo Code | MCP | ACP | ACP | ACP | ACP |
| Kimchi | MCP | ACP | ACP | ACP | ACP |
| Kimi Code | MCP | ACP | ACP | ACP | ACP |
| Kiro CLI | MCP | ACP | ACP | ACP | ACP |
| Mercury CLI | MCP | ACP | ACP | ACP | ACP |
| MiMo Code | MCP | ACP | ACP | ACP | ACP |
| MiniMax Code | MCP | ACP | ACP | ACP | ACP |
| Minion Code | MCP | ACP | ACP | ACP | ACP |
| Mistral Vibe | MCP | ACP | ACP | ACP | ACP |
| Muse Code | MCP | ACP | ACP | ACP | ACP |
| Neovate Code | MCP | ACP | ACP | ACP | ACP |
| Nodecode | MCP | ACP | ACP | ACP | ACP |
| Nova | MCP | ACP | ACP | ACP | ACP |
| Octomind | MCP | ACP | ACP | ACP | ACP |
| Oh My Pi | MCP | ACP | ACP | ACP | ACP |
| OpenClaude | MCP | ✓ | ✓ | ✓ | Action |
| OpenClaw | — | ACP | ACP | ACP | ACP |
| OpenCode | MCP | ACP | ACP | ACP | ACP |
| OpenHands | MCP | ACP | ACP | ACP | ACP |
| Pi (ACP) | — | ACP | ACP | ACP | ACP |
| Pi | Extension | ✓ | ✓ | ✓ | Action |
| Piⁿ | MCP | ACP | ACP | ACP | ACP |
| Plurnk | MCP | ACP | ACP | ACP | ACP |
| Poolside | MCP | ACP | ACP | ACP | ACP |
| Prime Agent | MCP | ACP | ACP | ACP | ACP |
| Qoder CLI CN | MCP | ACP | ACP | ACP | ACP |
| Qoder CLI | MCP | ACP | ACP | ACP | ACP |
| Qwen Code | MCP | ACP | ACP | ACP | ACP |
| Raven | MCP | ACP | ACP | ACP | ACP |
| Raxol | MCP | ACP | ACP | ACP | ACP |
| Reasonix | MCP | ACP | ACP | ACP | ACP |
| Rovo Dev (ACLI) | — | ✓ | ✓ | — | — |
| siGit Code | MCP | ACP | ACP | ACP | ACP |
| Snowflake Cortex Code | MCP | ACP | ACP | ACP | ACP |
| Stakpak | MCP | ACP | ACP | ACP | ACP |
| TRAE CLI | MCP | ACP | ACP | ACP | ACP |
| VT Code | MCP | ACP | ACP | ACP | ACP |
| Warp Oz | MCP | — | ID | — | Task |
| WrongStack | MCP | ACP | ACP | ACP | ACP |
| ZCode (ACP) | MCP | ACP | ACP | ACP | ACP |
| ZenCODE | MCP | ACP | ACP | ACP | ACP |
| zycode | MCP | ACP | ACP | ACP | ACP |

**Verification / 验证范围** · The [registry test](tests/domain/routes.rs) checks catalog coverage. [Protocol fixtures](tests/fixtures/) exercise adapter behavior. [Optional CLI tests](CONTRIBUTING.md#optional-cli-checks) can use installed programs with local model responses. These checks do not establish compatibility with every CLI version or live provider.

[注册表测试](tests/domain/routes.rs)核对清单覆盖范围，[协议测试替身](tests/fixtures/)检查适配逻辑。部分[可选测试](CONTRIBUTING.md#optional-cli-checks)会启动本机 CLI 并使用本地模拟模型。具体 CLI 版本和在线模型仍需实际验证。

## Work instructions

Together sends the agent’s name, work instructions and collaboration rules through one channel per turn. Public introductions appear in teammate discovery, incoming messages and chat history. The chat title, roster and cards travel with the messages and never become work instructions. Open **Work instructions** in the agent’s activity log to see the channel and available evidence when it first runs or the channel changes.

1. Each ACP connection reads the current [session capabilities](https://agentclientprotocol.com/protocol/v1/session-setup#system-prompt). An advertised `systemPrompt` object, including `{}`, enables `append` during creation, load or resume. An existing session can already have a bound agent.
2. When ACP does not advertise that capability or explicitly rejects it, Together checks the selected engine’s own mechanism. Native connections go straight to their own check. OpenCode can read back [additional instructions](https://opencode.ai/docs/instructions/) and fetch a test source from a temporary loopback server. Codex declares developer instructions in its local schema. Pi and Oh My Pi can count a test marker in the system prompt. Other file options are checked with valid and missing files. Goose confirms the append request in the actual session.
3. A positive check can enable a new build. An explicit rejection rules out the option even on a familiar version. Inconclusive checks keep the applicable compatibility rules. For example, OpenCode 2.x from 2.3.2 can use a private file if its identity matches and the configuration can be safely merged. Kimi requires a successful file check. Version 2.11.0 accepted a missing file and dropped the instructions. Earlier sessions marked as bound by version alone keep their history and use the normal fallback. If no separate channel is available, Together prefixes the message.

The launcher scan still checks paths only. On first use, the checks run in a temporary home and workspace with synthetic data, without sending a user turn or connecting collaboration tools. A check has an eight-second budget and can be stopped. Together caches the result in memory and checks for executable, package or reported version changes. It reads ACP capabilities on every connection. This setup isolates configuration but does not sandbox third-party binaries.

The actual OpenCode worker adds a file to its own `OPENCODE_CONFIG_CONTENT`, preserving existing instructions and project rules. Some engines restore their original prompt with the session. Changing work instructions starts a new session on the next turn. Together never retries a submitted task to change the channel.

See the [selection rules](src/engine/instructions.rs), [detection tests](tests/process/instructions/detection.rs) and [optional real CLI checks](CONTRIBUTING.md#optional-cli-checks). The checks measure what the program accepts or reads. Whether the model follows the instructions is a separate question.

## Discovery catalog

For standalone downloads, Together checks the OS and processor suffix before accepting a launcher. See [GitLab Duo's binary variants](https://gitlab.com/gitlab-org/editor-extensions/gitlab-lsp/-/blob/main/packages/cli/app/docs/system-requirements.md) and Poolside's [Unix installer](https://downloads.poolside.ai/pool/install.sh) and [Windows installer](https://downloads.poolside.ai/pool/install.ps1). On Windows, discovery also checks the [Duo installation folder](https://gitlab.com/gitlab-org/editor-extensions/gitlab-lsp/-/blob/main/packages/cli/app/scripts/install_duo_cli.ps1) and Poolside's user installation under `%LOCALAPPDATA%\Programs`.

Check that the CLI supports your operating system. On Linux and macOS the launcher needs execute permission. On Windows Together looks for `.exe`, `.cmd` and `.bat` in each directory. For standard npm launchers it runs the corresponding script with Node.js to preserve quotes in JSON arguments.

Each row lists one connection. The last column shows executable names and fixed arguments from the [engine registry](src/domain/engine.rs). Adapters can supply additional arguments at runtime. Generic aliases such as `agent` require extra [discovery checks](src/engine/discovery.rs).

| Connection | Protocol | Executable and fixed arguments |
| --- | --- | --- |
| a13n Harness UI | ACP | `a13n-harness-ui acp` |
| Aider | CLI | `aider` |
| Amp (ACP) | ACP | `amp-acp` |
| Amp | Stream JSON | `amp` |
| Ante | ACP | `ante-acp`, `ante acp` |
| Antigravity | ACP | `agy acp --process-per-session`, `antigravity acp --process-per-session` |
| Augment Code | ACP | `auggie --acp` |
| Autohand Code | ACP | `autohand --acp`, `autohand-code --acp` |
| Baidu Comate Zulu | JSON | `zulu` |
| BLACKBOX AI | ACP | `blackbox --experimental-acp` |
| Claude Agent SDK (ACP) | ACP | `claude-agent-acp`, `claude-code-acp` |
| Claude Code | Stream JSON | `claude` |
| Cline | ACP | `cline --acp` |
| CodeBuddy | ACP | `codebuddy --acp`, `codebuddy-code --acp`, `cbc --acp` |
| Codex (ACP) | ACP | `codex-acp` |
| Codex | App Server | `codex app-server` |
| Command Code | ACP | `command-code acp`, `commandcode acp`, `cmdc acp`, `cmd acp` |
| Continue | CLI | `cn` |
| Corust (ACP) | ACP | `corust-agent-acp` |
| Crow CLI | ACP | `crow-cli acp` |
| Crush | ACP | `crush acp` |
| CUGA | ACP | `cuga-acp` |
| Cursor Agent | ACP | `cursor-agent acp`, `agent acp` |
| Deep Agents (ACP) | ACP | `deepagents-acp` |
| DeepSeek Harness | ACP | `dsh --profile acp` |
| Devin | ACP | `devin acp` |
| DimCode | ACP | `dimcode acp` |
| Dirac | ACP | `dirac --acp` |
| Empryo | ACP | `empryo acp` |
| Factory Droid | ACP | `droid exec --output-format acp-daemon` |
| Fast Agent (ACP) | ACP | `fast-agent-acp -x` |
| Gemini CLI | ACP | `gemini --acp` |
| GitHub Copilot CLI | ACP | `copilot --acp --stdio` |
| GitLab Duo | ACP | `duo acp`, `duo-darwin-arm64 acp`, `duo-darwin-x64-baseline acp`, `duo-darwin-x64 acp`, `duo-linux-arm64 acp`, `duo-linux-x64 acp`, `duo-linux-x64-modern acp`, `duo-windows-arm64 acp`, `duo-windows-x64-baseline acp`, `duo-windows-x64-modern acp` |
| GLM (ACP) | ACP | `glm-acp-agent` |
| Goose | ACP | `goose acp` |
| Grok Build | ACP | `grok agent stdio` |
| Harn | ACP | `harn serve acp` |
| Hermes Agent | ACP | `hermes acp` |
| Huawei CodeArts | Stream JSON | `codearts` |
| IBM Bob | ACP | `bob acp` |
| iFlow CLI | ACP | `iflow --experimental-acp` |
| Imagera Code | ACP | `imagera-code acp` |
| Inferpal | ACP | `Inferpal.Host --acp` |
| JCode | ACP | `jcode acp` |
| JetBrains Junie | ACP | `junie --acp=true` |
| Kilo Code | ACP | `kilo acp`, `kilocode acp` |
| Kimchi | ACP | `kimchi --mode acp` |
| Kimi Code | ACP | `kimi acp` |
| Kiro CLI | ACP | `kiro-cli acp` |
| Mercury CLI | ACP | `mercury acp` |
| MiMo Code | ACP | `mimo acp` |
| MiniMax Code | ACP | `mcode acp`, `code-acp acp` |
| Minion Code | ACP | `minion-code acp` |
| Mistral Vibe | ACP | `vibe-acp` |
| Muse Code | ACP | `muse acp` |
| Neovate Code | ACP | `neovate acp` |
| Nodecode | ACP | `nodecode acp` |
| Nova | ACP | `nova acp` |
| Octomind | ACP | `octomind acp` |
| Oh My Pi | ACP | `omp acp` |
| OpenClaude | Stream JSON | `openclaude` |
| OpenClaw | ACP | `openclaw acp` |
| OpenCode | ACP | `opencode acp`, `opencode2 acp` |
| OpenHands | ACP | `openhands acp` |
| Pi (ACP) | ACP | `pi-acp` |
| Pi | RPC | `pi --mode rpc` |
| Piⁿ | ACP | `pi-n-acp` |
| Plurnk | ACP | `plurnk acp` |
| Poolside | ACP | `pool acp`, `pool-darwin-arm64 acp`, `pool-darwin-amd64 acp`, `pool-darwin-x64 acp`, `pool-linux-arm64 acp`, `pool-linux-amd64 acp`, `pool-windows-arm64 acp`, `pool-windows-amd64 acp` |
| Prime Agent | ACP | `prime-agent --mode acp` |
| Qoder CLI CN | ACP | `qoderclicn --acp`, `qodercn --acp` |
| Qoder CLI | ACP | `qodercli --acp`, `qoder --acp` |
| Qwen Code | ACP | `qwen --acp` |
| Raven | ACP | `raven acp` |
| Raxol | ACP | `raxol acp` |
| Reasonix | ACP | `reasonix acp` |
| Rovo Dev (ACLI) | HTTP | `acli rovodev serve` |
| siGit Code | ACP | `sigit --acp` |
| Snowflake Cortex Code | ACP | `cortex acp serve` |
| Stakpak | ACP | `stakpak acp` |
| TRAE CLI | ACP | `traecli acp serve`, `traex acp serve` |
| VT Code | ACP | `vtcode acp` |
| Warp Oz | Stream JSON | `oz` |
| WrongStack | ACP | `wstack acp` |
| ZCode (ACP) | ACP | `zcode-acp` |
| ZenCODE | ACP | `zen --acp` |
| zycode | ACP | `pi-agent-cli-lc` |
