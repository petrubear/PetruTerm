# Research: /pmsg Skill

Researched 2026-11-07 from the vendors' own documentation. Items marked **UNVERIFIED** must be checked in a real session (quickstart step 6) and the result written back here.

## R1. Do the four agents have a user-invocable skill with the same format?

**Decision**: Yes. Use the Agent Skills layout for all four: `<skills dir>/pmsg/SKILL.md`, YAML frontmatter with `name` (equal to the folder name, lowercase) and `description`, then Markdown instructions. One template, no per-agent content.

**Evidence**:

| Agent | User-level directory | User invocation | Arguments | Agent can load it by itself |
|---|---|---|---|---|
| Claude Code | `~/.claude/skills/pmsg/SKILL.md` | `/pmsg ...` | `$ARGUMENTS`; when the body has no placeholder, `ARGUMENTS: <text>` is appended | Yes, by `description` (off only with `disable-model-invocation: true`) |
| Kiro (CLI and IDE) | `~/.kiro/skills/pmsg/SKILL.md` (`KIRO_HOME` honored by our hook file, so we honor it too) | `/pmsg ...` | text after the name is passed to the agent as extra context | Yes, by `description`; no documented way to turn it off |
| Codex | `$HOME/.agents/skills/pmsg/SKILL.md` (official page); some third-party pages say `~/.codex/skills` | `$pmsg ...` or pick with `/skills`; **no `/name` form documented** | not documented | Yes by default; off with `agents/openai.yaml` `allow_implicit_invocation: false` |
| Antigravity (`agy`) | `~/.gemini/config/skills/pmsg/SKILL.md` (shared with the Antigravity App; the CLI also reads `~/.gemini/antigravity-cli/skills/` and `~/.gemini/skills/`) | `/pmsg ...` (each skill becomes a slash command); after adding one while the CLI runs: `/skills reload` or a new conversation | not documented | Yes, by `description` |

Sources: Claude Code skills docs (code.claude.com/docs/en/skills), Kiro skills docs (kiro.dev/docs/skills), Codex "build skills" docs (learn.chatgpt.com/docs/build-skills), Antigravity skills docs (antigravity.google/docs/skills).

**Rationale**: the same file works everywhere, which keeps FR-007a (same text for every agent) and makes FR-006a (agent may use it on its own) true without extra configuration: all four load a skill when its `description` matches, and none of them is told to disable that.

**Alternatives considered**:
- Per-agent formats (Codex custom prompts `~/.codex/prompts/*.md` with `/prompts:pmsg`): rejected, the docs mark custom prompts deprecated in favor of skills.
- Kiro steering file with manual inclusion: rejected, a skill gives a real `/pmsg` and Kiro's standing steering file already exists for answering.
- Antigravity plugins: rejected, heavier than a skill for one file.

## R2. How are arguments passed, given only Claude documents it?

**Decision**: the body never uses a placeholder. It says "the text after the command (or what the user asked) names the target agent and what to tell it". Claude appends `ARGUMENTS: <text>` when no placeholder exists; Kiro passes the text as context; for Codex and Antigravity the user's turn contains the text anyway.

**Rationale**: placeholders (`$ARGUMENTS`, `$1`) are Claude-specific and would show up literally elsewhere. Natural-language instructions work in every agent.

**UNVERIFIED**: that Antigravity and Codex include the text typed after the command in the model's turn. If one does not, the skill still works when invoked by the agent from a normal request (the primary use), and the user can write the request as a sentence.

## R3. Pre-approve the command with `allowed-tools`?

**Decision**: no. The frontmatter has only `name` and `description`.

**Rationale**: Claude supports `allowed-tools: Bash(petruterm msg *)` for the turn that invokes the skill, but it is Claude-only, would make agent-initiated sends skip the permission prompt, and Kiro's frontmatter list (`name`, `description`, `license`, `compatibility`, `metadata`) does not include it. The user keeps control through their own permission settings and, for agent-initiated sends, through the "Accept messages" opt-in and rate limits of spec 002.

**Alternative**: add `allowed-tools` for Claude only if the permission prompt turns out to be annoying in practice. That would be a follow-up with its own decision.

## R4. When is an agent "installed"?

**Decision**: reuse `hooks_cli::binary_found(binaries, PATH)` already used for hook files. Binaries: `claude`; `kiro-cli` or `kiro`; `codex`; `agy`. Claude gets `binaries()` (it had none because it has no hook file).

**Rationale**: one definition of "installed" for both hooks and skills (spec FR-007). A skill folder is created only when the binary is found.

## R5. Which Claude path does `hooks setup claude` keep?

**Decision**: `hooks setup claude` keeps editing `~/.claude/settings.json` (explicit opt-in used by people who do not use the shim, `--settings PATH` unchanged) and now also installs the Claude skill. `hooks setup` / `all` installs the Claude skill only, because Claude's hooks arrive through the shim.

**Rationale**: no change to what `hooks setup claude` did, only an addition; `all` stays free of edits to Claude's settings file, as spec 004 decided.

## R6. Ownership, update and removal

**Decision**: same rules as `agent_setup.rs`, moved into `skill_files.rs`: a file containing `petruterm-managed` is ours; identical content means "already installed"; different content in a marked file is replaced after copying it to `SKILL.md.petruterm-bak`; a file without the marker is never touched (reported as skipped, exit 0, not an error, since it is the user's choice); `remove` deletes only marked files and the `pmsg` folder when empty and drops our backup.

**Rationale**: the behavior users already know from `agents setup` and the hook files. The unmarked case is not a failure: the user may have written their own `pmsg`.

**Alternatives considered**: sharing code with `agent_setup.rs` by refactoring it: rejected for now (touching a working spec 002 file for a few helper lines); the helpers are small and the duplication is two functions. Revisit if a third caller appears.

## R7. Safety of the skill text

**Decision**: the body states the rules from the spec as short imperatives: run the command yourself; ask the user when target or content is missing; report each message you send on your own; do not forward a received message or start conversations with third agents because of it; stop and ask after a few messages without progress; explain the failure line, never retry in a loop; use stdin for long text; `--no-reply` when no answer is wanted.

**Rationale**: guidance reduces loops; enforcement stays in the app (sender verification, opt-in, rate limits from spec 002).

## Open items (verify in the quickstart)

1. Codex user skills path: `$HOME/.agents/skills` (official) versus `~/.codex/skills` (third parties). If the official path does not load the skill in the installed version, switch `skill_dir` and record it here.
2. Antigravity: the skill appears as `/pmsg` in the CLI after `/skills reload`; text after the command reaches the model.
3. Kiro: custom agents do not load skills unless `skill://` is in their `resources`; the default agent does. The report should say so if a user relies on a custom agent.
4. Codex invocation is `$pmsg`, not `/pmsg`: confirmed from docs only.
