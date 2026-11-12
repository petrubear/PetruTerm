# Feature Specification: /pmsg Skill

**Feature Branch**: `005-pmsg-skill`

**Created**: 2026-11-07

**Status**: Draft

**Input**: User description: "now i need a skill named "/pmsg" that tells the agent to use 'petruterm msg' to contact other agents. the skill should be installed/updated when i run petruterm hooks setup"

## Background

- Agents can already message each other with `petruterm msg <name> <text>` (spec 002). Today the only instructions an agent gets about it are the standing skill `petruterm-messaging` (installed by `petruterm agents setup`), which explains how to *answer* an incoming message and mentions sending as a side note.
- Nothing lets the user say, in one short command, "contact that other agent". They have to describe the `petruterm msg` command in prose each time, and an agent that has not read the standing skill may not know it exists.
- `petruterm hooks setup` is the one command the user already runs to prepare their agents (spec 004). It installs hook files for Kiro, Codex and Antigravity, skips an agent that is not installed on the machine, and reports one line per agent. Claude Code needs no hook file (its shim injects hooks at launch), so today it has no install step at all.
- The goal is agents chatting with each other: whichever agents the user has installed (Claude Code, Kiro, Codex, Antigravity) should all know `/pmsg`, so any of them can start a conversation with any other.

## Clarifications

### Session 2026-11-07

- Q: Who can start a `/pmsg` conversation? → A: You or the agent. The user can type `/pmsg`, and the agent may also use it on its own when it needs another agent's help or the user asked it to coordinate; it must report each send to the user.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - `/pmsg` contacts another agent, from any agent (Priority: P1)

As a user running several agents in PetruTerm, I type `/pmsg` in any agent's prompt (Claude Code, Kiro, Codex or Antigravity), followed by who to contact and what to say, and that agent contacts the other agent with `petruterm msg` and tells me what happened. The same skill text works in every agent, so agents can talk to each other in any direction.

**Why this priority**: This is the whole feature: a short, memorable way to have one agent talk to another without explaining the mechanism every time.

**Independent Test**: With two agents running (`Claude1` and `Kiro1`) and `Kiro1` accepting messages, type `/pmsg Kiro1 what are you working on?` in `Claude1`. `Claude1` runs `petruterm msg Kiro1 "..."` itself and reports whether it was delivered. Repeat from `Kiro1` to `Claude1`, and with `Codex1` and `Agy1`: every installed agent can send to every other.

**Acceptance Scenarios**:

1. **Given** `/pmsg Kiro1 <text>`, **When** the agent runs it, **Then** it sends `<text>` to `Kiro1` with `petruterm msg` (running the command itself, not just printing it) and tells the user the one-line result.
2. **Given** `/pmsg` with a name and a task that is not literal text (for example "ask Kiro1 to review src/a.rs"), **When** the agent runs it, **Then** it composes a short, self-contained message for the other agent and sends it.
3. **Given** `/pmsg` with no name or no text, **When** the agent runs it, **Then** it asks the user for what is missing instead of guessing a target.
4. **Given** the user does not know the name of the target, **When** they use `/pmsg` without one, **Then** the agent points them to the names in the Agents list rather than inventing one.
5. **Given** the command reports that the target is unknown, is not accepting messages, or the sender is rate limited, **When** the agent reads the line, **Then** it relays the reason in plain words and says what the user can do (for example turn on "Accept messages" for the target from the Agents list), without retrying in a loop.
6. **Given** the user does not want a reply, **When** they say so (for example "just tell it", "no reply needed"), **Then** the agent sends with the no-reply option.

---

### User Story 2 - `hooks setup` installs and updates the skill for every installed agent (Priority: P1)

As a user, when I run `petruterm hooks setup`, the `/pmsg` skill is installed for every supported agent that is installed on my machine, as part of the same step, and running it again after an update refreshes it, so I never install or maintain it by hand.

**Why this priority**: The skill is only useful if it is there, and the user explicitly wants `hooks setup` to be the single setup step.

**Independent Test**: On a machine without the skill, run `petruterm hooks setup`, then start each installed agent and type `/pmsg`: it is offered and works in each. Run `hooks setup` again with a newer app version: the skill content is updated everywhere, a user-edited copy is not overwritten silently.

**Acceptance Scenarios**:

1. **Given** no `/pmsg` skill and several agents installed, **When** the user runs `petruterm hooks setup` (no agent, or `all`), **Then** the skill is created for each installed supported agent and the report has one line per agent saying so.
   1a. **Given** an agent that is not installed on the machine, **When** `hooks setup` runs, **Then** nothing is created for it and the report says it was skipped because it is not installed.
2. **Given** an installed `/pmsg` skill created by PetruTerm with older content, **When** `hooks setup` runs, **Then** it is updated to the current content and the previous copy is kept as a `.petruterm-bak` backup, like the hook files.
3. **Given** the installed skill already matches, **When** `hooks setup` runs, **Then** the report says it is already installed and nothing is written.
4. **Given** a `/pmsg` skill the user wrote themselves (not created by PetruTerm), **When** `hooks setup` runs, **Then** it is left untouched and the report says it was skipped and why.
5. **Given** `--dry-run`, **When** `hooks setup` runs, **Then** it reports what would be installed or updated and writes nothing.
6. **Given** an agent selector (`claude`, `kiro`, `codex` or `agy`), **When** `hooks setup <agent>` runs, **Then** only that agent's hooks and `/pmsg` skill are installed or updated; the others are left alone.
7. **Given** `petruterm hooks status`, **When** it runs, **Then** it reports, per agent, whether the `/pmsg` skill is installed, outdated, or missing, next to the agent's hook state.
8. **Given** an agent is installed after `hooks setup` was run, **When** the user runs `hooks setup` again, **Then** the skill is added for it.

---

### User Story 3 - `hooks remove` takes it away cleanly (Priority: P2)

As a user, when I run `petruterm hooks remove`, the `/pmsg` skills that PetruTerm created are removed from every agent, and nothing else is.

**Why this priority**: Matches the existing promise that setup is reversible and never touches the user's own files.

**Independent Test**: Run `hooks setup` then `hooks remove`: every skill is gone and its folder is removed if empty. With a hand-written `/pmsg` skill present for an agent, `hooks remove` leaves that one alone.

**Acceptance Scenarios**:

1. **Given** skills created by PetruTerm, **When** `hooks remove` (no agent, `all`, or one agent) runs, **Then** those for the selected agents are deleted and the report says so per agent.
2. **Given** a `/pmsg` skill not created by PetruTerm, **When** `hooks remove` runs, **Then** it is not touched.
3. **Given** `--dry-run`, **When** `hooks remove` runs, **Then** it reports what would be removed and removes nothing.

---

### User Story 1b - An agent asks another agent for help on its own (Priority: P1)

As a user, I let my agents coordinate: when an agent decides it needs another agent's help (or I asked it to work with another agent), it uses `/pmsg` by itself, without me typing the command, and I can see every message it sent.

**Why this priority**: It is the point of the feature (agents chatting between themselves), and it is the part that needs guard rails.

**Independent Test**: Tell `Claude1`: "ask Kiro1 to check the failing test and tell me what it says". `Claude1` sends the request with `petruterm msg` without any `/pmsg` typed, says in its reply that it did and to whom, and `Kiro1` receives it.

**Acceptance Scenarios**:

1. **Given** the user asked an agent to coordinate with another, **When** the agent sends a message, **Then** it uses `petruterm msg` itself and tells the user the target and a short summary of what it sent.
2. **Given** an agent that was not asked to coordinate and has no need of another agent, **When** it works, **Then** it does not message anyone.
3. **Given** an exchange between two agents without progress after a few messages, **When** the agent decides what to do next, **Then** it stops and asks the user, instead of continuing the exchange.
4. **Given** an agent received a message from another agent, **When** it acts on it, **Then** it does not start new conversations with third agents unless the user asked it to.

---

### Edge Cases

- The agent running `/pmsg` has no name yet: the message cannot be answered, so the agent says so, and suggests naming itself from the Agents list (right-click, Rename) when a reply is wanted.
- The target is the agent itself: the agent says it cannot message itself.
- The message text contains quotes, newlines or `$`: the agent sends it without the shell altering it (long or multi-line text goes on stdin).
- The text came from a message another agent sent (not from the user): the agent does not forward it onward on its own, to avoid agents relaying instructions to each other in a loop.
- The agent's folder for skills or commands does not exist yet: it is created, but only when the agent itself is installed.
- An agent has no way to offer a user-invocable `/pmsg` (its mechanism is not available in the installed version): the report says so for that agent and the others still install; the instruction text is still delivered in the closest standing form that agent supports.
- The home directory cannot be found or the folder is not writable: `hooks setup` reports the failure for that item and continues with the others, with a non-zero exit like the other targets.
- The standing `petruterm-messaging` skill or Kiro steering file is installed too: both coexist; `/pmsg` is the one the user invokes, the standing one tells the agent how to answer.
- The skill is removed or never installed and the user types `/pmsg`: the agent reports an unknown command, which is the existing, expected behavior.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A skill named `pmsg` MUST be invocable as `/pmsg` in every supported agent (Claude Code, Kiro, Codex, Antigravity), with the target agent name and the message (or the task) as its arguments.
- **FR-002**: The skill MUST instruct the agent to run `petruterm msg` itself and report the command's one-line result to the user.
- **FR-003**: The skill MUST instruct the agent to ask the user when the target name or the content is missing, and never to invent a target.
- **FR-004**: The skill MUST tell the agent how to pass long or multi-line text safely (stdin form) and to use the no-reply option when the user wants none.
- **FR-005**: The skill MUST tell the agent how to explain the failure outcomes (unknown name, target not accepting messages, rate limit, no sender name) and not to retry in a loop.
- **FR-006**: The skill MUST tell the agent not to forward the text of a message it received from another agent as a new message, and not to start conversations with third agents because of such a message, unless the user asked for it.
- **FR-006a**: The skill MUST be usable by the agent on its own initiative (not only when the user types `/pmsg`), where the agent supports it, and MUST tell the agent to use it only when it needs another agent's help or the user asked it to coordinate.
- **FR-006b**: The skill MUST tell the agent to report to the user every message it sends on its own: the target and a short summary.
- **FR-006c**: The skill MUST tell the agent to stop and ask the user after a few messages back and forth without progress.
- **FR-007**: `petruterm hooks setup` with no selector or `all` MUST install the skill for every supported agent that is installed on the machine, and with an agent selector for that agent only, creating folders when needed. An agent that is not installed MUST be skipped with a report line.
- **FR-007a**: The skill text MUST be the same for every agent, apart from what each agent's format requires, so behavior does not differ by agent.
- **FR-007b**: Support for a new agent MUST be added by implementing the agent's integration, not by changing the setup command (same rule as spec 004).
- **FR-008**: The installed file MUST carry a marker identifying it as created by PetruTerm. `hooks setup` MUST update a marked file whose content differs (keeping a `.petruterm-bak` backup), report "already installed" when identical, and leave an unmarked file untouched with a message.
- **FR-009**: `hooks setup <agent>` MUST NOT install or change another agent's skill or hooks.
- **FR-010**: `petruterm hooks remove` (no selector, `all`, or one agent) MUST delete only marked skill files of the selected agents and their folders when empty, and MUST leave an unmarked one alone.
- **FR-011**: `--dry-run` MUST apply to the skill on both `setup` and `remove`: report only, write nothing.
- **FR-012**: `petruterm hooks status` MUST report, per agent, the skill as installed, outdated, missing, or not applicable (agent not installed).
- **FR-013**: A failure on one agent's skill (unreadable or unwritable location) MUST be reported without stopping the other agents, and MUST yield a non-zero exit code, consistent with the other targets.
- **FR-014**: Installing the skill MUST NOT change the standing `petruterm-messaging` skill, the Kiro steering file or `petruterm agents setup`/`remove`.
- **FR-015**: The skill text MUST be shipped with the app, so updating the app and re-running `hooks setup` is the only way it changes.

### Key Entities

- **`/pmsg` skill**: a short instruction file per agent, named `pmsg`, owned by PetruTerm (marked), whose arguments are a target agent name and a message or task.
- **Install report line**: one line per agent in the `hooks setup|remove|status` output (installed, updated, already installed, skipped, not installed, removed, failed), the same shape as the hook lines.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After one `petruterm hooks setup`, `/pmsg <name> <text>` works in every installed supported agent with no other step, and the message reaches the target in 100% of the tries where the target accepts messages.
- **SC-001a**: With N installed agents, all N x (N-1) sender/target pairs can be exercised with `/pmsg`.
- **SC-002**: Running `hooks setup` twice in a row writes nothing the second time, and every report line says "already installed".
- **SC-003**: Across `setup`, `remove` and `status` runs, a skill file the user wrote is never modified or deleted (0 occurrences).
- **SC-004**: After `hooks setup` then `hooks remove`, no `pmsg` file or empty folder created by PetruTerm remains for any agent.
- **SC-005**: When `/pmsg` is given a missing or unknown target, the user gets a clear, actionable explanation in the agent's reply on the first attempt (no repeated sends).

## Assumptions

- "Supported agent" means an agent with an integration under spec 004: Claude Code, Kiro, Codex, Antigravity. Copilot is detected in the Agents list but has no integration, so it is out of scope until it gets one.
- "Installed on the machine" is decided the same way `hooks setup` already decides it for hook files (the agent's program is found on the user's PATH or standard locations).
- Each agent offers its own way to define a user-invocable command or skill (a skills folder, custom prompts, steering or a similar file). Which mechanism each agent uses, and where its file goes, is settled in the plan's research step, because the details are vendor-specific and not all verified yet. Where an agent cannot offer a slash command, the spec's edge case applies.
- The skill is installed in each agent's user-level location, so it applies to every project.
- Claude Code becomes a selectable target of `hooks setup|remove|status` named `claude`; the existing handling for the shim stays as it is.
- The skill uses the same ownership marker and backup convention as `agents setup` and the hook files.
- The `petruterm` command is on the agent's PATH inside PetruTerm panes (already true for agent messaging).
- Agent-initiated sends are bounded by spec 002's rules (opt-in "Accept messages", 10 messages per minute per sender and target, 10 per conversation) in addition to the guidance in the skill text; the skill text is guidance, the limits are the enforcement.
- Sending still follows spec 002's rules (opt-in "Accept messages", rate limits, sender verified from the process); this feature adds a convenient entry point, not a new permission.
