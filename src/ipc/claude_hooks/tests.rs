use super::*;
use crate::ipc::integrations::contract::load;
use crate::ipc::MAX_LINE_BYTES;
use crate::term::agents::{AgentSignal, SubagentEvent};

#[test]
fn event_mapping() {
    let none = Value::Null;
    let state = |e: &str| message_for(e, &none, 1).unwrap().state.unwrap();
    assert_eq!(state("UserPromptSubmit"), "working");
    assert_eq!(state("PreToolUse"), "working");
    assert_eq!(state("Stop"), "done");
    assert!(message_for("SubagentStop", &none, 1).is_none());
    assert_eq!(state("SessionEnd"), "idle");
    assert!(message_for("PostToolUse", &none, 1).is_none());
}

#[test]
fn session_id_is_forwarded_and_session_start_carries_only_it() {
    let id = "3f6c0a52-91d4-4b1e-8c3a-0d2f7e5b9a11";
    let payload = json!({ "session_id": id });
    let start = message_for("SessionStart", &payload, 3).unwrap();
    assert_eq!(start.session.as_deref(), Some(id));
    assert!(start.state.is_none() && start.body.is_none());
    let work = message_for("UserPromptSubmit", &payload, 3).unwrap();
    assert_eq!(work.session.as_deref(), Some(id));
    let bad = json!({ "session_id": "../x" });
    assert!(message_for("Stop", &bad, 3).unwrap().session.is_none());
}

#[test]
fn notification_uses_payload_message_with_fallback() {
    let m = message_for("Notification", &json!({"message": "Allow Bash?"}), 4).unwrap();
    assert_eq!(m.state.as_deref(), Some("needs-input"));
    assert_eq!(m.body.as_deref(), Some("Allow Bash?"));
    assert_eq!(m.pane, 4);
    let m = message_for("Notification", &Value::Null, 4).unwrap();
    assert_eq!(m.body.as_deref(), Some("Claude Code needs your attention"));
}

#[test]
fn activity_comes_from_the_prompt_and_the_tool() {
    let tool = json!({
        "tool_name": "Bash",
        "tool_input": { "command": "cargo test" },
        "cwd": "/p"
    });
    let m = message_for("PreToolUse", &tool, 1).unwrap();
    assert_eq!(m.state.as_deref(), Some("working"));
    assert_eq!(m.activity.as_deref(), Some("Bash: cargo test"));
    let edit = json!({
        "tool_name": "Edit",
        "tool_input": { "file_path": "/p/src/a.rs" },
        "cwd": "/p"
    });
    let m = message_for("PreToolUse", &edit, 1).unwrap();
    assert_eq!(m.activity.as_deref(), Some("Edit: src/a.rs"));
    let unknown = json!({ "tool_name": "mcp__x__y", "tool_input": {} });
    let m = message_for("PreToolUse", &unknown, 1).unwrap();
    assert_eq!(m.activity.as_deref(), Some("mcp__x__y"));
    let prompt = json!({ "prompt": "fix the bug\nplease" });
    let m = message_for("UserPromptSubmit", &prompt, 1).unwrap();
    assert_eq!(m.activity.as_deref(), Some("Prompt: fix the bug"));
    // no tool name, no payload: still working, without activity
    let m = message_for("PreToolUse", &json!({}), 1).unwrap();
    assert_eq!((m.state.as_deref(), m.activity), (Some("working"), None));
    let m = message_for("PreToolUse", &Value::Null, 1).unwrap();
    assert_eq!(m.activity, None);
}

#[test]
fn other_events_carry_no_activity() {
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": { "command": "ls" },
        "prompt": "hi",
        "message": "Allow?"
    });
    for e in ["Stop", "SessionEnd", "Notification"] {
        assert_eq!(message_for(e, &payload, 1).unwrap().activity, None, "{e}");
    }
    let start = json!({ "session_id": "abc" });
    assert_eq!(
        message_for("SessionStart", &start, 1).unwrap().activity,
        None
    );
}

#[test]
fn fragment_registers_every_event() {
    let f = settings_fragment();
    for (event, _) in EVENTS {
        let cmd = &f["hooks"][event][0]["hooks"][0]["command"];
        assert!(cmd
            .as_str()
            .unwrap()
            .ends_with(&format!("hook claude {event}")));
    }
    assert_eq!(EVENTS.len(), 11);
    assert_eq!(f["hooks"]["PreToolUse"][0]["matcher"], "*");
    assert_eq!(f["hooks"]["PermissionRequest"][0]["matcher"], "*");
    assert_eq!(f["hooks"]["PostToolUse"][0]["matcher"], "Agent|Task");
}

#[test]
fn merge_preserves_user_settings_and_is_idempotent() {
    let mut s = json!({
        "model": "opus",
        "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] }
    });
    let added = merge_into(&mut s).unwrap();
    assert_eq!(added.len(), EVENTS.len());
    assert_eq!(s["model"], "opus");
    let stop = s["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop.len(), 2);
    assert_eq!(stop[0]["hooks"][0]["command"], "say done");
    let again = merge_into(&mut s).unwrap();
    assert!(again.is_empty());
    assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 2);
}

#[test]
fn merge_rejects_unexpected_shapes() {
    assert!(merge_into(&mut json!([])).is_err());
    assert!(merge_into(&mut json!({"hooks": []})).is_err());
    assert!(merge_into(&mut json!({"hooks": {"Stop": {}}})).is_err());
}

fn map(event: &str, payload: Value) -> Option<Message> {
    message_for(event, &payload, 1)
}

fn fixture(name: &str) -> Option<Message> {
    let (event, payload) = load("claude", name);
    message_for(&event, &payload, 1)
}

/// A message that carries only this subagent event.
fn sub(event: SubagentEvent) -> Option<Message> {
    Some(Message {
        pane: 1,
        signal: Some(AgentSignal::Subagent { event }),
        ..Message::default()
    })
}

fn running(m: &Message) -> Vec<(&str, &str)> {
    let Some(AgentSignal::MainReplied { running }) = &m.signal else {
        panic!("no MainReplied in {m:?}");
    };
    running
        .iter()
        .map(|r| (r.id.as_str(), r.agent_type.as_str()))
        .collect()
}

const A: &str = "a1f0c2d3e4";

#[test]
fn subagent_fixtures_become_signal_only_messages() {
    let id = || A.to_string();
    let general = || "general-purpose".to_string();
    assert_eq!(
        fixture("SubagentStart"),
        sub(SubagentEvent::Started {
            id: id(),
            agent_type: general()
        })
    );
    assert_eq!(
        fixture("PreToolUse_subagent"),
        sub(SubagentEvent::Tool {
            id: id(),
            agent_type: general(),
            text: Some("Bash: cargo check".into())
        })
    );
    assert_eq!(
        fixture("PermissionRequest_subagent"),
        sub(SubagentEvent::Asking {
            id: id(),
            agent_type: general()
        })
    );
    assert_eq!(
        fixture("SubagentStop"),
        sub(SubagentEvent::Finished { id: id() })
    );
    assert_eq!(
        fixture("SubagentStop_unnamed"),
        sub(SubagentEvent::Finished {
            id: "c0ffee0123".into()
        })
    );
    assert_eq!(
        fixture("PostToolUse_agent"),
        sub(SubagentEvent::Launched {
            id: id(),
            agent_type: general(),
            description: Some("Check the parser".into())
        })
    );
}

#[test]
fn state_fixtures_carry_their_signals() {
    let m = fixture("Stop_running").unwrap();
    assert_eq!(m.state.as_deref(), Some("working"));
    assert_eq!(
        running(&m),
        [(A, "general-purpose"), ("b9e8d7c6f5", "Explore")]
    );
    let m = fixture("Stop_idle").unwrap();
    assert_eq!(m.state.as_deref(), Some("done"));
    assert!(running(&m).is_empty());
    let m = fixture("StopFailure").unwrap();
    assert_eq!(m.state.as_deref(), Some("needs-input"));
    assert_eq!(m.body.as_deref(), Some("Please sign in again"));
    assert_eq!(m.signal, None);
    let m = fixture("Notification_permission").unwrap();
    assert_eq!(m.state.as_deref(), Some("needs-input"));
    assert_eq!(m.signal, Some(AgentSignal::PermissionPrompt));
    assert_eq!(fixture("Notification_idle"), None);
    let m = fixture("UserPromptSubmit_report").unwrap();
    assert_eq!(m.state.as_deref(), Some("working"));
    assert_eq!((m.activity, m.signal), (None, None));
}

const SUBAGENT_EVENTS: [&str; 5] = [
    "SubagentStart",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "SubagentStop",
];

#[test]
fn a_subagents_own_events_never_report_a_pane_state() {
    let with = |id: &str| json!({ "agent_id": id, "agent_type": "Explore", "tool_name": "Agent" });
    assert_eq!(map("PostToolUse", with(A)), None);
    for event in SUBAGENT_EVENTS {
        let m = map(event, with(A));
        assert!(m.is_none_or(|m| m.state.is_none()), "{event}");
        // a bad id is dropped, not treated as the main agent
        assert_eq!(map(event, with("../x")), None, "{event}");
    }
    // an empty id is the main agent
    let m = map("PreToolUse", with("")).unwrap();
    assert_eq!(m.state.as_deref(), Some("working"));
    assert_eq!(m.signal, None);
}

#[test]
fn other_events_with_an_agent_id_keep_the_main_mapping() {
    let with = json!({ "agent_id": A, "agent_type": "Explore" });
    for (event, state) in [
        ("Notification", "needs-input"),
        ("StopFailure", "needs-input"),
        ("SessionEnd", "idle"),
    ] {
        let m = map(event, with.clone()).unwrap_or_else(|| panic!("{event} was dropped"));
        assert_eq!(m.state.as_deref(), Some(state), "{event}");
        assert_eq!(m, map(event, json!({})).unwrap(), "{event}");
    }
    let m = map(
        "Notification",
        json!({ "agent_id": A, "notification_type": "permission_prompt" }),
    )
    .unwrap();
    assert_eq!(m.signal, Some(AgentSignal::PermissionPrompt));
}

#[test]
fn subagent_events_without_an_agent_id_are_ignored() {
    for event in ["SubagentStart", "SubagentStop", "PermissionRequest"] {
        assert_eq!(map(event, json!({})), None, "{event}");
        assert_eq!(map(event, json!({ "agent_id": "" })), None, "{event}");
        assert_eq!(map(event, json!({ "agent_id": 5 })), None, "{event}");
    }
}

#[test]
fn only_an_async_agent_launch_reports_post_tool_use() {
    let post = |tool: &str, input: Value, response: Value| {
        map(
            "PostToolUse",
            json!({ "tool_name": tool, "tool_input": input, "tool_response": response }),
        )
    };
    let launched = json!({ "status": "async_launched", "agentId": A });
    assert_eq!(
        post("Task", json!({ "description": "Dig" }), launched.clone()),
        sub(SubagentEvent::Launched {
            id: A.into(),
            agent_type: "agent".into(),
            description: Some("Dig".into())
        })
    );
    assert_eq!(post("Bash", json!({}), launched), None);
    let done = json!({ "status": "completed", "agentId": A });
    assert_eq!(post("Agent", json!({}), done), None);
    let no_id = json!({ "status": "async_launched" });
    assert_eq!(post("Agent", json!({}), no_id), None);
    assert_eq!(map("PostToolUse", Value::Null), None);
}

#[test]
fn stop_counts_every_subagent_task_and_nothing_else() {
    let tasks = json!({ "background_tasks": [
        { "type": "shell", "id": "s1", "status": "running" },
        { "type": "subagent", "status": "queued" },
        { "type": "subagent", "id": "../x" },
        5,
    ] });
    let m = map("Stop", tasks).unwrap();
    assert_eq!(m.state.as_deref(), Some("working"));
    assert_eq!(running(&m), [("unknown-1", ""), ("unknown-2", "")]);
    let m = map(
        "Stop",
        json!({ "background_tasks": [{ "type": "shell", "id": "s1" }] }),
    )
    .unwrap();
    assert_eq!(m.state.as_deref(), Some("done"));
    assert!(running(&m).is_empty());
    for payload in [json!({}), json!({ "background_tasks": "x" })] {
        let m = map("Stop", payload).unwrap();
        assert_eq!((m.state.as_deref(), m.signal), (Some("done"), None));
    }
}

#[test]
fn oversized_stop_still_fits_a_line() {
    let tasks: Vec<Value> = (0..1000)
        .map(|i| {
            json!({
                "id": format!("{i:064}"),
                "type": "subagent",
                "agent_type": "é".repeat(2000),
                "description": "日".repeat(2000),
            })
        })
        .collect();
    let m = map("Stop", json!({ "background_tasks": tasks })).unwrap();
    assert!(serde_json::to_string(&m).unwrap().len() < MAX_LINE_BYTES);
    assert_eq!(m.state.as_deref(), Some("working"));
}

#[test]
fn stop_failure_body_falls_back_and_is_capped() {
    let body = |payload: Value| map("StopFailure", payload).unwrap().body.unwrap();
    assert_eq!(
        body(json!({ "error": "overloaded", "last_assistant_message": " " })),
        "overloaded"
    );
    assert_eq!(body(Value::Null), "Claude Code stopped with an error");
    let m = map(
        "StopFailure",
        json!({ "last_assistant_message": "日".repeat(20_000) }),
    )
    .unwrap();
    assert!(serde_json::to_string(&m).unwrap().len() < MAX_LINE_BYTES);
}

#[test]
fn notification_type_selects_the_report() {
    let note = |kind: &str| map("Notification", json!({ "notification_type": kind }));
    assert_eq!(note("auth_success"), None);
    let other = note("elicitation_dialog").unwrap();
    assert_eq!(other.state.as_deref(), Some("needs-input"));
    assert_eq!(other.signal, None);
    assert_eq!(map("Notification", json!({})).unwrap().signal, None);
}

#[test]
fn prompts_signal_unless_they_are_subagent_reports() {
    let m = map("UserPromptSubmit", json!({ "prompt": "\n\nfix it" })).unwrap();
    assert_eq!(m.signal, Some(AgentSignal::UserPrompt));
    assert_eq!(m.activity.as_deref(), Some("Prompt: fix it"));
    let m = map(
        "UserPromptSubmit",
        json!({ "prompt": "\n <task-notification>x" }),
    )
    .unwrap();
    assert_eq!((m.activity, m.signal), (None, None));
}

#[test]
fn session_start_and_end_reset_unless_compacting() {
    let reset = Some(AgentSignal::SessionReset);
    for payload in [Value::Null, json!({ "source": "clear" })] {
        let m = map("SessionStart", payload).unwrap();
        assert_eq!((m.state, m.session, m.signal), (None, None, reset.clone()));
    }
    let m = map(
        "SessionStart",
        json!({ "source": "compact", "session_id": "abc" }),
    )
    .unwrap();
    assert_eq!((m.session.as_deref(), m.signal), (Some("abc"), None));
    assert_eq!(map("SessionStart", json!({ "source": "compact" })), None);
    let m = map("SessionEnd", Value::Null).unwrap();
    assert_eq!((m.state.as_deref(), m.signal), (Some("idle"), reset));
}
