# PetruTerm

## Overview

PetruTerm is a developer-first terminal emulator written in Rust, built for speed and extensibility. It provides GPU-accelerated rendering, a Lua configuration DSL modeled after WezTerm, a command palette, first-class LLM integration (Warp-style, including an Agent Client Protocol backend), font ligatures, and snippets. Primary target: macOS.

The project ships **two binaries** from the same crate:
- `petruterm` — the original wgpu/winit renderer and chrome (`src/app`, `src/ui`, `src/renderer`). Opt-in since it recompiles the whole tree as a second crate: build it with `--features wgpu-app`.
- `gpui-petruterm` — a gpui-based chrome (`src/gpui_shell`) at feature parity with the wgpu binary, sharing the same terminal/config/LLM core. `./scripts/bundle.sh` packages the gpui app and deletes its build directory afterwards.

A plugin system (lazy.nvim-style Lua plugin loader) was planned as Phase 4 but was **cancelled** (2026-04-28, see `.context/specs/build_phases.md`) — there is no `src/plugins/` module and no plugin directory is scanned.

## Tech Stack

- **Language:** Rust (edition 2021)
- **GPU:** wgpu (WebGPU / Metal on macOS)
- **UI (gpui binary):** gpui (Zed's retained-mode Rust UI framework) — its build script requires full Xcode.app (not just Command Line Tools) to compile Metal shaders
- **Windowing:** winit (wgpu binary)
- **Terminal Core:** alacritty_terminal (VTE/xterm/PTY/grid)
- **Font:** cosmic-text + swash + fontdb (ligatures, emoji, fallback chains)
- **Config DSL:** Lua 5.4 via mlua
- **LLM:** tokio + reqwest (OpenRouter, Ollama, LMStudio, GitHub Copilot) + agent-client-protocol (ACP)
- **Key Dependencies:** wgpu, winit, gpui, alacritty_terminal, mlua, cosmic-text, tokio, reqwest, notify, fuzzy-matcher

## Architecture

The wgpu binary (`petruterm`) uses a winit event loop as its backbone. The App struct owns a Tab/Pane manager, an alacritty_terminal instance per pane, and a wgpu Renderer. The gpui binary (`gpui-petruterm`) drives the same terminal/config/LLM core through gpui's own retained-mode render tree instead of winit/wgpu. A Lua VM (mlua) loads config at startup and watches for hot-reload via notify. The LLM engine runs on a tokio runtime and streams responses into the inline AI block or an external ACP agent process.

## Quick Commands

| Action        | Command                                    |
| ------------- | ------------------------------------------- |
| Build         | `cargo build`                              |
| Release       | `cargo build --release`                    |
| Test          | `cargo test`                               |
| Check         | `cargo check`                              |
| Lint          | `cargo clippy`                             |
| Format        | `cargo fmt`                                |
| Local CI      | `./scripts/ci-local.sh` (mirrors `.github/workflows/ci.yml`: check, test, clippy, fmt, audit, all under `RUSTFLAGS=-D warnings`) |
| Bundle | `./scripts/bundle.sh` → `dist/PetruTerm-gpui.app` (removes `target/bundle` when done) |

## Project Structure

```
PetruTerm/
├── AGENTS.md                    # This file (CLAUDE.md includes it)
├── Cargo.toml                   # Package manifest (2 bins + lib)
├── Cargo.lock
├── scripts/
│   ├── bundle.sh                # Builds + packages the gpui .app bundle
│   └── ci-local.sh              # Local mirror of the CI workflow
├── assets/
│   └── themes/                  # Bundled color themes (Lua)
├── config/
│   └── default/                 # Default config files shipped with app
│       ├── config.lua
│       ├── ui.lua
│       ├── perf.lua
│       ├── keybinds.lua
│       ├── llm.lua
│       ├── snippets.lua
│       ├── notifications.lua
│       ├── mcp.json
│       └── system/system_prompt.md
├── src/
│   ├── main.rs                  # wgpu binary entry point
│   ├── lib.rs                   # Shared library root
│   ├── bin/
│   │   └── gpui_petruterm.rs    # gpui binary entry point
│   ├── app/                     # wgpu binary: App struct, mux, input, renderer glue, ui
│   ├── gpui_shell/               # gpui binary: chrome (tabs, panes, sidebar, chat, status bar)
│   ├── renderer/                # wgpu GPU renderer
│   ├── term/                    # Terminal engine (wraps alacritty_terminal)
│   ├── ui/                      # Shared UI state (palette, panes, tabs, status bar, search, context menu)
│   ├── font/                    # Font loading + shaping
│   ├── config/                  # Lua DSL + hot reload
│   ├── llm/                     # LLM providers, ACP client, MCP, inline AI mode
│   ├── i18n.rs                  # Localization (strings in locales/)
│   └── platform/                # macOS platform integration (battery, notifications)
├── .context/
│   ├── core/
│   │   ├── SESSION_STATE.md
│   │   └── ACTIVE_CONTEXT.md
│   ├── architecture/
│   │   └── SYSTEM_MAP.md
│   ├── specs/
│   │   ├── term_specs.md        # Full technical specification
│   │   └── build_phases.md      # Phased build plan
│   └── quality/
│       └── TECHNICAL_DEBT.md
├── benches/                     # Criterion benchmarks
├── locales/                     # i18n string tables
└── docs/
```

## Conventions

- Use `async`/`await` with tokio for all I/O-bound work (LLM, file watching)
- GPU work stays on the main thread; spawn tokio tasks for LLM requests
- Config types are plain Rust structs derived from `serde::Deserialize`; Lua values are deserialized into them via mlua
- Module files stay under 400 lines; split when exceeded
- Error handling: use `anyhow::Result` for application errors, `thiserror` for library-style errors

## Context Files

| File                                  | Purpose                                       |
| ------------------------------------- | --------------------------------------------- |
| `.context/core/SESSION_STATE.md`      | Current session status and handoff notes      |
| `.context/core/ACTIVE_CONTEXT.md`     | Current focus area and in-scope files         |
| `.context/architecture/SYSTEM_MAP.md` | Detailed architecture + component map         |
| `.context/specs/term_specs.md`        | Full technical specification (authoritative)  |
| `.context/specs/build_phases.md`      | Phased build plan with deliverables checklist |
| `.context/quality/TECHNICAL_DEBT.md`  | Known debt registry                           |

## Current Focus

No open feature phase. Phases 1-9 (core terminal, LLM/ACP integration, UI restyle) and the gpui
chrome migration (M0-M5d) are complete and merged to `master`; Phase 4 (Plugin Ecosystem) was
cancelled. Current work is dogfood-driven polish on `gpui_shell` — see
`.context/core/SESSION_STATE.md` for the latest session and `.context/specs/build_phases.md` for
the full phase history.

## Important Notes

- `alacritty_terminal` owns the terminal grid and PTY; do not reimplement grid logic
- The wgpu renderer reads cells from alacritty_terminal's grid and maps them to GPU vertices
- Lua config is re-evaluated in full on file change and the whole `Config` is swapped; dependent state (keybind maps, palette, metrics) is then rebuilt
- LLM features are entirely optional and can be disabled via `config.llm.enabled = false`
- Default theme: PetruTheme Dark (inline in ui.lua). Default font: MonolisaCode Nerd Font (then JetBrainsMono Nerd Font Mono, Monolisa Nerd Font, Fira Code, Menlo)
- macOS only; no cross-platform target currently planned
- Building either binary requires full Xcode.app, not just Command Line Tools — `gpui`'s build
  script needs the `metal` shader compiler, which CLT does not ship
- LLM API key resolution order: (1) `llm.api_key` in Lua config, (2) `OPENROUTER_API_KEY` env var,
  (3) macOS Keychain: `security add-generic-password -s PetruTerm -a OPENROUTER_API_KEY -w <key>`

## Keybinds

Leader key: `Ctrl+F` (timeout 1000ms)

Two keybind styles are available via `config.keybind_style` in `keybinds.lua` (default
`"tmux"`, shown below). `"normal"` gives direct macOS Cmd-combos instead — see
`config/default/keybinds.lua`'s own "normal" table for the full list. Only the wgpu binary
honors `keybind_style`; `gpui-petruterm` always uses the tmux-style leader binds.

| Keybind                | Action                                     |
| ---------------------- | ------------------------------------------ |
| `Cmd+C / Cmd+V`        | Copy / paste                               |
| `Cmd+Q`                | Quit                                       |
| `Cmd+K`                | Clear screen + scrollback                  |
| `Cmd+F`                | Open/close text search                     |
| `Cmd+1-9`              | Switch to tab N                            |
| `Leader 1-9`           | Switch to tab N                            |
| `Leader c`             | New tab                                    |
| `Leader &`             | Close tab                                  |
| `Leader n/b`           | Next/prev tab                              |
| `Leader ,`             | Rename tab                                 |
| `Leader w`             | New workspace                              |
| `Leader W n`           | New workspace (wgpu only)                  |
| `Leader W &`           | Close workspace                            |
| `Leader W ,`           | Rename workspace                           |
| `Leader W j/k`         | Next/prev workspace                        |
| `Leader W s`           | Save workspace (wgpu only)                 |
| `Leader W L`           | Open saved workspaces (wgpu only)          |
| `Leader s` / `Leader e e` | Open/close sidebar                      |
| `Leader %`             | Split horizontal                           |
| `Leader "`             | Split vertical                             |
| `Leader x`             | Close pane                                 |
| `Leader z`             | Zoom/unzoom focused pane                   |
| `Leader h/j/k/l`       | Focus pane (vim-style)                     |
| `Leader Option+arrows` | Resize pane                                |
| `Leader a`             | Enter AI sub-leader                        |
| `Leader a a`           | Open/close AI panel                        |
| `Leader A`             | Toggle focus terminal/AI panel (wgpu only) |
| `Leader a c`           | Clear AI context (wgpu only)               |
| `Leader a e`           | Explain last output                        |
| `Leader a f`           | Fix last error                             |
| `Leader a z`           | Undo last write                            |
| `Escape` (in panel)    | Return to terminal without closing panel   |
| `/q` (in panel input)  | Close the panel                            |
| `/skills` (in panel)   | List loaded skills                         |
| `/mcp` (in panel)      | List connected MCP servers and their tools |
| `Leader u`             | Jump to next pane that needs attention (wgpu normal style: `Cmd+Shift+U`; gpui: `Cmd+Shift+U` too) |
| `Leader R`             | Start/stop remote (phone) access (gpui)    |
| `Leader o`             | Command palette                            |
| `Ctrl+Space`           | Inline AI block                            |
| Right-click            | Context menu                               |

## Agent Instructions

- Before editing any file, read it first. Before modifying a function, grep for all callers. Research before you edit.
- Use subagents for tasks that bloat the context like exploring files or running tests/benchs so the context of the main agent doesnt fill up with intermediate responses.

## Git Commit Standard

All commits have to follow this standard

```
[TASK_ID] type: Message.

Body.
```

Where `TASK_ID` and `Body` are optional, but `type` and `Message` are mandatory.

`type` must be one of the following:

| Type       | When to use                                            |
| ---------- | ------------------------------------------------------ |
| `feat`     | New additions                                          |
| `fix`      | Bug corrections                                        |
| `chore`    | Formatting, tooling, or changes that don't affect code |
| `refactor` | Changes that don't affect functionality                |
