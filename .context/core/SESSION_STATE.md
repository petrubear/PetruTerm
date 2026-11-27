# Session State

**Last Updated:** 2026-09-17
**Session Focus:** gpui chrome migration — milestone completion (M0-M5d) plus a visual-polish
dogfood pass on `gpui_shell`'s chrome, matching an approved design mockup.

## Latest (2026-11-27)

Branch `subagent-activity-cards` (`[AGENTS-08]`, design in `specs/006-subagent-activity-cards/`):
Claude Code subagents are tracked per pane, "Finished" alerts once after the last one reports back,
permission prompts clear when answered, and the gpui Agents card shows the `background` state and
an expandable subagent row (`gpui_shell/sidebar/subagent_row.rs`; click, or Right/Left on the
selected card). Users who ran `petruterm hooks setup claude` must run it again (new hook events).

Open manual checks (`./scripts/bundle.sh`, real Claude Code; record each result):

- Two subagents with one permission prompt, desktop and phone: one prompt alert, one Finished, no
  idle alert.
- Approving a long command clears the mark on the keypress, including by digit.
- Arrow keys in the permission menu keep the mark.
- Click and Right/Left open the row without jumping panes.
- Kill a background subagent.
- Press Esc during a foreground subagent.
- Phone state after approving a subagent prompt (back to `working`).
- Deny a permission.
- Close the pane while subagents run.
- No second alert from a terminal notification or bell.

## Latest (2026-11-07, latest)

Feature `005-pmsg-skill` (specs in `specs/005-pmsg-skill/`): one `pmsg` skill (Agent Skills format)
installed by `petruterm hooks setup` into Claude Code, Kiro, Codex and Antigravity (`skill_dir` on
`AgentIntegration`, `ipc/skill_files.rs`, template in `config/default/agent-messaging/`). Lets a
user type `/pmsg` (Codex `$pmsg`) and lets agents message each other on their own, reporting each
send. Unit + `tests/hooks_setup.rs` pass (566 lib tests). Pending: T022 `ci-local.sh` (needs the
Metal toolchain) and T023, the real-agent check (Codex path `~/.agents/skills`, argument text
reaching Codex/agy, Kiro custom agents), results go in `research.md`. Nothing committed yet.

## Latest (2026-11-07, later)

Feature `004-agent-integrations` (specs in `specs/004-agent-integrations/`): `AgentIntegration`
trait + registry (`src/ipc/integrations/`: claude, kiro, codex, agy), generic `hook` CLI,
`hooks setup|remove|status`, hook-file helpers, PTY output observer (`pty_activity`, `observer`,
`agent_observer`), `agents.output_state`. `serde_json` now has `preserve_order` (user hook files
keep their key order). Code complete and unit/integration-tested (551 lib tests + `hook_cli`,
`hooks_setup`). Pending: T034, the real-session check of Kiro, Codex and agy (payload fields marked
UNVERIFIED in `research.md`) and recording the results. Nothing committed yet.

## Latest (2026-11-07)

Feature `003-agent-activity-cards` (specs in `specs/003-agent-activity-cards/`): the Agents row
shows what a working Claude Code is doing (`Bash: cargo test`, from the `PreToolUse` /
`UserPromptSubmit` hook payloads, via the new optional `activity` field of the control-socket
`Message`, `AttentionEvent::State`, `PaneAttention.activity`, `AgentRow.activity`) and each card is
tinted/edged by state (`gpui_shell/sidebar/agent_card.rs`). Config: `agents.activity`
(`full`/`tool`/`off`). `petruterm notify --activity` feeds the same line. Also on this branch's
working tree: unique auto-assigned agent names (`Claude1`, `Kiro2`, `Agy1`) in
`gpui_shell/agent_names.rs`. Code complete and unit-tested; manual quickstart (real Claude Code,
Esc-interrupt check, both themes) is pending. Nothing committed yet.

## Latest (2026-11-06, later)

Branch `002-agent-messaging`: `petruterm msg`, router in the gpui chrome, acceptance toggle,
"Send message..." editor, `petruterm agents setup|remove` (specs in `specs/002-agent-messaging/`).
Code complete and unit-tested (`./scripts/ci-local.sh` passes); manual checks with real Claude
Code and Kiro in the app (quickstart.md) are pending. Nothing committed yet.

## Earlier (2026-11-06)

Branch `001-agents-sidebar-tab`: sidebar "Agents" section implemented (spec, plan, tasks in
`specs/001-agents-sidebar-tab/`). Code complete and unit-tested; manual UI validation
(`quickstart.md`) and `./scripts/ci-local.sh` still pending. Nothing committed yet.

## Branch

**Merged to `master` (2026-09-17).** The gpui chrome work was developed on
`worktree-gpui-migration` (worktree at `.claude/worktrees/gpui-migration`) through M5d, then the
user explicitly requested the merge — done from the gpui side (`a9204fa`), and `master` has since
fast-forwarded past it with its own follow-on commits (`gpui-petruterm` bundling, focus border,
battery widget port, visual-polish pass, the 1.0.0/1.0.1 version bumps, drag-and-drop fix). The
`worktree-gpui-migration` branch/worktree still exists locally but its tip (`a9204fa`) is now an
ancestor of `master` — it is stale and safe to remove once confirmed no longer needed.
`master` is the only actively developed branch going forward.

## Project Status

- Both binaries ship from `master`: `petruterm` (wgpu/winit) and `gpui-petruterm` (gpui chrome),
  packaged side by side by `./scripts/bundle.sh` into `dist/PetruTerm.app` /
  `dist/PetruTerm-gpui.app`.
- The gpui binary is feature-complete through M5d: full grid parity, core chrome
  (tabs/panes/status bar), sidebars (workspaces/MCP/skills/steering), AI chat panel + inline
  block, command palette, search, context menu, toasts, ACP agent backend (now the default for
  both binaries), and prompt-context injection (skills/steering/MCP) at parity with the wgpu
  build.
- TD-GPUI-01..06 + TD-GPUI-ACP debt cleanup: all RESOLVED (`.context/quality/TECHNICAL_DEBT.md`,
  "Migración gpui — COMPLETA" section).
- This session's own work (all on top of an already-complete M5d): bundled PetruTheme Dark/Light
  themes, a fix for a pre-existing bug where `config.colors` was silently never applied, a
  standalone `.app` bundle + custom icon for the gpui binary (coexists with the wgpu `.app`),
  and a multi-round visual-polish pass rebuilding `gpui_shell`'s chrome as floating cards
  (margin/gap/radius/border on every region) to match an approved mockup — sidebar drag-resize,
  corner-clash and content-alignment fixes across all three header rows, a shared
  `header_row_min_height()` so headers stay the same height regardless of each row's own font
  size, per-tab custom-color display fixed to show on inactive tabs too, and the battery
  status-bar widget ported from the wgpu build.
- Dogfooded live throughout via `/Applications/PetruTerm-gpui.app` (distinct bundle ID/icon
  from the wgpu `.app`) — every polish-pass commit was rebuilt and reinstalled for the user to
  re-check against a live screenshot before the next fix.

## Completed This Session

1. `d398a63` — Bundled PetruTheme Dark/Light themes (`assets/themes/petru-theme-{dark,light}.lua`).
2. `d87c942` — Fixed `config.colors` never being read from `config.lua`/`ui.lua` (pre-existing
   bug, not introduced this session); added a regression test.
3. `720d863`/`094c65e` — `scripts/bundle-gpui.sh` + a hue-shifted custom icon so the gpui `.app`
   is visually distinct from the wgpu `.app`.
4. `6f92648`..`4087a7d` (11 commits) — the visual-polish dogfood arc: floating-card chrome
   rewrite, sidebar drag-to-resize, three rounds of live-screenshot-driven fixes (double-padding,
   corner-clash vs. rounded corners, content-edge alignment across all three header rows), a
   shared header-height constant, the tab accent-color display fix, the battery widget port, and
   the chat header's icon/label getting the same pill treatment as the tab bar's active cell.

## Next Session Priorities

No open feature work queued. If continuing the gpui track, candidates raised but not yet
requested by the user: chat panel drag-to-resize (same `resize_handle.rs` element, unused so
far by anything but the sidebar), the wgpu binary's InputShadow/ghost-text/syntax-highlight
input decoration (confirmed gap in gpui_shell, explicitly deprioritized by the user — "the
shell covers that for me"), a handful of smaller ACP/UI parity gaps surfaced during a feature-
parity audit (Leader a c, skill/steering reload-on-switch, continuous hover-highlight, exit-code
popup, floating file picker) — reported, never requested or declined. Do not start any of these
without the user's explicit direction; this branch is in an active live-dogfood cycle where the
user drives the next fix from what they see running.
