# Contract: `hooks setup|remove|status` and the skill

Extends `specs/004-agent-integrations/contracts/hooks-setup-cli.md`. Usage line becomes
`petruterm hooks setup|remove [claude|kiro|codex|agy|all] [--dry-run] | hooks status`.

## Selection

| Command | Hook files | pmsg skill |
|---------|-----------|------------|
| `hooks setup` / `setup all` | Kiro, Codex, Antigravity (as before) | every agent whose binary is found |
| `hooks setup <kiro\|codex\|agy>` | that agent | that agent |
| `hooks setup claude` | Claude `settings.json` hooks (as before, `--settings PATH` unchanged) | Claude |
| `hooks remove [...]` | as before | marked skill of the selected agents (also when the binary is gone) |
| `hooks status` | as before | one line per agent |

`--dry-run` writes and deletes nothing and prefixes the verb with "would". Unknown agent or flag: usage error, exit 2 (unchanged).

## Report lines

One line per agent and item, after the hook line: `<id>: pmsg skill <result>`. Results:

| Result text | Meaning | Exit |
|-------------|---------|------|
| `installed (<path>); use <invocation>` | created | 0 |
| `updated (<path>), previous copy in <bak>` | marked and different | 0 |
| `already installed` | identical | 0 |
| `skipped, <binaries> not found on PATH` | agent not installed | 0 |
| `<path> exists and is not managed by petruterm; leaving it alone` | foreign | 0 |
| `removed (<path>)` / `nothing to remove` | remove | 0 |
| `cannot read/write <path>` | IO error | 1 (other agents still processed) |

Extra note lines: agy after create/update: `note: run /skills reload (or start a new conversation) to see it`; Codex: `note: invoke it as $pmsg or pick it with /skills`.

Status text: `installed`, `outdated`, `missing`, `not managed by petruterm`, `agent not installed` (when missing and the binary is not found), `unreadable`.

## Guarantees

- A file without the marker is never written, moved or deleted.
- Re-running `setup` with nothing to change writes nothing.
- A failure on one agent does not stop the others.
- The unmarked backup of a previous version is never overwritten with something that is not ours.
