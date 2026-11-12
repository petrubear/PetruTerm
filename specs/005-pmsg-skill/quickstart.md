# Quickstart: validating /pmsg

Prerequisites: a build of `petruterm` / `gpui-petruterm` from this branch, and any of Claude Code, Kiro (`kiro-cli`), Codex, Antigravity (`agy`) installed. Use a scratch `HOME` for steps 1 to 4 so your real files are untouched.

1. **Automated**: `cargo test --lib skill_files`, `cargo test --test hooks_setup`, and the template test (`cargo test --lib pmsg`). All pass.
2. **Dry run**: `HOME=$(mktemp -d) petruterm hooks setup --dry-run` prints one `pmsg skill` line per agent found ("would create ...") and creates nothing.
3. **Install and idempotence**: `petruterm hooks setup` creates `<dir>/pmsg/SKILL.md` for each installed agent; run it again: every line says `already installed`, no file changes (compare mtimes).
4. **Update, ownership, remove**: edit the installed file's body, run `setup`: it is restored and `SKILL.md.petruterm-bak` holds your edit. Delete the marker line and run `setup`: left alone, reported. `hooks remove` then deletes only marked ones and empty `pmsg` folders. `hooks status` shows each state.
5. **Selectors**: `hooks setup kiro` touches only Kiro's hooks and skill; `hooks setup claude` also installs the Claude skill and still edits `settings.json` as before.
6. **Real agents (fills the open items in research.md)**: start two agents in PetruTerm panes (for example `Claude1` and `Kiro1`), turn on "Accept messages" on the target, then:
   - type `/pmsg Kiro1 what are you working on?` in `Claude1`: the command runs, the reply says delivered, the text arrives in `Kiro1`'s pane framed as a message from `Claude1`;
   - repeat from `Kiro1` to `Claude1`, from Codex (`$pmsg ...`) and from `agy` (`/pmsg ...` after `/skills reload`): record in research.md whether each worked, where the file had to be, and whether text after the command reached the model;
   - without typing the command, tell `Claude1`: "ask Kiro1 to check the failing test and tell me": it sends on its own and tells you the target and a summary;
   - type `/pmsg` alone and `/pmsg Nobody hi`: it asks what is missing / explains the unknown name once, without retrying;
   - turn "Accept messages" off on the target: the agent explains how to turn it on.
7. **Loop guard**: let two agents answer each other: after a few messages they stop and ask you, and spec 002's limits (10 per conversation) cut it off regardless.
