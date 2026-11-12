# Data Model: /pmsg Skill

No persistent data beyond files on disk. Nothing is logged.

## Skill template

One embedded text, `config/default/agent-messaging/pmsg-skill.md`, identical for every agent.

| Part | Rule |
|------|------|
| Frontmatter `name` | `pmsg`, equal to the folder name |
| Frontmatter `description` | at most 1024 characters; says when to use it (the user types the command, asks to contact/coordinate with another agent, or the agent needs another agent's help) |
| Marker line | `<!-- petruterm-managed: ... -->` right after the frontmatter; its presence means PetruTerm owns the file |
| Body | the rules of FR-002 to FR-006c, no placeholders, no agent-specific text |

## Skill target (per integration)

| Field | Meaning |
|-------|---------|
| agent id | `claude`, `kiro`, `codex`, `agy` |
| `skill_dir(home)` | folder that holds `pmsg/SKILL.md` for this agent, `None` if the agent has no skills |
| `skill_invocation()` | how the user types it: `/pmsg` (default) or `$pmsg` (Codex) |
| `binaries()` | programs whose presence on PATH means "installed" |
| reload note | agy: "run /skills reload or start a new conversation" (printed after a successful setup) |

## Skill file state (computed, not stored)

| State | Condition | `setup` | `remove` | `status` |
|-------|-----------|---------|----------|----------|
| agent not installed | binary not on PATH | skipped | still removes a marked file | `agent not installed` |
| missing | no file | create (folder too) | nothing | `missing` |
| installed | marked and identical to template | nothing, "already installed" | delete file, delete empty folder, delete our backup | `installed` |
| outdated | marked, content differs | copy to `.petruterm-bak`, rewrite | as installed | `outdated` |
| foreign | file exists without marker | leave alone, say so | leave alone | `not managed by petruterm` |
| unreadable | IO error | report failure, exit 1 | report failure, exit 1 | `unreadable` |

Transitions: `missing -> installed` (setup), `installed -> outdated` (app updated), `outdated -> installed` (setup), `installed -> missing` (remove). `foreign` never changes.
