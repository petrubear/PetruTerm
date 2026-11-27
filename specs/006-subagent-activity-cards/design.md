# Subagent activity on Agents cards - design

Date: 2026-11-27. Status: approved. Size: a project (hook mapping, shim,
fixtures, a new tracker module, a new render file).

Builds on `specs/003-agent-activity-cards/`.

## Intent

An agent card should show that its session has subagents at work, and the "Finished" alert
should arrive once, when nothing is left running.

## Goals

- A compact subagent row on the card, expandable on demand.
- One "Finished" alert per request, after the last subagent has reported back.
- Fix the false alerts that subagents cause today, on desktop and phone.

Non-goals: subagents of agents other than Claude Code; cards in the wgpu binary (it has none);
showing subagent output or transcripts; stopping a subagent from the card.

Anti-goals: cards that open, close or animate by themselves; an alert that says "Finished" while
a subagent is still running.

## What Claude Code reports (observed, version 2.1.327, one test session)

- `SubagentStart`: `agent_id`, `agent_type`.
- Subagent `PreToolUse`, `PostToolUse`, `PermissionRequest`: carry `agent_id`, `agent_type`.
- The parent's `PostToolUse` for `Agent`: `tool_response.agentId` and `description`.
- `Stop` and `SubagentStop`: `background_tasks`, entries with `id` (equals `agent_id`), `type`
  (`subagent`), `status`, `description`, `agent_type`. A finishing subagent's own `SubagentStop`
  still lists it as `running`.
- Every subagent ran in the background. The main turn ended (`Stop`) while they were running.
- A finished subagent starts a new main turn: `UserPromptSubmit` whose prompt starts with
  `<task-notification>`, then `Stop`. The last `Stop` had `background_tasks: []`.
- Approving a permission request sends no event. The next one is the tool's `PostToolUse`,
  when the command ends (about 90 s and 60 s after approval in the two cases seen).
- A turn that failed on authentication sent `StopFailure` and no `Stop`.
- The only `background_tasks` status seen was `running`.
- A `SubagentStop` with `agent_type: ""` and an id that never started follows main turns.
- `Notification` has `notification_type` (`permission_prompt`, `idle_prompt`, `auth_success`)
  and no `agent_id`. `permission_prompt` arrived about 6 s after the request. `idle_prompt`
  arrived 60 s after the final `Stop` and not while subagents ran.

Not observed: foreground subagents, an interrupted or killed subagent (Esc did not reach the
background one), a denied permission, auto permission mode, `background_tasks` with other types.

## Bugs fixed by this work

Cause read in the code; the event sequence confirmed by the test.

1. `SubagentStop` maps to `done`, including the unnamed one: false "Finished" alerts.
2. Subagent tool calls set the pane to `working` and overwrite the activity line.
3. Every `Notification` maps to `needs-input`, so the idle reminder alerts a second time.
4. A report-back prompt shows as `Prompt: <task-notification>`.

## Approaches

Look (chosen: C).

- A, count only: calm, but says nothing about what runs.
- B, one line each: informative, but cards grow and move.
- C, dot row that expands: compact, detail on request. **Chosen by the user.**

Alert timing (chosen: once, when everything is done). Alternatives: on each reply; both.

Data source (builder's call): hooks. Reading transcript files was rejected: private format,
needs file watching.

## Behavior

### Hook mapping (shared, `src/ipc`)

Filtering happens here, because both binaries forward pane states to the phone before the
tracker sees them.

| Event | Result |
|-------|--------|
| `SubagentStart`, `PreToolUse`, `PostToolUse`, `PermissionRequest` or `SubagentStop` with `agent_id` | Subagent update only, no pane state |
| Any other event with `agent_id` | Mapped as without it |
| `SubagentStart` | Subagent started |
| `SubagentStop` | Subagent finished. Ignored when the id is unknown. Never `done` |
| Parent `PostToolUse` for `Agent` | Attach `description` to `agentId` |
| `Stop`, any `subagent` entry in `background_tasks` (any status) | `working`, flagged "main replied", no alert |
| `Stop`, no `subagent` entry | `done` (one alert) |
| `Stop`, field absent (older versions) | `done`, as today |
| `Notification` `idle_prompt` or `auth_success` | Nothing |
| `Notification` other or untyped | `needs-input`, as today |
| `StopFailure` | `needs-input` with the error text; newly registered |
| `UserPromptSubmit` starting `<task-notification>` after leading whitespace | `working`, no activity text |

Other background task types (for example a dev server in a shell) never hold back the alert.

Hook payloads are read up to 8 MiB. A Claude tool, subagent or `Stop` payload that cannot be
read is dropped.

Newly registered events: `SubagentStart`, `PostToolUse`, `PermissionRequest`, `StopFailure`. Update `EVENTS`,
`Claude::events`, `scripts/shims/claude` and the contract fixtures. Users who ran
`petruterm hooks setup claude` must run it again.

`Message` gains an optional compact subagent field (id, type, change, tool text, description,
list of running ids), within the 16 KiB line limit. A subagent-only message has no state, so
each app must read this field before `into_event` discards the message (as `poll.rs` already
does for the session id).

### Tracker (new module under `src/term/agents/`)

Per pane: entries in start order with id, type, description, current tool, start time, last
event time, and status (running, waiting for permission, finished).

- A tool event for an unknown id with a non-empty type creates the entry (hooks can race).
- Events for a finished id are ignored, unless a new `SubagentStart` names it.
- The `Stop` list is authoritative: entries it omits become finished. An entry in it without a
  type is shown as `agent`. The `SubagentStop` list is ignored, since it still names the agent
  that is finishing.
- Up to 32 subagents are tracked per pane.
- Finished entries are removed at the next user prompt (not a report-back) when none is running.
- `SessionStart` and `SessionEnd` clear the list.
- Backup: an unfinished entry silent for 30 minutes expires. An entry waiting for permission
  never expires.

Permission: `PermissionRequest` marks which subagent asked. The pane turns `needs-input` when
the `permission_prompt` notification arrives, and the marked entry shows as waiting. Because
approval sends no event, they clear when the user answers in that pane: Enter, Escape or a digit,
typed on the desktop or sent from the phone. Each answer clears the oldest pending request; the
pane stays `needs-input` while another is pending. A mark also clears on that subagent's next event.
Another subagent's activity does not clear them. The same rule applies to the main session's
`needs-input` raised by a permission prompt. The pane then returns to `working`.

Viewing the pane does not strand a prompt: answering still releases it. Releasing the last
subagent request also releases the prompt, including when the `Stop` list drops it. A release
restarts the card age. A bell or terminal notification during a permission prompt keeps it and
does not alert again.

The phone is told `working` when a prompt is released, and is not told `working` while the
desktop holds one.

The detection sits on the keyboard, input-method and remote input paths, not in
`Terminal::write_input`, which also carries the terminal's own replies. Both binaries use one
shared helper, which must recognize Enter and Escape under the Kitty keyboard protocol too.

While any subagent is running, the stale-`working` rule (120 s) does not turn the pane idle.

### Card (gpui only)

- State word `background` when the main turn has replied and subagents still run. Display only:
  no new `AgentState`; the socket, wgpu and phone see `working`.
- Body in that state: `Waiting for N subagents`.
- Subagent row, only when the list is not empty: one mark per entry (filled dot running, amber
  hollow ring waiting for permission, check finished), at most 6 then `+N`, plus words such as
  `1 of 3 done`, `2 running, 1 needs you`, `3 done`.
- Clicking the row opens or closes it and does not jump to the pane. Right and left arrows do
  the same for the selected card. Nothing opens by itself. The open choice is forgotten when
  the pane's subagent list empties or the pane closes, so a new batch starts closed.
- Expanded, two lines per entry: mark, type, description, age; then the current tool, muted.
- `agents.activity`: `full` shows all; `tool` hides descriptions and tool targets; `off` shows
  type and age only.
- No animation.

## Changes from the mockup (please check)

- The "quiet for 2 minutes" mark is replaced by "waiting for permission". Claude Code reports who
  asked but not when you approve, so the app infers the answer from your keys in that pane.
- Task descriptions are shown. Earlier they appeared unavailable.

## Known limits

- The answer is inferred. Pressing a digit to choose nothing, or typing in the pane while a
  second request is queued, can show `working` while a prompt still waits. The alert has already
  been sent by then.
- Answering by another route (for example a mouse click) leaves the mark until the next event.
- Answers are matched to requests by order, so with several prompts queued the wrong subagent's
  mark may clear first.
- A long command and a stuck one look the same.
- The observed-output fallback is off while subagents run, so a lost finish can leave a card
  working for up to 30 minutes.
- A bell or terminal notification that arrives before the prompt report still alerts twice.
- If a finished subagent never produced a report-back turn, no "Finished" alert would arrive.
  The test showed the turn each time a report was due.
- A report-back turn that fails ends in `StopFailure`: you get `needs-input`, not "Finished".
- The report-back prefix and the unnamed `SubagentStop` are undocumented and may change.

## Constraints and constitution check

| Principle | Check |
|-----------|-------|
| I. Two binaries, one core | Mapping and tracker are shared; drawing is gpui only |
| II. Delegate the terminal engine | Not touched |
| III. Lua config | No new keys |
| IV. Threading | No blocking work; no per-frame animation |
| V. LLM optional | Not touched |
| VI. Stable dependencies | None added |
| VII. Simplicity, module size | New logic and the row renderer go in new files; `attention.rs` and `poll.rs` are already over 400 lines and should not grow beyond wiring |

## Testing

- Unit tests for the mapping table and the tracker, with fixtures reduced from the recorded
  payloads (no paths or prompt text).
- A replay test of the observed sequence: exactly one `done`.
- Manual: two subagents with a permission prompt; check desktop and phone alerts.
- Manual: approve a long command and check that the mark clears on the keypress.
- Manual, to settle what was not observed: kill a background subagent; deny a permission.
- Add a superseding section to `specs/003-agent-activity-cards/contracts/sidebar-agent-card.md`.
- `./scripts/ci-local.sh` passes.

## Left to the builder

Module names, message field layout, spacing and colors within the existing card theme.
