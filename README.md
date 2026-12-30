# Together

English · [简体中文](README.zh-CN.md) · [Engine capabilities](ENGINES.md#capability-matrix) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [MIT](LICENSE)

Together is a desktop app that lets you work with several AI agents through one assistant. Connect local CLI tools such as Codex, Claude Code, Gemini CLI or OpenCode. Give the assistant a task, follow the team's conversations in the side panel and send follow-ups in the same chat.

For example, ask the assistant to have one teammate check the implementation and another check the tests. Open their group chat to see where they disagree, then ask the assistant to verify a specific case. You can keep another task running in a separate conversation.

![Together showing a draft recovery discussion and the team's activity, using fictional data](.github/images/workbench.png)

## Run from source

Together targets Windows, Linux and macOS with Rust 1.92 or newer and Slint. For live conversations, install and sign in to a [supported CLI](ENGINES.md) available on your operating system.

| System | Build and desktop prerequisites |
| --- | --- |
| Windows | Rust MSVC toolchain, Visual Studio Build Tools with Desktop development with C++ and a Windows SDK |
| Linux | C compiler and linker, pkg-config, Fontconfig, X11 or Wayland, a desktop file portal and a Chinese font for Simplified Chinese |
| macOS | Xcode Command Line Tools |

On Ubuntu, install the build and desktop libraries with `sudo apt install build-essential pkg-config libfontconfig1-dev libxkbcommon-x11-0 libwayland-dev libx11-xcb1 xdg-desktop-portal fonts-noto-cjk`. Use a portal backend for your desktop.

Windows and Linux use software rendering by default so the window can open without a working OpenGL driver. To opt into GPU rendering on a machine with OpenGL, set `SLINT_BACKEND=winit-femtovg`. macOS keeps Slint's default renderer.

From the repository root, run the following commands to check discovery and start Together.

```sh
cargo run --locked --example scan
cargo run --locked
```

The scan checks launcher paths and the origin of ambiguous aliases without starting any engines. On Windows it checks `.exe`, `.cmd` and `.bat` launchers, including the npm and pnpm user directories. Install Node.js for npm-based engines. If your CLI is missing, check that it's on the launching shell's `PATH` and select **Rescan**. Together groups multiple connections for the same product. Discovery alone cannot verify credentials or model access.

## Start a task

1. Choose your assistant. A single product is selected automatically. Together can then launch its CLI to load models and reasoning options. Adjust them or select **Get started** to keep the defaults. For an assistant that can contact teammates, check the [Team column](ENGINES.md#capability-matrix). For example, native Pi has collaboration tools while Pi (ACP) is chat only.
2. Open **Agents** to create or duplicate a teammate. Write a public introduction and separate instructions for its own work. Leave the workspace blank for a separate directory, or deliberately point teammates at a shared project.
3. Send a request to your assistant. **Enter** sends, **Shift + Enter** adds a line, and **+** attaches UTF-8 text files up to 256 KiB each. Preview or remove them before sending. The assistant receives their full text.
4. Follow the team's work in the right panel.
   - **Progress** opens by default. Read updates and messages, expand an action count to see individual steps, then select a step to inspect commands, diffs or output. To troubleshoot, choose **Failed actions** in the filter menu. You can narrow the results to specific members.
   - **Chats** lists direct and group conversations for this task. Open a conversation to read the original messages, then go back to your previous position.
   - **Members** lists everyone involved. Select a member to see their activity and run details.

   Use **Review** in the main chat to check a pending operation and its directory before choosing **Allow once** or **Deny**. Choose **Later** to keep the request pending while other tasks continue.
5. **Stop task** stops the agents and queued messages for that conversation. You can continue in the same chat. Files and history remain, and completed actions are not undone.
6. Choose **Search** or press **⌘ K** on macOS or **Ctrl + K** elsewhere. Search chat titles and messages between you and your assistant. Use ↑ and ↓ to select a result, Enter to open it and Esc to close search. **Find records** in the right panel searches team messages and activity in the current chat.
7. Return to a thread under **Recent chats**. Right-click a chat or focus it and press **Shift + F10** to pin, unpin, rename or delete it. Confirming deletion removes the chat, its draft and its collaboration history from Together. Workspace files stay in place.

When the assistant wraps up a request, teammates can finish their current work and report any remaining issues. The assistant reviews those reports and normally sends one final reply. Urgent warnings, questions and progress updates you requested can arrive earlier.

A timestamp separates consecutive replies. If you scroll up, the new message count appears below the conversation. Click it to jump to the first unread reply.

After a stop, **Add to draft** restores skipped input without sending it. If nobody is working and the assistant hasn’t replied, **Ask for update** prepares a follow-up. Closing the window while tasks are active asks before stopping them. Unsent drafts and attachments are saved locally in plain text and restored without sending.

You can disable an idle teammate in **Agents** and enable it later. Its history and files stay in place. Disabled teammates receive no new requests or group messages.

Agents receive names and public introductions with direct messages. Group messages also include the group name and the full roster, even for members who have yet to speak. Agents can look up other teammates as needed. Keep sensitive information out of public introductions.

Together follows the system language on first launch and falls back to English. Switch between English, Simplified Chinese and the system default on the welcome screen or under **Settings → Language**. The choice persists across restarts. Saved messages and model identifiers stay unchanged.

## Data and permissions

Together stores settings, conversations and activity details locally in plain text. Windows uses `%LOCALAPPDATA%\Together-Rust`, macOS uses `~/Library/Application Support/Together-Rust`, and Linux uses `$XDG_DATA_HOME/together-rust` or `~/.local/share/together-rust`. Linux keeps using the latter if it already contains a profile. Agents sharing a workspace can see one another's file changes. Engines may contact remote services, incur charges or run tools with your existing permissions.

If **Not saved** appears, keep the app open, restore access to the data folder and choose **Retry saving**. This saves the latest chat or settings without sending another message or repeating an approval. If a new message cannot be saved, its draft stays in the editor. Quitting with unsaved changes can lose them.

To change the location, wait for all agents to finish, then choose **Settings → Data folder → Change…**. Pick a location for a new `Together` folder. After confirmation, Together copies your settings, chats, activity logs and managed workspaces, verifies them and switches immediately. External projects stay in place. The original data is kept. Keep `data-location.json` in the initial folder so Together can find the new location. If that location becomes unavailable, reconnect the drive or restore the folder before opening Together.

Set `TOGETHER_HOME` to use a separate profile. CLI accounts, configuration and tool permissions still apply. In a new Windows PowerShell session, run

```powershell
$env:TOGETHER_HOME = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
cargo run --locked
```

On macOS and Linux, run

```sh
TOGETHER_HOME="$(mktemp -d)" cargo run --locked
```

## Development

The [contributor guide](CONTRIBUTING.md) maps the source tree and explains how to run the Python-backed tests without engine credentials. See [third-party notices](THIRD_PARTY_NOTICES.md) for artwork sources and licenses.

## License

Together’s original code is available under the [MIT License](LICENSE). Dependencies and [third-party artwork](THIRD_PARTY_NOTICES.md) retain their own terms.

<a href="https://slint.dev/"><img src=".github/images/made-with-slint.png" width="144" alt="Made with Slint"></a>
