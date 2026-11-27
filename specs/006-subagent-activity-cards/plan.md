# Subagent Activity Cards Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show Claude Code subagents on Agents cards and send one "Finished" alert when nothing is left running.

**Architecture:** The shared hook mapping turns subagent events into an `AgentSignal` carried on the socket `Message`, so they never become pane states. The shared `AttentionTracker` keeps a subagent list per pane. The gpui card draws it.

**Tech Stack:** Rust 2021, serde, gpui 0.2.2, POSIX shell shim. No new dependencies.

**Spec:** `specs/006-subagent-activity-cards/design.md` (read it with this plan).

## Global Constraints

- New or changed logic needed by both binaries lives in `src/term` or `src/ipc`; drawing is gpui only.
- Module files stay under 400 lines. `term/attention.rs`, `gpui_shell/poll.rs`: wiring changes only.
- No new `AgentState` variant, no new config key, no new dependency, no animation.
- Socket lines stay within `MAX_LINE_BYTES` (16 KiB).
- Shared items unused by one binary need `#[allow(dead_code)]`: CI builds with `-D warnings`.
- Copy: state word `background`; body `Waiting for 1 subagent` / `Waiting for N subagents`; summaries `1 of 3 done`, `2 running, 1 needs you`, `3 done`.
- Commits: `[AGENTS-08] type: Message.`
- Per task verification: `cargo test --lib`, `cargo clippy --all-features --workspace --all-targets -- -D warnings`, `cargo fmt --check`.

## Constitution Check

I pass: shared mapping and tracker, drawing in `gpui_shell`. II pass: grid and PTY untouched. III pass: no new config. IV pass: no blocking work, no per-frame work added. V pass. VI pass: no dependencies (nothing for Complexity Tracking). VII pass: new files listed below.

## File Structure

| File | Responsibility |
|------|----------------|
| `src/term/agents/signal.rs` (new) | Wire types and their sanitizing |
| `src/term/agents/subagents.rs` (new) | Per-pane subagent list |
| `src/term/agents/subagent_view.rs` (new) | List to card text |
| `src/term/attention/signals.rs` (new) | Tracker rules for signals and permission answers |
| `src/ipc/claude_hooks.rs`, `scripts/shims/claude`, `src/ipc/integrations/claude.rs` | Mapping and registration |
| `src/ipc/integrations/claude_replay.rs` (new) | Fixture replay test |
| `src/gpui_shell/sidebar/subagent_row.rs` (new) | Dot row and expanded lines |

## Observed event sequence (Claude Code 2.1.327)

Source for fixtures and the replay test. `A`, `B` subagents; `X`, `Y` ids that never started. `bg` lists `background_tasks` ids (all `type: "subagent"`, `status: "running"`).

| # | Event | Fields |
|---|-------|--------|
| 1 | UserPromptSubmit | user text, begins `\n\n` |
| 2 | PreToolUse | `tool_name: "Agent"`, no `agent_id` |
| 3 | SubagentStart | `agent_id: A`, `agent_type: "general-purpose"` |
| 4 | PostToolUse | `tool_name: "Agent"`, `tool_input.subagent_type`, `tool_response: {isAsync: true, status: "async_launched", agentId: A, description}` |
| 5-7 | as 2-4 | for `B`, `agent_type: "Explore"` |
| 8 | PreToolUse | `agent_id: A`, Bash |
| 9 | PermissionRequest | `agent_id: A` |
| 10 | Stop | `bg: [A, B]` |
| 11 | PreToolUse, PermissionRequest | `agent_id: B`, Bash |
| 12 | Notification | `notification_type: "permission_prompt"`, `message: "Claude needs your permission"`, no `agent_id` |
| 13 | SubagentStop | `agent_id: B`, `bg: [A, B]` |
| 14 | UserPromptSubmit | prompt begins `<task-notification>` |
| 15 | Stop | `bg: [A]` |
| 16 | SubagentStop | `agent_id: X`, `agent_type: ""`, `bg: [A]` |
| 17 | PreToolUse | `agent_id: A`, Write |
| 18 | SubagentStop | `agent_id: A`, `bg: [A]` |
| 19 | UserPromptSubmit | prompt begins `<task-notification>` |
| 20 | Stop | `bg: []` |
| 21 | SubagentStop | `agent_id: Y`, `agent_type: ""`, `bg: []` |
| 22 | Notification | `notification_type: "idle_prompt"`, 60 s later |

Also seen: `StopFailure` with `error: "authentication_failed"` and `last_assistant_message`.

## Review Focus

1. Arrow keys pressed to move through a permission menu: the card keeps `needs input` (test in Task 4).
2. A huge or malformed `background_tasks`: the Stop still arrives and no early alert (Tasks 1, 3).
3. Hooks arriving out of order (separate processes): no subagent stuck after the last Stop (Task 1).
4. Hooks installed earlier with `hooks setup` (no `SubagentStart`): tool events and Stop still give correct cards (Task 3).
5. Pane closed or Claude restarted with subagents running: no leftover rows, no stray alert (Tasks 2, 5).

---

### Task 1: Signal types and subagent list

**Files:**
- Create: `src/term/agents/signal.rs`, `src/term/agents/subagents.rs`
- Modify: `src/term/agents.rs` (declare both modules and re-export, as for `observer`)

**Interfaces:**
- Consumes: `sanitize_session`, `clean_activity`.
- Produces:

```rust
// signal.rs -- derive Debug, Clone, PartialEq, Eq, Serialize, Deserialize
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SubagentEvent {
    Started { id: String, agent_type: String },
    Launched { id: String, agent_type: String, description: Option<String> },
    Tool { id: String, agent_type: String, text: Option<String> },
    Asking { id: String, agent_type: String },
    Finished { id: String },
}
pub struct RunningAgent { pub id: String, pub agent_type: String, pub description: Option<String> }
#[serde(tag = "signal", rename_all = "snake_case")]
pub enum AgentSignal {
    Subagent { event: SubagentEvent },
    MainReplied { running: Vec<RunningAgent> },
    UserPrompt,
    PermissionPrompt,
    SessionReset,
}
pub const MAX_RUNNING: usize = 32;
pub const MAX_TYPE_CHARS: usize = 32;
pub const MAX_DESCRIPTION_CHARS: usize = 40;
impl AgentSignal { pub fn sanitized(self) -> Option<AgentSignal>; }

// subagents.rs (Subagent derives Debug, Clone)
pub const EXPIRY: Duration = Duration::from_secs(30 * 60);
pub const MAX_SUBAGENTS: usize = 32;
pub struct Subagent { pub id: String, pub agent_type: String, pub description: Option<String>,
    pub tool: Option<String>, pub started: Instant, pub last_event: Instant,
    pub finished_at: Option<Instant>, pub asked_at: Option<Instant> }
#[derive(Debug, Clone, Default)] pub struct SubagentList { /* start order */ }
impl SubagentList {
    pub fn apply(&mut self, event: &SubagentEvent, now: Instant);
    pub fn reconcile(&mut self, running: &[RunningAgent], now: Instant);
    pub fn drop_finished_if_idle(&mut self, now: Instant);
    pub fn visible(&self, now: Instant) -> impl Iterator<Item = &Subagent>;
    pub fn running_count(&self, now: Instant) -> usize;
    pub fn any_asking(&self) -> bool;
    pub fn answer_oldest_ask(&mut self, now: Instant) -> bool;   // false when nothing was asking
    pub fn clear(&mut self);
}
```

`sanitized`: ids through `sanitize_session` (invalid id: the entry is dropped; a `Subagent` signal with one becomes `None`); type and description through `clean_activity` then cut to their caps by characters; `running` cut to `MAX_RUNNING`.

List rules: `Tool`/`Asking`/`Launched` for an unknown id create it only when `agent_type` is non-empty; `Finished` for an unknown id does nothing; events for a finished id do nothing except `Started`, which revives it; `Asking` sets `asked_at`; `Tool` and `Finished` clear it; `answer_oldest_ask` clears only the earliest `asked_at`; `reconcile` finishes every entry not listed, creates or revives listed ones and fills descriptions; `visible` hides unfinished entries silent for `EXPIRY`, except asking ones, which never expire; `answer_oldest_ask` restarts the entry's expiry clock; a listed entry without a type is created as `agent`; at `MAX_SUBAGENTS` a new entry replaces the oldest finished one, else is ignored.

- [ ] **Step 1: Write failing tests** (`#[cfg(test)]` in each file):
  - `start_tool_finish`: one entry; tool text set; after `Finished`, `running_count == 0`, visible 1.
  - `unknown_finish_is_ignored_and_reconcile_clears_a_late_start`: `Finished(a)`, `Started(a)`, `reconcile(&[])` gives `running_count == 0`.
  - `events_after_finish_are_ignored`: `Tool` after `Finished` leaves it finished; `Started` revives.
  - `empty_type_never_creates`.
  - `finished_entries_drop_only_when_none_run`.
  - `silent_entry_expires_after_30_minutes`.
  - `fifty_starts_keep_32`.
  - `oldest_ask_is_answered_first`.
  - `sanitized_caps_the_running_list`: 1000 entries with 2000-char multibyte text give 32, and `serde_json::to_string` is under 15_000 bytes.
  - `sanitized_rejects_bad_ids`: `"../x"`.
- [ ] **Step 2:** `cargo test --lib agents::` — expected: compile failure on the missing items.
- [ ] **Step 3:** Implement both files.
- [ ] **Step 4:** Run the per-task verification — expected: all pass.
- [ ] **Step 5:** Commit `[AGENTS-08] feat: Add subagent signals and the per-pane subagent list.`

---

### Task 2: Tracker rules and socket transport

**Files:**
- Create: `src/term/attention/signals.rs` (child module of `attention`, so it sees private fields)
- Modify: `src/term/attention.rs`, `src/ipc/mod.rs`, `src/app/mux/attention.rs:30-45`, `src/gpui_shell/poll.rs:210-235`, `src/app/attention.rs:20-30`

**Interfaces:**
- Consumes: Task 1.
- Produces:

```rust
// ipc::Message gains
#[serde(default, skip_serializing_if = "Option::is_none")] pub signal: Option<AgentSignal>,
impl Message { pub fn into_events(self) -> Vec<(u64, AttentionEvent)>; }
// AttentionEvent gains
Agent(AgentSignal),
Permission { title: Option<String>, message: Option<String> },
impl AttentionEvent { pub fn phone_report(&self) -> Option<(&'static str, &str)>; }
// PaneAttention gains
pub subagents: SubagentList, pub main_replied: bool, pub permission: bool,
last_answer: Option<Instant>, agent_pid: Option<u32>,
// signals.rs
pub const LATE_PROMPT: Duration = Duration::from_secs(2);
impl AttentionTracker {
    pub fn answer(&mut self, terminal_id: usize, now: Instant) -> bool;
    pub fn bind_agents(&mut self, live: &[(usize, u32)]);
}
```

`into_events`: the `into_event` result first, then `Agent(signal.sanitized())`. When the signal is `PermissionPrompt` and the state parses as needs-input, return only `Permission`. `into_event` is unchanged.

`phone_report`: `State` gives its label and message; `Permission` gives `("needs-input", message)`; others `None`. Both apps forward through `apply_reporting` and `answer_reporting`, event by event: they send nothing for a `working` the tracker ignores (held prompt), and `working` when a signal or an answer releases a prompt.

Tracker rules:
- `Permission`: ignored (no state, no alert) only when it arrives within `LATE_PROMPT` of `last_answer` and no subagent is still asking; otherwise same as a needs-input `State`, then `permission = true`.
- `State` Working/Idle/Done: `permission = false`, `main_replied = false`. Exception: Working while `permission && subagents.any_asking()` keeps `NeedsInput` and `permission`, and leaves `unread` and `last_message` untouched.
- `State` NeedsInput (including `StopFailure`): `permission = false`. Bell and OSC keep `permission` and raise no alert while it is set.
- `Agent(Subagent)` and `Agent(MainReplied)`: if `permission`, something was asking before and nothing is after: state Working, `permission = false`, `unread = false`, `updated_at = now`.
- `Agent(Subagent)`: apply to the list.
- `Agent(MainReplied)`: `reconcile`; `main_replied = !running.is_empty()`; clear `activity`.
- `Agent(UserPrompt)`: `drop_finished_if_idle`.
- `Agent(SessionReset)`: clear list, `main_replied`, `permission`.
- `Agent` events never alert, never set `unread`, and change `updated_at` only when they release a prompt.
- `answer`: always `answer_oldest_ask` and set `last_answer`. If a subagent is still asking, the pane keeps its state. Otherwise, if `permission` and NeedsInput or Idle (viewed): Working, `permission = false`, `unread = false`, `updated_at = now`, `main_replied` kept. Returns true when a mark or the state changed.
- `bind_agents`: remember each pane's pid; a pane whose bound pid changed or is no longer listed is reset as for `SessionReset`. Never-bound panes are untouched.

- [ ] **Step 1: Write failing tests** in `signals.rs` (and `ipc` for `into_events`):
  - `permission_then_answer_returns_to_working_and_keeps_background`
  - `answer_before_the_notification_suppresses_it` (within 2 s: no alert, state unchanged; after 3 s: alerts)
  - `answer_ignores_needs_input_that_is_not_a_permission` (StopFailure-like State, bell)
  - `answer_without_a_prompt_changes_nothing`
  - `queued_prompts_answer_one_at_a_time`: A and B ask, one notification, answer within 2 s before B's notification: B stays marked, B's notification still alerts; a second answer returns to Working.
  - `askers_next_tool_clears_the_prompt`; `another_subagents_tool_does_not`
  - `main_activity_does_not_hide_a_subagent_prompt`
  - `signals_never_alert`
  - `session_reset_and_pid_change_clear_the_list`; `never_bound_pane_keeps_it`
  - `into_events_orders_state_before_signal`; `permission_message_yields_one_permission_event`; `signal_only_message_yields_one_agent_event`; `phone_report_skips_agent_signals`
- [ ] **Step 2:** `cargo test --lib -- attention ipc` — expected: compile failure.
- [ ] **Step 3:** Implement. Replace both `into_event` call sites with a loop over `into_events()`, preserving order; `poll.rs` keeps handling `session()` first and queues every event.
- [ ] **Step 4:** Per-task verification — expected: all pass, including `equivalence`.
- [ ] **Step 5:** Commit `[AGENTS-08] feat: Track subagents and permission prompts in the attention tracker.`

---

### Task 3: Claude Code hook mapping

**Files:**
- Modify: `src/ipc/claude_hooks.rs`, `src/ipc/integrations/claude.rs`, `scripts/shims/claude:52-60`
- Create: `src/ipc/integrations/claude_replay.rs` (`#[cfg(test)] mod` in `integrations/mod.rs`), fixtures in `tests/fixtures/agents/claude/`

Hook payloads are read up to 8 MiB. An unreadable Claude tool, subagent or `Stop` payload is dropped.

**Interfaces:**
- Consumes: `AgentSignal`, `Message.signal`, `into_events`, `AttentionTracker`.
- Produces: `EVENTS: [(&str, Option<&str>); 11]`; `message_for` signature unchanged.

`EVENTS`, same order in `Claude::events` and the shim: `SessionStart`, `UserPromptSubmit`, `PreToolUse *`, `PostToolUse Agent|Task`, `PermissionRequest *`, `Notification`, `Stop`, `StopFailure`, `SubagentStart`, `SubagentStop`, `SessionEnd`.

Mapping ("sub" means a signal-only message: no state, title or body):

`message_for` builds every signal through `AgentSignal::sanitized()`, so an oversized payload is cut before it is sent.

| Input | Output |
|-------|--------|
| non-empty `agent_id` on SubagentStart / PreToolUse / PermissionRequest / SubagentStop | sub Started / Tool (text from `tool_activity`) / Asking / Finished |
| non-empty `agent_id` on PostToolUse | none |
| non-empty `agent_id` on any other event | as without it |
| no `agent_id`: SubagentStart, SubagentStop, PermissionRequest | none |
| PostToolUse, tool `Agent` or `Task`, `tool_response.status == "async_launched"` | sub Launched (`tool_response.agentId`, `tool_input.subagent_type` else `"agent"`, description) |
| other PostToolUse | none |
| Stop, `background_tasks` array | running = entries with `type == "subagent"`, any status; empty: `done`, else `working`; signal MainReplied. An entry without a usable id still counts: give it id `unknown-<index>` |
| Stop, field absent or not an array | `done`, no signal |
| StopFailure | `needs-input`, body `last_assistant_message`, else `error`, else `Claude Code stopped with an error` |
| Notification `idle_prompt`, `auth_success` | none |
| Notification `permission_prompt` | `needs-input` + PermissionPrompt |
| Notification other or untyped | `needs-input`, as today |
| UserPromptSubmit, `prompt.trim_start()` starts `<task-notification>` | `working`, no activity, no signal |
| other UserPromptSubmit | as today + UserPrompt |
| SessionStart with `source != "compact"` | session + SessionReset (signal even without a session id) |
| SessionStart, `compact` | session only, as today |
| SessionEnd | `idle` + SessionReset |

- [ ] **Step 1: Add fixtures** from the sequence table, with invented ids, no real paths or prompts: `SubagentStart`, `PreToolUse_subagent`, `PostToolUse_agent`, `PermissionRequest_subagent`, `Stop_running`, `Stop_idle`, `StopFailure`, `SubagentStop`, `SubagentStop_unnamed`, `Notification_permission`, `Notification_idle`, `UserPromptSubmit_report`.
- [ ] **Step 2: Write failing tests.** Update `event_mapping` (`SubagentStop` without an id gives `None`) and drop it from `other_events_carry_no_activity`. One `contract_case!` per fixture; one assertion per table row not covered by them. Add:
  - `oversized_stop_still_fits_a_line`: 1000 background entries with 2000-char descriptions; `serde_json::to_string(&m).unwrap().len() < MAX_LINE_BYTES` and state `working`.
  - In `claude_replay.rs`, `observed_sequence_alerts_done_once`: feed rows 1-22 through `Claude.on_hook` → `into_events` → one tracker (`observed = false`). Assert: alerts are exactly the permission prompt (row 12) then one `Finished` (row 20); the pane is `Working` with `main_replied` after row 10; rows 11 and 16 leave the pane state unchanged; row 17 moves it from `NeedsInput` to `Working` with `main_replied` and a running subagent; final state `Done`.
  - `sequence_without_subagent_start_matches`: same, skipping what old installs never registered (rows 3, 4, 6, 7, 9 and row 11's `PermissionRequest`): row 14 returns the pane from `NeedsInput` to `Working`, one `Finished`, two subagents listed after row 17.
- [ ] **Step 3:** `cargo test --lib claude` — expected: FAIL.
- [ ] **Step 4:** Implement the mapping, `EVENTS`, `Claude::events` and the shim `printf` (the PostToolUse group argument is `'"matcher":"Agent|Task",'`).
- [ ] **Step 5:** Per-task verification plus `cargo test --test claude_shim` (CI script skips it) — expected: all pass.
- [ ] **Step 6:** Commit `[AGENTS-08] fix: Stop subagents causing false Finished and needs-input alerts.`

---

### Task 4: Clear permission prompts when the user answers

**Files:**
- Modify: `src/term/attention/signals.rs`, `src/gpui_shell/key_write.rs`, `src/gpui_shell/terminal_ime.rs`, `src/app/input/mod.rs` (`send_key_to_active_terminal`, line 960), `src/app/attention.rs`, `src/remote/bridge.rs`, `src/gpui_shell/poll.rs`

**Interfaces:**
- Consumes: `AttentionTracker::answer`.
- Produces: `pub fn is_answer_input(bytes: &[u8]) -> bool`; `bridge::service(view: &dyn PaneView) -> Vec<(u64, Vec<u8>)>` (pane uid and bytes actually written); `InputHandler.answered_panes: Vec<usize>` (wgpu).

True only for exact equality with: `\r`, `\x1b`, one ASCII digit, `\x1b[13u`, `\x1b[13;1u`, `\x1b[27u`, `\x1b[27;1u`.

- [ ] **Step 1: Write failing tests:** `answer_input_accepts_enter_escape_digits` over that list; `answer_input_rejects_navigation_and_text` for `\x1b[A`, `\x1b[B`, `\x1bOA`, `\x1b[13;2u`, `12`, `y`, `ñ`, `hello\r`, empty. In `bridge` tests (`src/remote/tests.rs`), assert the returned pair for an `Input` on a known pane and nothing for an unknown one.
- [ ] **Step 2:** `cargo test --lib -- answer_input bridge` — expected: compile failure.
- [ ] **Step 3:** Implement and call it only from: gpui `write_key_to_terminal` after the `translate_key` write; gpui `write_ime_text` (digits arrive here); wgpu `send_key_to_active_terminal` (push the focused terminal id, drained in `process_attention_events`); the pairs returned by `bridge::service` in `poll.rs` and `app/attention.rs` (map uid to terminal id). Never from paste, snippets, `PtyWrite` or mouse paths. Redraw when `answer` returns true.
- [ ] **Step 4:** Per-task verification — expected: all pass.
- [ ] **Step 5:** Commit `[AGENTS-08] feat: Clear a permission prompt when it is answered.`

---

### Task 5: Card data

**Files:**
- Create: `src/term/agents/subagent_view.rs`
- Modify: `src/term/agents.rs` (`AgentRow`), `src/term/agents/tests.rs:141`, `src/gpui_shell/agent_rows.rs`, `src/gpui_shell/agent_scan.rs:101`, `src/gpui_shell/sidebar/agents.rs` (`state_text`, `body_text`, test `row`)

**Interfaces:**
- Consumes: `PaneAttention.{subagents, main_replied, permission}`, `bind_agents`, `ActivityDetail`, `apply_detail`.
- Produces:

```rust
pub enum SubagentMark { Running, Waiting, Done }
pub struct SubagentView { pub mark: SubagentMark, pub agent_type: String,
    pub description: Option<String>, pub tool: Option<String>, pub age: Duration }
pub fn subagent_views(list: &SubagentList, now: Instant, detail: ActivityDetail, permission: bool) -> Vec<SubagentView>;
pub fn subagent_summary(views: &[SubagentView]) -> String;
// AgentRow gains
pub subagents: Vec<SubagentView>, pub background: bool,
```

`Waiting` needs `permission && asked_at.is_some()`. Age counts from start, or from finish when done. `Full` keeps description and tool; `Tool` drops description and reduces the tool with `apply_detail`; `Off` drops both. `background` = state Working, `main_replied`, and a subagent running. Summary: all done `N done`; any waiting `R running, W needs you` (only `W needs you` when R is 0; `R` excludes waiting); some done `D of T done`; else `N running`.

- [ ] **Step 1: Write failing tests:** `marks_need_permission_to_wait`, `detail_levels_filter_text`, `summaries` (the five forms, exact strings), `background_card_says_waiting` (`state_text` gives `background`; `body_text` gives `Waiting for 1 subagent` and `Waiting for 2 subagents`, overriding message and activity).
- [ ] **Step 2:** `cargo test --lib subagent` — expected: compile failure.
- [ ] **Step 3:** Implement. In `agent_rows`, pass `observed = None` to `merge_state` while `running_count > 0`; fill the two fields. In `agent_scan::tick`, call `bind_agents` with `(terminal_id, pid)` of the detections beside the other `retain_live` calls.
- [ ] **Step 4:** Per-task verification — expected: all pass.
- [ ] **Step 5:** Commit `[AGENTS-08] feat: Show the background state and subagent data on agent rows.`

---

### Task 6: Subagent row, expand control and docs

**Files:**
- Create: `src/gpui_shell/sidebar/subagent_row.rs`
- Modify: `src/gpui_shell/sidebar/{mod.rs,agents.rs,render.rs}`, `src/gpui_shell/{render_sidebar.rs,sidebar_nav.rs,actions.rs:256}`, `specs/003-agent-activity-cards/contracts/sidebar-agent-card.md`, `.context/core/SESSION_STATE.md`

**Interfaces:**
- Consumes: Task 5.
- Produces:

```rust
impl WorkspaceSidebar {
    pub fn is_expanded(&self, terminal_id: usize) -> bool;
    pub fn set_expanded(&mut self, terminal_id: usize, expanded: bool);
    pub fn toggle_expanded(&mut self, terminal_id: usize);
}
pub type AgentToggleCallback = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
pub const MAX_MARKS: usize = 6;
pub fn overflow_label(count: usize) -> Option<String>;   // 8 -> "+2"
pub fn render_subagent_row(row: &AgentRow, expanded: bool, colors: &ColorScheme,
    on_toggle: AgentToggleCallback) -> Option<AnyElement>;  // None when no subagents
```

- [ ] **Step 1: Write failing tests:** `expanding_is_per_card` (toggle, set, forget); `overflow_label` for 0, 6, 7, 50.
- [ ] **Step 2:** `cargo test --lib -- expanding overflow` — expected: compile failure.
- [ ] **Step 3:** Implement. Row sits between the body and location lines. Marks 7 px: Running filled `ui_accent`; Waiting ring in `ATTENTION_COLOR`; Done a check in `ui_success`; then summary and a chevron. Expanded: per entry, line one mark, type, description, age (`format_age`); line two the tool, muted. Wrap every truncated line in a flex row (see the `line` comment in `agents.rs`). The row's left `on_mouse_down` calls `cx.stop_propagation()`. `right` expands and `left` collapses the selected card in the Agents section. `on_terminal_exited` calls `set_expanded(id, false)`. An open row is also forgotten when the pane's list empties.
- [ ] **Step 4:** Per-task verification, `cargo test --test claude_shim`, `./scripts/ci-local.sh` — expected: all pass.
- [ ] **Step 5:** Append to the 003 contract a section "Subagent row (supersedes: Lines)" stating the line order, the `background` state word and body, the marks and the controls. In `SESSION_STATE.md`, note the feature, the open manual checks, and that users who ran `petruterm hooks setup claude` must run it again.
- [ ] **Step 6: Manual check** with `./scripts/bundle.sh` and the user, recording each result: two subagents with one permission prompt (desktop and phone: one prompt alert, one Finished, no idle alert); approving a long command clears the mark on the keypress, including by digit; arrows in the menu keep it; click and arrows open the row without jumping panes; kill a background subagent; deny a permission; close the pane while subagents run. Also confirm no second alert comes from a terminal notification or bell.
- [ ] **Step 7:** Commit `[AGENTS-08] feat: Draw an expandable subagent row on agent cards.`
