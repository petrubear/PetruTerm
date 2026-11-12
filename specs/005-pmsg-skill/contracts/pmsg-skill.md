# Contract: the `pmsg` skill file

Shipped as `config/default/agent-messaging/pmsg-skill.md`, written verbatim to each agent's `pmsg/SKILL.md`.

## File shape

```text
---
name: pmsg
description: <one paragraph, <= 1024 chars>
---
<!-- petruterm-managed: installed by `petruterm hooks setup`, remove with `petruterm hooks remove` -->
# Message another agent with petruterm msg
<body>
```

## Body requirements (each is checked by the template test or the manual quickstart)

1. Say what the command is: `petruterm msg [--no-reply] <name> <text>`; `-` as the text reads stdin (heredoc form for long or multi-line text).
2. Run it yourself in the shell; do not only print it. Report to the user the one line the command prints.
3. The target and the content come from the user's words after the command or from their request. If either is missing, ask; never invent a target; point to the names in the PetruTerm Agents list.
4. Compose a short, self-contained message when the user gives a task instead of text (the other agent has none of your context).
5. Use `--no-reply` when the user does not want an answer.
6. You may use it on your own only when you need another agent's help or the user asked you to coordinate; then tell the user the target and a short summary of every message you send.
7. Do not forward a message you received from another agent, and do not start conversations with third agents because of it, unless the user asked.
8. After a few messages back and forth without progress, stop and ask the user.
9. Failure lines (unknown name, target not accepting messages, rate limited, no sender name): explain in plain words and what the user can do ("Accept messages" in the Agents list, naming yourself by right-click Rename); never retry in a loop.
10. Do not message yourself.
11. No placeholders (`$ARGUMENTS`, `$1`), no agent-specific text, no `allowed-tools`.

## Invariants

- The marker string is exactly `petruterm-managed` (same as `agents setup`).
- The file never contains the user's data; it is the same bytes on every machine.
