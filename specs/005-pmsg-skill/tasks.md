---

description: "Task list for the /pmsg skill"
---

# Tasks: /pmsg Skill

**Input**: Design documents from `/specs/005-pmsg-skill/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md. Builds on `specs/004-agent-integrations` (the `AgentIntegration` trait, `hooks setup|remove|status`, `hook_files`) and `specs/002-agent-messaging` (`petruterm msg`, the answer skill in `src/ipc/agent_setup.rs`).

**Tests**: Included: unit tests for the skill file logic and the template, and CLI cases in `tests/hooks_setup.rs`. Real agents are validated through `quickstart.md` step 6.

**Organization**: Grouped by user story. The trait methods and the skill file module come first because every story uses them.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1, US1B, US2, US3 from spec.md (US1B is "User Story 1b", an agent asks another agent for help on its own)

## Conventions

- Single crate; agent knowledge only in `src/ipc/integrations/<agent>.rs`; the shared install logic in `src/ipc/skill_files.rs`. No per-agent skill text.
- A file without the marker `petruterm-managed` is never written, moved or deleted (contracts/hooks-skill-cli.md). Backups are `SKILL.md.petruterm-bak`.
- Before editing a file read it; before changing a function grep its callers (AGENTS.md). Files stay under 400 lines (`src/ipc/hooks_cli.rs` is at 362: new logic goes to `skill_files.rs`, `hooks_cli.rs` gets only the glue).
- Items only one binary uses need `#[allow(dead_code)]` like their siblings so both binaries compile warning-free.
- Verify with `./scripts/ci-local.sh` (`RUSTFLAGS=-D warnings`; needs the Metal toolchain). `cargo test --lib <filter>` and `cargo test --test hooks_setup` work on a cached build without it.

---

## Phase 1: Setup

- [X] T001 Create `src/ipc/skill_files.rs` (module doc only: what it owns and a pointer to `specs/005-pmsg-skill/contracts/hooks-skill-cli.md`) and add `pub mod skill_files;` next to the other declarations in `src/ipc/mod.rs`

---

## Phase 2: Foundational (blocks every user story)

- [X] T002 In `src/ipc/integrations/mod.rs` add to `AgentIntegration` three defaulted methods: `skill_dir(&self, _home: &Path) -> Option<PathBuf>` (None), `skill_invocation(&self) -> &'static str` ("/pmsg") and `skill_note(&self) -> Option<&'static str>` (None); document them next to the others and add a step "also implement `skill_dir`" to the "Adding an agent" list in the module doc
- [X] T003 [P] `src/ipc/integrations/claude.rs`: add `binaries()` returning `&["claude"]` and `skill_dir` = `<home>/.claude/skills`
- [X] T004 [P] `src/ipc/integrations/kiro.rs`: `skill_dir` = `$KIRO_HOME` or `<home>/.kiro`, then `skills` (same base as its `hook_file`; reuse that code, do not duplicate it)
- [X] T005 [P] `src/ipc/integrations/codex.rs`: `skill_dir` = `<home>/.agents/skills`; `skill_invocation` = "$pmsg"; `skill_note` = "invoke it as $pmsg, or pick it with /skills"
- [X] T006 [P] `src/ipc/integrations/agy.rs`: `skill_dir` = `<home>/.gemini/config/skills`; `skill_note` = "run /skills reload (or start a new conversation) to see it"
- [X] T007 In `src/ipc/skill_files.rs` implement the shared logic from data-model.md / contracts/hooks-skill-cli.md: `pub const MARKER: &str = "petruterm-managed"`, `pub enum SkillState { Missing, Installed, Outdated, Foreign, Unreadable }`, `pub fn state(path: &Path, template: &str) -> SkillState`, `pub fn install(path: &Path, template: &str, dry_run: bool) -> Result<String, String>` (create folder, identical = "already installed", marked and different = copy to `.petruterm-bak` then rewrite, foreign = `Ok` message "exists and is not managed by petruterm; leaving it alone"), `pub fn remove(path: &Path, dry_run: bool) -> Result<String, String>` (delete only a marked file, delete our marked backup, delete the `pmsg` folder only if empty and named `pmsg`), and `pub fn status(path: &Path, template: &str) -> &'static str`; dry run reports "would ..." and writes nothing
- [X] T008 Unit tests in `src/ipc/skill_files.rs` on a `mktemp`-style temp dir (the crate's existing tempdir helper, as in `agent_setup.rs` tests): create when missing (folder created), identical is a no-op (mtime unchanged), marked-and-different is updated with a backup holding the old text, foreign file untouched by install and remove, remove deletes the file, our backup and the empty folder but keeps a folder that holds other files, dry run writes and deletes nothing for both operations, an unreadable path (a directory where the file should be) returns `Err` and `status` says `unreadable`

**Checkpoint**: `cargo test --lib skill_files` passes.

---

## Phase 3: User Story 1 - `/pmsg` contacts another agent (Priority: P1)

**Goal**: One skill text that makes any agent send with `petruterm msg` and report the result.

**Independent Test**: `cargo test --lib pmsg` passes; installing the file into any agent (US2) and typing the command works (quickstart step 6).

- [X] T009 [US1] Create `config/default/agent-messaging/pmsg-skill.md` exactly per `contracts/pmsg-skill.md`: frontmatter with `name: pmsg` and a `description` of at most 1024 characters that says when to use it (the user types the command; the user asks to contact, ask, tell or coordinate with another agent; the agent needs another agent's help), then the marker line, then a body covering rules 1 to 5 and 9 to 11 of the contract (command form and stdin form, run it yourself, ask when the target or content is missing and point to the Agents list, compose a self-contained message for a task, `--no-reply`, explain failure lines without retrying, do not message yourself, no placeholders, no agent-specific text)
- [X] T010 [US1] In `src/ipc/skill_files.rs` add `pub const PMSG_TEMPLATE: &str = include_str!("../../config/default/agent-messaging/pmsg-skill.md");` with `#[allow(dead_code)]` only if a binary does not use it, and a `pmsg_template` test module asserting: starts with `---`; frontmatter `name` is `pmsg`; `description` present and at most 1024 characters; contains the marker; contains `petruterm msg`, `--no-reply` and the stdin form (`<<'EOF'` or ` - `); does not contain `$ARGUMENTS`, `$1`, `allowed-tools` or any agent name used as a condition (`Claude Code`, `Kiro`, `Codex`, `Antigravity`)

**Checkpoint**: `cargo test --lib pmsg` passes.

---

## Phase 4: User Story 1B - An agent asks another agent for help on its own (Priority: P1)

**Goal**: The same text makes autonomous use safe: only when needed or asked, always reported, no relaying, bounded exchanges.

**Independent Test**: template assertions below pass; quickstart step 6 (sends on its own and reports; stops after a few messages).

- [X] T011 [US1B] In `config/default/agent-messaging/pmsg-skill.md` add the rules 6 to 8 of `contracts/pmsg-skill.md`: use it on your own only when you need another agent's help or the user asked you to coordinate; tell the user the target and a short summary of every message you send on your own; do not forward a message you received or start conversations with third agents because of it unless the user asked; after a few messages back and forth without progress, stop and ask the user. Keep the `description` aligned (mentions both uses) and under 1024 characters
- [X] T012 [US1B] Extend the `pmsg_template` tests in `src/ipc/skill_files.rs` with one assertion per rule of T011 (case-insensitive substring checks on stable phrases such as "on your own", "tell the user", "third", "stop and ask"); keep the phrases in the template stable and short

**Checkpoint**: `cargo test --lib pmsg` passes with the new assertions.

---

## Phase 5: User Story 2 - `hooks setup` installs and updates the skill for every installed agent (Priority: P1) MVP

**Goal**: `petruterm hooks setup` puts the skill in each installed agent's folder, updates it, and `status` reports it.

**Independent Test**: `cargo test --test hooks_setup` passes; quickstart steps 2 to 5.

- [X] T013 [US2] In `src/ipc/hooks_cli.rs` change the selection so an integration counts when it has a `hook_file` **or** a `skill_dir`; keep the existing hook step only for integrations with a `hook_file` (output and exit codes unchanged); after it, for every selected integration with a `skill_dir` and subcommand `setup`: if `binary_found(i.binaries(), &env.path_dirs)` is false print `<id>: pmsg skill skipped, <binaries> not found on PATH`, else call `skill_files::install(&dir.join("pmsg/SKILL.md"), PMSG_TEMPLATE, dry_run)`, print `<id>: pmsg skill <result>` (add `; use <skill_invocation()>` on create/update) and the `skill_note()` as `  note: ...` after a create or update; an `Err` prints the same line shape and sets the exit code to 1 without stopping the other integrations. Put the formatting in a helper in `skill_files.rs` (`pub fn report_install(...)`) so `hooks_cli.rs` only grows by a few lines
- [X] T014 [US2] In `src/ipc/hooks_cli.rs` `status`: add one line per integration with a `skill_dir`: `<id>: pmsg skill <skill_files::status(...)>`, with `agent not installed` when the state is missing and the binary is not found. Update the `USAGE` constant to include `claude`
- [X] T015 [US2] Selector `claude` in `src/ipc/hooks_cli.rs`: replace the "nothing to install here" branch so `claude` selects only the skill step (the Claude settings hooks remain handled by `hooks()` in `src/ipc/cli.rs`)
- [X] T016 [US2] In `src/ipc/cli.rs` `hooks()`: after `setup(&args[1..])` succeeds for `hooks setup claude`, also run the skill step for Claude by delegating to `hooks_cli` (reuse the same `Env` and respect `--dry-run`; `--settings PATH` still only moves the settings file) and merge the exit codes (non-zero if either failed); update the usage text
- [X] T017 [US2] Extend `tests/hooks_setup.rs` (reuse its `Fixture`): `setup` creates `pmsg/SKILL.md` under the right folder for each fake-installed agent (claude, kiro-cli, codex, agy), content equals `PMSG_TEMPLATE`; an agent whose binary is missing gets a `skipped` line and no folder; a second `setup` prints `already installed` for each and changes no mtime; after editing a managed file `setup` restores it and leaves the `.petruterm-bak` with the edit; a foreign `pmsg/SKILL.md` (no marker) is untouched and reported, exit 0; `--dry-run` creates nothing; `setup kiro` touches only Kiro's hook file and skill; `setup claude` installs the Claude skill and the settings hooks; Codex output contains `$pmsg`, agy output contains `/skills reload`; one unwritable folder makes the exit code 1 while the others install; `status` prints `installed`, `outdated`, `missing` and `agent not installed` in the right cases

**Checkpoint**: `cargo test --test hooks_setup` passes; User Stories 1, 1B and 2 deliver the full feature with `remove` still missing.

---

## Phase 6: User Story 3 - `hooks remove` takes it away cleanly (Priority: P2)

**Goal**: `petruterm hooks remove` deletes only skills PetruTerm created.

**Independent Test**: `setup` then `remove` leaves nothing of ours; a foreign skill survives (tests below).

- [X] T018 [US3] In `src/ipc/hooks_cli.rs` `remove`: for every selected integration with a `skill_dir` call `skill_files::remove(...)` (also when the agent's binary is no longer on PATH), print `<id>: pmsg skill <result>`, `Err` sets exit code 1; `--dry-run` reports "would remove". Selector `claude` removes only the skill (the Claude settings hooks have no remove command today, unchanged)
- [X] T019 [US3] Extend `tests/hooks_setup.rs`: `setup` then `remove` leaves no `pmsg` folder or backup for any agent and the users' own entries in the hook files are restored as before; a foreign `pmsg/SKILL.md` and a `pmsg` folder with an extra file survive `remove`; `remove --dry-run` deletes nothing; `remove` on a machine with nothing installed prints `nothing to remove` per agent and exits 0; `remove kiro` leaves the other agents' skills

**Checkpoint**: `cargo test --test hooks_setup` passes.

---

## Phase 7: Polish & Cross-Cutting

- [X] T020 [P] Document in `README.md`: a line in the agent messaging section about `/pmsg` (Codex: `$pmsg`), that `petruterm hooks setup` installs and updates it for every installed agent and `hooks remove` removes it, and the `claude` selector; update the agent integrations bullet that lists selectors
- [X] T021 [P] `.context/architecture/SYSTEM_MAP.md`: add `skill_files.rs` and the trait's skill methods under the ipc section; `.context/core/SESSION_STATE.md`: handoff note for this feature
- [ ] T022 Run `./scripts/ci-local.sh` (check, test, clippy, fmt, audit under `RUSTFLAGS=-D warnings`) and fix findings; confirm `src/ipc/hooks_cli.rs` is still under 400 lines
- [ ] T023 Manual validation with real agents (`quickstart.md` step 6): for Claude Code, Kiro, Codex and `agy` record in `specs/005-pmsg-skill/research.md` whether the skill was found at the planned path, how it is invoked, whether text after the command reached the model, and whether the agent sent on its own and reported it; if the Codex path or any invocation differs from the plan, fix `skill_dir` / `skill_invocation` / the README and rerun T017

---

## Dependencies & Execution Order

- Phase 1 -> Phase 2. T002 blocks T003 to T006 and T013. T007 blocks T008, T010 and T013. T003 to T006 are independent files.
- US1 (T009, T010) needs T007 only for the constant's home; the template file itself has no dependency. US1B edits the same template after T009. US2 needs Phases 2 and 3 (the template) and T013 to T016 in order (all in `hooks_cli.rs` / `cli.rs`). US3 needs T013's selection change and T007's `remove`.
- Phase 7 after all stories; T023 last.

## Parallel Example

```text
After T002 and T007:  T003, T004, T005, T006 (four integration files)
Alongside Phase 5:    T009 -> T011 (template text) while T013 to T016 are written
Polish:               T020 and T021
```

## Implementation Strategy

- **MVP**: Phases 1 to 5. After T017 the user can run `petruterm hooks setup` and have `/pmsg` in every installed agent, updated on re-run, with `status`. `remove` (US3) follows.
- **Order of risk**: T023 (real agents) can change paths and invocations, so do a first manual check right after T017 on Claude Code and one other agent before polishing docs.
