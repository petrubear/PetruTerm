# Implementation Plan: /pmsg Skill

**Branch**: `005-pmsg-skill` | **Date**: 2026-11-07 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/005-pmsg-skill/spec.md`

## Summary

Ship one skill text (`pmsg`) and install it into each supported agent's user-level skills folder from `petruterm hooks setup`, update it on re-run, report it in `hooks status`, and remove it with `hooks remove`. Research (see [research.md](research.md)) found that all four agents (Claude Code, Kiro, Codex, Antigravity) use the same Agent Skills format: a folder holding a `SKILL.md` with `name` and `description` frontmatter, loaded by the agent itself when the description matches (which gives the "agent may use it on its own" behavior) and invocable by the user by name. So the plan is one template, four directories, no per-agent content.

Mechanically: `AgentIntegration` gains two defaulted methods, `skill_dir(home)` and `skill_invocation()`. A new `src/ipc/skill_files.rs` holds the install, remove and status logic for a marked file (the same rules as `agent_setup.rs`: marker, `.petruterm-bak` backup, never touch an unmarked file). `hooks_cli.rs` calls it for every selected integration after (or instead of) the hook-file step. Adding the skill to a fifth agent later is one `skill_dir` implementation.

Two facts to carry into the design: the literal `/pmsg` exists in Claude Code, Kiro and Antigravity, but in Codex skills are invoked as `$pmsg` (or picked with `/skills`); and Antigravity needs `/skills reload` or a new conversation to see a skill added while it runs. Both are surfaced in the setup report instead of hidden.

## Technical Context

**Language/Version**: Rust (edition 2021)

**Primary Dependencies**: existing only (`dirs`, `serde_json` already used by `hooks_cli`). No new crate.

**Storage**: one file per agent, `<skills dir>/pmsg/SKILL.md`, created and owned by PetruTerm (marker line `petruterm-managed`). Backup `SKILL.md.petruterm-bak` before an update. Nothing else is stored or logged.

**Testing**: `cargo test`: unit tests for the skill file logic on a temp dir (create, identical, update with backup, unmarked left alone, remove only marked, empty folder cleanup, dry run, unreadable); a template test (frontmatter `name` equals folder name, `description` present and under 1024 characters, marker present, mentions `petruterm msg`, `--no-reply`, stdin form); extension of `tests/hooks_setup.rs` for `setup`, twice, `remove`, `status`, selectors, missing binaries. Manual quickstart with real agents.

**Target Platform**: macOS; both binaries compile the shared code (`src/ipc`); the CLI runs from either.

**Project Type**: desktop app (two binaries, one shared core); this feature touches only the CLI side.

**Performance Goals**: not applicable beyond "setup finishes instantly"; no runtime cost in the app.

**Constraints**: never modify or delete a file without the marker; every agent's report line independent (one failure does not stop the others, exit 1 like hooks); `src/ipc/hooks_cli.rs` is at 362 lines, so new logic goes to a new file and `hooks_cli.rs` only gains a few lines (400-line module rule); the same skill text for every agent.

**Scale/Scope**: 4 agents, 1 template, 1 new source file, small edits in 6 existing files.

## Constitution Check

*GATE: passes before research; re-checked after design (still passes).*

| Principle | Result |
|-----------|--------|
| I. Two binaries, one core | Pass. All code is in `src/ipc` (shared); no chrome code. |
| II. Terminal engine | N/A. |
| III. Lua config | Pass. No new option: the install targets are fixed per agent (as for hook files). The only config-like input is the environment (`KIRO_HOME`, already honored for Kiro's hook file). |
| IV. Threading | Pass. A short synchronous CLI command; nothing on the UI thread. |
| V. LLM optional | N/A. |
| VI. Stable deps | Pass. No dependency changes. |
| VII. Simplicity, module size | Pass. One template, one new module (about 200 lines with tests), defaulted trait methods, no speculative abstraction. `hooks_cli.rs` grows by a handful of lines and stays under 400. |

## Project Structure

### Documentation (this feature)

```text
specs/005-pmsg-skill/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── pmsg-skill.md
│   └── hooks-skill-cli.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
config/default/agent-messaging/
└── pmsg-skill.md          # NEW: the single skill template (frontmatter + body + marker)
src/ipc/
├── skill_files.rs         # NEW: install/remove/status for one marked skill file, backup, dry run
├── integrations/
│   ├── mod.rs             # + defaulted `skill_dir(home)` and `skill_invocation()`; claude gets `binaries()`
│   ├── claude.rs          # + skill_dir (~/.claude/skills/pmsg)
│   ├── kiro.rs            # + skill_dir (KIRO_HOME or ~/.kiro, /skills/pmsg)
│   ├── codex.rs           # + skill_dir (~/.agents/skills/pmsg), skill_invocation "$pmsg"
│   └── agy.rs             # + skill_dir (~/.gemini/config/skills/pmsg), reload note
├── hooks_cli.rs           # selection no longer requires a hook file; calls skill_files per integration
└── cli.rs                 # `hooks setup claude` also installs the Claude skill
tests/hooks_setup.rs       # + skill cases
README.md, CHANGELOG.md, SYSTEM_MAP.md
```

**Structure Decision**: extend the spec 004 integration trait and the existing `hooks` command instead of adding a new command or a second registry. The skill is one more thing an integration knows how to install.

## Complexity Tracking

No constitution violations to justify.
