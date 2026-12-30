# Changelog / 更新日志

## Unreleased / 尚未发布

### Fixed

- Fixed a stack overflow that could stop Windows builds while compiling the Slint interface.
- Fixed message previews in chats and activity records. Three-line messages stay visible, and longer previews show three complete lines even when Chinese and English use different fonts.
- Updated workspace preview, message expansion and settings tests to check text dimensions and control positions across platforms and fonts.
- Fixed instruction probe tests that mistook Windows short paths for a different working directory.
- Removed a reverse DNS lookup that could delay startup of the local Rovo test server.
- Switched automatic macOS 15 checks to Intel runners after repeated Apple silicon queue timeouts. Manual runs can still select Apple silicon.

### 修复

- 修复了 Windows 构建时编译 Slint 界面可能导致的栈溢出。
- 修复了会话和工作记录中的消息预览。中英文使用不同字体时，三行消息不再被误折叠，长消息的前三行也能完整显示。
- 工作目录预览、消息展开和设置页测试改为检查实际文字尺寸和控件位置，避免不同平台的字体差异导致误判。
- 修复了指令能力探测测试将 Windows 短路径和完整路径误判为不同工作目录的问题。
- 移除 Rovo 本地测试服务启动时的反向 DNS 查询，避免解析缓慢导致超时。
- 为避免 Apple Silicon 机器排队超时，macOS 15 自动检查改用 Intel 机器。手动运行时仍可选择 Apple Silicon。

## 0.1.0 - 2026-12-30

[Initial public source snapshot / 首次公开源码](https://github.com/hzhappycoder/together/commit/a3b38666ceab334599d2f9a32a1475126cea5248) · [Run from source](README.md#run-from-source) · [从源码运行](README.zh-CN.md#从源码运行)

### Added

- Ask one assistant to coordinate multiple agents. Follow their direct messages, group chats and tool activity alongside your conversation.
- Discover 88 connections across 84 CLI products, including Codex, Claude Code, Gemini CLI and OpenCode. The [capability matrix](ENGINES.md#capability-matrix) shows which connections support collaboration and session resumption.
- Run tasks in separate chats. Review permission requests or stop one task while others continue.
- Search past conversations and team activity. Reopen Together to recover unsent drafts and text attachments saved locally.
- Run the desktop app on Windows, Linux and macOS. Switch between English and Simplified Chinese without restarting.

### 新增

- 通过一位管家协调多名 AI 伙伴，在主对话旁查看伙伴的私聊、群聊和工具操作记录。
- 自动识别 84 个命令行产品的 88 种接入方式，包括 Codex、Claude Code、Gemini CLI 和 OpenCode。可在[引擎能力对照表](ENGINES.md#capability-matrix)查看各接入方式是否支持协作和续聊。
- 在不同对话中并行处理任务。可以查看授权请求或停止某个任务，其他任务继续运行。
- 搜索历史对话和协作记录。重新打开应用时，自动恢复保存在本机的未发送草稿和文本附件。
- 桌面应用可在 Windows、Linux 和 macOS 上运行，支持在简体中文和英文之间即时切换。
