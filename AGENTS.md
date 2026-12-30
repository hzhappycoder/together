# Repository Guidelines

## Project Structure & Module Organization

Together is a Rust 2024 desktop application with a Slint UI. Keep business rules in `src/domain/`, task scheduling in `src/runtime/`, CLI adapters in `src/engine/`, and persistence in `src/store/`. Use `src/desktop/` for event handling and view data.

Use `foo.rs` for each Rust module and `foo/` for its submodules at every nesting level. For example, `src/engine/rpc.rs` declares the modules in `src/engine/rpc/`. Do not create `mod.rs` files.

Start at `ui/app.slint` for window layout and `ui/state.slint` for shared view types. Place reusable controls in `ui/components/`, screens in `ui/pages/`, workbench panels in `ui/workbench/`, and SVG assets in `ui/icons/`.

## Internationalization

Every new or changed feature must ship with Simplified Chinese and English support. Use Slint `@tr(...)` and Rust `tr!(...)` with English source messages and update `lang/zh/LC_MESSAGES/together.po` in the same change. This includes dynamic labels, dialogs, accessibility text, errors, activity records, generated instructions and command output. Translate complete messages with placeholders.

Keep protocol identifiers, commands, model and effort values, and saved user content independent of display text. Preserve historical messages and raw engine responses. Use `together::i18n::spawn` for language-aware background work. Check the affected flow in both languages, including language switching, persistence and layout. Update the relevant regression tests.

## Build, Test, and Development Commands

Use Rust 1.92 or newer and Python 3. On macOS, install the command-line developer tools. For live conversations, install and sign in to a supported CLI engine.

- `cargo build --locked` builds against the committed dependency versions.
- `cargo run --locked` launches the desktop app.
- `cargo run --locked --example scan` checks executable paths without starting engines.
- `cargo fmt --all -- --check` checks Rust formatting.
- `cargo clippy --locked --all-targets -- -D warnings` treats lint warnings as errors.
- `cargo test --locked` runs the default test suite.

## Coding Style & Naming Conventions

Write code comments in English. Use four-space indentation and follow rustfmt for Rust. Name Rust modules and functions in `snake_case` and types in `PascalCase`. Use `PascalCase` for Slint components and kebab-case for multiword properties and files, such as `main-chat.slint`.

## Testing Guidelines

Add behavior-focused Rust `#[test]` cases under `tests/domain/` or `tests/process/`. Use descriptive names such as `stop_one_process_group`. Reuse Python protocol doubles in `tests/fixtures/` and keep visual checks in `src/desktop/visual_tests/`.

Follow [Contributing](CONTRIBUTING.md#optional-cli-checks) for opt-in live CLI and loopback model tests. To test first launch, run `TOGETHER_HOME="$(mktemp -d)" cargo run --locked`. This isolates app data, not engine accounts or tool permissions.

## Commit & Pull Request Guidelines

History favors short subjects, often in Chinese. Use a specific summary such as `Prevent duplicate sends after stopping a session`. In pull requests, describe the behavior change, link related issues, list checks run, and include screenshots for visible changes. Distinguish fixture results from live engine verification.
