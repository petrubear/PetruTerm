//! Claude Code. Hooks are injected by the `claude` shim (`scripts/shims/claude`) and mapped by
//! [`claude_hooks`](crate::ipc::claude_hooks); this type only puts that mapping behind the
//! shared interface, with behavior unchanged.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::AgentIntegration;
use crate::ipc::{claude_hooks, Message};

pub struct Claude;

impl AgentIntegration for Claude {
    fn id(&self) -> &'static str {
        "claude"
    }

    fn events(&self) -> &'static [&'static str] {
        &[
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest",
            "Notification",
            "Stop",
            "StopFailure",
            "SubagentStart",
            "SubagentStop",
            "SessionEnd",
        ]
    }

    fn on_hook(&self, event: &str, payload: &Value, pane: u64) -> Option<Message> {
        claude_hooks::message_for(event, payload, pane)
    }

    fn binaries(&self) -> &'static [&'static str] {
        &["claude"]
    }

    fn skill_dir(&self, home: &Path) -> Option<PathBuf> {
        Some(home.join(".claude/skills"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract_case;
    use crate::ipc::integrations::contract::{check_integration, load, PANE};

    #[test]
    fn events_match_the_hooks_the_shim_registers() {
        let shim: Vec<&str> = claude_hooks::EVENTS.iter().map(|(e, _)| *e).collect();
        assert_eq!(Claude.events(), shim.as_slice());
    }

    #[test]
    fn generic_contract() {
        check_integration(&Claude);
    }

    #[test]
    fn fixtures() {
        let i = &Claude;
        contract_case!(i, "claude", "SessionStart", None, None);
        contract_case!(
            i,
            "claude",
            "UserPromptSubmit",
            Some("working"),
            Some("Prompt: fix")
        );
        contract_case!(
            i,
            "claude",
            "PreToolUse",
            Some("working"),
            Some("Bash: cargo test")
        );
        contract_case!(i, "claude", "Notification", Some("needs-input"), None);
        contract_case!(i, "claude", "Stop", Some("done"), None);
        contract_case!(i, "claude", "SessionEnd", Some("idle"), None);
        contract_case!(i, "claude", "SubagentStart", None, None);
        contract_case!(i, "claude", "PreToolUse_subagent", None, None);
        contract_case!(i, "claude", "PostToolUse_agent", None, None);
        contract_case!(i, "claude", "PermissionRequest_subagent", None, None);
        contract_case!(i, "claude", "Stop_running", Some("working"), None);
        contract_case!(i, "claude", "Stop_idle", Some("done"), None);
        contract_case!(i, "claude", "StopFailure", Some("needs-input"), None);
        contract_case!(i, "claude", "SubagentStop", None, None);
        contract_case!(i, "claude", "SubagentStop_unnamed", None, None);
        contract_case!(
            i,
            "claude",
            "Notification_permission",
            Some("needs-input"),
            None
        );
        contract_case!(i, "claude", "Notification_idle", None, None);
        contract_case!(
            i,
            "claude",
            "UserPromptSubmit_report",
            Some("working"),
            None
        );
    }

    #[test]
    fn identical_to_the_original_mapping() {
        for name in [
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "Notification",
            "Stop",
            "SessionEnd",
        ] {
            let (event, payload) = load("claude", name);
            assert_eq!(
                Claude.on_hook(&event, &payload, PANE),
                claude_hooks::message_for(&event, &payload, PANE),
                "{name}"
            );
        }
    }
}
