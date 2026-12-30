# Contributing to Together

For security concerns, follow the [private reporting instructions](SECURITY.md) before posting any details.

Start with the [English](README.md) or [Simplified Chinese](README.zh-CN.md) setup guide. For a bug, include the smallest reproduction you can share. For a new engine, mention the CLI version, executable, protocol and which operations you tested. Discuss changes to session persistence, permissions or the collaboration protocol before making a large change.

## Local checks

Follow the [Windows, Linux or macOS prerequisites](README.md#run-from-source). Install Rust 1.92 or newer, rustfmt, Clippy and Python 3 available as `python3` on Unix or `python.exe` on Windows. Run from the repository root. The default suite uses temporary profiles and protocol fixtures and needs no API keys.

```sh
cargo fmt --all -- --check
cargo build --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Keep `Cargo.lock` committed. If you change dependencies, review the lockfile diff and rerun the checks. Keep the executable bits and LF line endings on [Python fixtures](tests/fixtures/). The [desktop CI matrix](.github/workflows/ci.yml) also runs `cargo run --locked --example native_smoke`. It opens a temporary window and compares two snapshots. Linux CI uses Xvfb. For local display testing, use an actual desktop session. Verify Chinese and English, saving and reopening a workspace with spaces and non-ASCII characters, a multi-agent turn, and stopping one conversation while another finishes.

The desktop matrix also runs the generated Pi extension with Node.js 22 against a local test session. This checks Node's actual Unix socket or Windows named pipe client without installing Pi, signing in or contacting a provider. To repeat it locally, put Node.js on `PATH` and run the following test.

```sh
cargo test --locked --test process -- --ignored --exact adapters::pi_extension_uses_the_platform_endpoint_from_node
```

On Windows, also check the npm launcher. This test installs a temporary local shim in a path containing Chinese characters, spaces and an ampersand. Node.js receives the MCP configuration as one JSON argument and queries the test session over its named pipe. No npm download or Amp account is needed.

```powershell
cargo test --locked --test process -- --ignored --exact adapters::npm_launcher_preserves_mcp_json_and_the_local_pipe
```

## Where to change behavior

| Area | Start here | Check |
| --- | --- | --- |
| Agent identity, collaboration, task state and history | [Domain](src/domain/) | `cargo test --locked --test domain` |
| Scheduling, cancellation, worker events and approvals | [Runtime](src/runtime/) | `cargo test --locked --test process` |
| Local IPC, process trees and CLI launchers | [Bridge](src/engine/bridge.rs), [platform helpers](src/platform.rs) | `cargo test --locked --lib`, [platform tests](tests/process/platform.rs) and the Node.js check above |
| Discovery, routing and CLI protocols | [Engine registry](src/domain/engine.rs), [adapters](src/engine/adapters/) | [Connection catalog](ENGINES.md), [protocol tests](tests/process/) |
| Profiles and saved tasks | [Store](src/store.rs), [profile handling](src/store/profile.rs) | [Persistence tests](tests/domain/persistence.rs) |
| Desktop events and layout | [Controller](src/desktop/controller.rs), [window](ui/app.slint), [shared state](ui/state.slint) | `cargo test --locked --bin together visual_tests` |

Keep Rust modules in `foo.rs` with child files under `foo/`. Use English for code comments. Use PascalCase for Slint components and kebab-case for properties and filenames. Keep shared controls in [components](ui/components/), screens in [pages](ui/pages/) and chat panels in [workbench](ui/workbench/).

When adding an engine, update the registry, [capability matrix](ENGINES.md#capability-matrix) and [command catalog](ENGINES.md#discovery-catalog) together. Check the adapter’s session, model, effort and approval behavior. Mark capabilities that depend on the installed CLI. Test discovery without launching the CLI, then use fixtures to check session reuse, cancellation, failure and permission handling where applicable. Record the source and any required notices for new [artwork](THIRD_PARTY_NOTICES.md).

## Languages and UI

Use English source messages with Slint `@tr(...)` and Rust `tr!(...)`. Update the [Simplified Chinese catalog](lang/zh/LC_MESSAGES/together.po) in the same change. Translate complete messages with placeholders, including accessibility labels, errors and generated instructions. Preserve protocol values, saved content and raw engine replies. Use `together::i18n::spawn` for language-aware background work.

Add [visual checks](src/desktop/visual_tests/) for changed flows. Inspect the generated PNGs under `target/`. For manual checks, start with a temporary profile, switch languages, then quit and launch again using the same directory to verify persistence.

```sh
profile="$(mktemp -d)"
TOGETHER_HOME="$profile" cargo run --locked
TOGETHER_HOME="$profile" cargo run --locked
```

## Optional CLI checks

`cargo run --locked --example scan` checks local paths without starting an engine. The following commands list optional tests and run one specific test with an installed Codex CLI and a loopback model fixture.

```sh
cargo test --locked --test process -- --ignored --list
cargo test --locked --test process -- --ignored --exact native::real_codex_local_provider
```

To check a file option without submitting a model request, point the [isolated test](tests/process/instructions/detection.rs) at an installed `mcode`, `code-acp`, `omp`, `pi`, `claude` or `openclaude` executable. Only the capability check runs the selected program. The turn goes to a local protocol double. To inspect a model request, use the matching loopback test instead.

```sh
TOGETHER_TEST_CLI="$(command -v mcode)" cargo test --locked --test process -- --ignored --exact instructions::detection::installed_file_option --nocapture
cargo test --locked --test process -- --ignored --exact native::real_kimi_local_provider --nocapture
cargo test --locked --test process -- --ignored --exact native::real_minimax_acp_local_provider --nocapture
```

Read the chosen [native test](tests/process/native.rs) and its [fixture](tests/fixtures/) first. These tests launch real programs. A temporary Together profile does not isolate CLI credentials or permissions. Keep live tests out of CI and distinguish fixture results, loopback runs and live provider checks in your report.

## Pull requests

Use a short, specific commit subject. Explain what changed, how to reproduce the original problem and which checks passed or remain unverified. Link related issues. For visible changes include both language variants with fictional data. Remove tokens, private conversations, local account names and sensitive paths from logs and screenshots. Keep local profiles, IDE settings and generated build output out of the patch.
