# Together

[English](README.md) · 简体中文 · [引擎能力对照表](ENGINES.md#capability-matrix) · [贡献指南](CONTRIBUTING.md) · [安全策略](SECURITY.md#安全策略) · [MIT](LICENSE)

Together 是一款桌面应用，让你通过一位全局管家与多个 AI 伙伴协作。接入本机的 Codex、Claude Code、Gemini CLI 或 OpenCode 等命令行工具后，你可以把任务交给管家，在右栏查看伙伴的私聊、群聊和公开工作记录，再回到主对话追问。

例如，让管家安排一位伙伴核对代码，另一位检查测试。你可以打开群聊查看双方的分歧，再让管家验证某个具体场景。不同话题可以在各自的对话中同时推进。

![Together 工作台示例，使用虚构数据展示草稿恢复讨论和团队动态](.github/images/workbench-zh.png)

## 从源码运行

Together 面向 Windows、Linux 和 macOS，使用 Rust 1.92 或更新版本及 Slint。真实对话需要安装本机系统可用的[命令行引擎](ENGINES.md)，并在该引擎中完成登录。

| 系统 | 编译与桌面环境 |
| --- | --- |
| Windows | Rust MSVC 工具链、Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载和 Windows SDK |
| Linux | C 编译器和链接器、pkg-config、Fontconfig、X11 或 Wayland、桌面文件选择门户，中文界面需安装中文字体 |
| macOS | Xcode 命令行开发工具 |

Ubuntu 可运行 `sudo apt install build-essential pkg-config libfontconfig1-dev libxkbcommon-x11-0 libwayland-dev libx11-xcb1 xdg-desktop-portal fonts-noto-cjk`，并安装桌面环境对应的门户后端。

Windows 和 Linux 默认使用软件渲染，缺少可用的 OpenGL 驱动时也能打开窗口。需要启用 GPU 渲染且机器支持 OpenGL 时，可设置环境变量 `SLINT_BACKEND=winit-femtovg`。macOS 保留 Slint 默认的渲染方式。

在项目根目录执行以下命令，先查看扫描结果，再启动应用。

```sh
cargo run --locked --example scan
cargo run --locked
```

扫描会检查程序路径及通用别名的来源，不启动引擎。Windows 会查找 `.exe`、`.cmd` 和 `.bat`，包括 npm、pnpm 的用户安装目录。通过 npm 安装的引擎需要 Node.js。未发现程序时，检查启动应用的终端能否在 `PATH` 中找到它，再点击「重新扫描」。同一产品的多种接入方式会合并显示。找到命令后仍需验证登录和模型权限。

## 开始协作

1. 在欢迎页选择管家。只有一个产品时会自动选中。选中后，Together 会尝试启动对应的 CLI 读取模型和思考强度。可按需调整，也可直接点击「开始使用」沿用默认值。需要管家主动联系伙伴时，请先查看[引擎能力对照表](ENGINES.md#capability-matrix)中的「协作」列。例如，原生 Pi 支持协作，Pi (ACP) 只能聊天。
2. 在「Agent 管理」创建或复制成员。分别填写公开的自我介绍和供该成员自己使用的工作指令。工作空间留空时会自动创建独立目录，需要共享代码时可以指定同一个项目目录。
3. 向管家描述任务。Enter 发送，Shift + Enter 换行。「＋」可添加单个不超过 256 KiB 的 UTF-8 文本附件。发送前可预览或移除，发送时管家会收到全文。
4. 在右栏查看团队的工作。
   - **进展**默认打开。先看成员的公开说明和交流。工具操作合并计数，展开后可逐条查看结果、命令和输出。要排查失败的步骤，打开右上角的筛选，选择「仅看失败操作」，还可以限定成员。
   - **会话**列出本任务的私聊和群聊。点进对话可查看原文，返回时保留阅读位置。
   - **成员**列出参与者。点成员查看个人记录和本轮运行信息。

   看到「待确认」时，在对应主对话点「查看请求」，核对操作和目录后选择「允许一次」或「拒绝」。选择「稍后处理」会保留请求，其他任务可以继续。
5. 「停止当前任务」覆盖当前对话的全体成员及排队消息，保留历史和已有文件。之后可在原对话继续。停止任务不会撤销已发生的操作。
6. 点击「搜索」或按 **⌘ K**（其他平台为 **Ctrl + K**），查找对话标题和你与管家的消息。按 ↑ ↓ 选择结果，按 Enter 打开，按 Esc 关闭搜索。右栏的「查找协作记录」可查当前任务的私聊、群聊和工作记录。
7. 从左栏的「最近对话」回到之前的话题。右键点击对话，或聚焦后按 **Shift + F10**，可以置顶、取消置顶、重命名或删除。确认删除会清除 Together 中这段对话、未发送的草稿及协作记录，工作区文件会保留。

管家开始收尾后，伙伴可以完成手头操作并反馈遗留问题。管家核对后，通常会一次发出完整答复。紧急提醒、需要你确认的问题和你要求的阶段进展可以提前发送。

管家连续回复时，两条消息之间会显示分隔线和发送时间。上翻阅读时，主对话下方会显示新消息条数，点击可跳到第一条未读回复。

停止后，点击「放回输入框」可把已跳过的补充追加到草稿。全员空闲且管家尚未回复时，「询问进展」只填写追问，是否发送由你决定。关闭窗口前如有任务在进行，Together 会先请你确认。未发送的正文和附件会以明文保存在本机，重启后恢复，不自动发送。

在「Agent 管理」中可以停用空闲的普通伙伴，之后随时恢复。历史和文件保留，停用期间不接收新请求或群聊消息。

Agent 收到私聊时会看到双方的名字和公开介绍。群聊还会附上群名和完整成员名单，尚未发言的成员也有名片。其他伙伴可按需查找。请勿在公开介绍中填写敏感信息。

首次启动时，Together 按系统首选语言顺序使用简体中文或英文。没有匹配项时使用英文。可在欢迎页右上角或「设置 → 语言」选择「跟随系统」「中文」或「English」。切换立即生效，重启后保留选择。历史消息和模型标识保持原样。

## 数据与权限

对话、配置和公开工作详情以本地明文保存。Windows 默认使用 `%LOCALAPPDATA%\Together-Rust`，macOS 使用 `~/Library/Application Support/Together-Rust`。Linux 使用 `$XDG_DATA_HOME/together-rust`，未设置时使用 `~/.local/share/together-rust`。后者已有配置时会沿用原目录。共享目录里的改动会互相可见。引擎可能使用远程模型、产生费用或按已有权限执行外部操作。

看到「尚未保存」时，请保持应用打开，恢复数据目录的写入权限或可用空间，再点「重新保存」。这会保存最新对话或设置，不会重发消息或授权。新消息未能保存时，草稿会留在输入框中。带着未保存的更改退出可能丢失这些内容。

要更改保存位置，等所有 Agent 结束工作，打开「设置 → 数据目录 → 更改…」，选择用于新建 `Together` 文件夹的位置。确认后应用会复制设置、对话、工作记录和自动创建的工作空间，校验通过后立即切换。外部项目保持原位。原数据会保留，请保留初始目录中的 `data-location.json`，应用需用它找到新位置。若新位置不可用，请接回磁盘或恢复目录后再打开应用。

设置 `TOGETHER_HOME` 可单独指定启动时查找配置的位置。引擎仍使用本机账号、配置和工具权限。要体验首次启动，可在新的 Windows PowerShell 会话执行以下命令。

```powershell
$env:TOGETHER_HOME = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
cargo run --locked
```

macOS 和 Linux 可在终端执行以下命令。

```sh
TOGETHER_HOME="$(mktemp -d)" cargo run --locked
```

## 参与开发

[贡献指南](CONTRIBUTING.md)介绍了源码结构和测试方法。默认测试需要 Python 3，无需登录引擎。图标来源与相关许可见[第三方素材说明](THIRD_PARTY_NOTICES.md)。

## 许可证

Together 的原创代码采用 [MIT 许可证](LICENSE)。依赖库和[第三方图标](THIRD_PARTY_NOTICES.md)各自适用原有条款。

<a href="https://slint.dev/"><img src=".github/images/made-with-slint.png" width="144" alt="Made with Slint"></a>
