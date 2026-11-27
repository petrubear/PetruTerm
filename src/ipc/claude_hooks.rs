//! Claude Code integration: the hook definitions (shared by the `claude` shim and
//! `petruterm hooks setup claude`) and the mapping from a hook event to a [`Message`].

use super::Message;
use crate::term::agents::{
    prompt_activity, sanitize_session, tool_activity, AgentSignal, RunningAgent, SubagentEvent,
};
use crate::term::osc_notify::sanitize;
use serde_json::{json, Map, Value};

/// Hook events we register, with an optional tool matcher.
pub const EVENTS: [(&str, Option<&str>); 11] = [
    ("SessionStart", None),
    ("UserPromptSubmit", None),
    ("PreToolUse", Some("*")),
    ("PostToolUse", Some("Agent|Task")),
    ("PermissionRequest", Some("*")),
    ("Notification", None),
    ("Stop", None),
    ("StopFailure", None),
    ("SubagentStart", None),
    ("SubagentStop", None),
    ("SessionEnd", None),
];

/// Marker that identifies hooks installed by us (used to stay idempotent).
const MARKER: &str = "PETRUTERM_BIN";

/// Shell command run by the hook. Silent no-op outside PetruTerm (`PETRUTERM_BIN` unset).
pub fn hook_command(event: &str) -> String {
    format!("[ -z \"${MARKER}\" ] || \"${MARKER}\" hook claude {event}")
}

fn group(event: &str, matcher: Option<&str>) -> Value {
    let mut g = Map::new();
    if let Some(m) = matcher {
        g.insert("matcher".into(), json!(m));
    }
    g.insert(
        "hooks".into(),
        json!([{ "type": "command", "command": hook_command(event), "timeout": 5 }]),
    );
    Value::Object(g)
}

/// The `{"hooks": {...}}` settings fragment.
#[cfg_attr(not(test), allow(dead_code))] // reference definition: checked against the shim in tests/
pub fn settings_fragment() -> Value {
    let hooks: Map<String, Value> = EVENTS
        .iter()
        .map(|(event, matcher)| (event.to_string(), json!([group(event, *matcher)])))
        .collect();
    json!({ "hooks": hooks })
}

/// Add our hooks to a Claude Code `settings.json` value, keeping everything else. Events
/// that already carry one of our hooks are left alone. Returns the events that were added.
pub fn merge_into(settings: &mut Value) -> Result<Vec<&'static str>, String> {
    let root = settings
        .as_object_mut()
        .ok_or("settings.json is not a JSON object")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("`hooks` in settings.json is not an object")?;
    let mut added = Vec::new();
    for (event, matcher) in EVENTS {
        let list = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("`hooks.{event}` in settings.json is not an array"))?;
        if list.iter().any(|g| g.to_string().contains(MARKER)) {
            continue;
        }
        list.push(group(event, matcher));
        added.push(event);
    }
    Ok(added)
}

/// Map a Claude Code hook invocation to a socket message. `payload` is the JSON Claude Code
/// passes on stdin (`Null` when there is none, or when it cannot be read and the event does not
/// need it; see [`needs_payload`]).
///
/// A subagent's start, tool calls, permission requests and stop (the payload has an `agent_id`)
/// only update the subagent list: they never report a pane state. Its other events are mapped
/// like the main agent's.
pub fn message_for(event: &str, payload: &Value, pane: u64) -> Option<Message> {
    if let Some(id) = text(payload, "agent_id").filter(|_| is_subagent_event(event)) {
        return signal_only(pane, subagent_signal(event, id, payload)?);
    }
    let session = text(payload, "session_id").and_then(sanitize_session);
    let mut activity = activity_for(event, payload);
    let mut body = None;
    let mut signal = None;
    let state = match event {
        // Announces the session id; the state is left as it is. Compacting keeps the session.
        "SessionStart" => {
            let reset = text(payload, "source") != Some("compact");
            return (reset || session.is_some()).then(|| Message {
                pane,
                session,
                signal: reset.then_some(AgentSignal::SessionReset),
                ..Message::default()
            });
        }
        "UserPromptSubmit" => {
            // A finished subagent starts a turn of its own; the user did not type that.
            if text(payload, "prompt")
                .is_some_and(|p| p.trim_start().starts_with("<task-notification>"))
            {
                activity = None;
            } else {
                signal = Some(AgentSignal::UserPrompt);
            }
            "working"
        }
        "PreToolUse" => "working",
        "PostToolUse" => return signal_only(pane, launch_signal(payload)?),
        "Notification" => {
            match text(payload, "notification_type") {
                Some("idle_prompt" | "auth_success") => return None,
                Some("permission_prompt") => signal = Some(AgentSignal::PermissionPrompt),
                _ => {}
            }
            let message = text(payload, "message").unwrap_or("Claude Code needs your attention");
            body = Some(sanitize(message));
            "needs-input"
        }
        "Stop" => match payload.get("background_tasks").and_then(Value::as_array) {
            Some(tasks) => {
                let running = running_subagents(tasks);
                let state = if running.is_empty() {
                    "done"
                } else {
                    "working"
                };
                signal = Some(AgentSignal::MainReplied { running });
                state
            }
            None => "done",
        },
        "StopFailure" => {
            let error = ["last_assistant_message", "error"]
                .iter()
                .filter_map(|key| text(payload, key).map(sanitize))
                .find(|t| !t.is_empty());
            body = Some(error.unwrap_or_else(|| "Claude Code stopped with an error".into()));
            "needs-input"
        }
        "SessionEnd" => {
            signal = Some(AgentSignal::SessionReset);
            "idle"
        }
        _ => return None,
    };
    Some(Message {
        pane,
        state: Some(state.into()),
        title: Some("Claude Code".into()),
        body,
        activity,
        session,
        signal: signal.and_then(AgentSignal::sanitized),
        ..Message::default()
    })
}

/// Events that, fired inside a subagent, concern only the subagent list.
fn is_subagent_event(event: &str) -> bool {
    matches!(
        event,
        "SubagentStart" | "PreToolUse" | "PostToolUse" | "PermissionRequest" | "SubagentStop"
    )
}

/// Events that cannot be reported without their payload: it tells a subagent's event from the
/// main agent's, or whether a finished turn left subagents running.
pub fn needs_payload(event: &str) -> bool {
    matches!(
        event,
        "PreToolUse"
            | "PostToolUse"
            | "PermissionRequest"
            | "SubagentStart"
            | "SubagentStop"
            | "Stop"
    )
}

/// A non-empty string field.
fn text<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// A message that carries only `signal`; `None` when it does not survive sanitizing.
fn signal_only(pane: u64, signal: AgentSignal) -> Option<Message> {
    Some(Message {
        pane,
        signal: Some(signal.sanitized()?),
        ..Message::default()
    })
}

/// The report for an event fired inside the subagent `id`.
fn subagent_signal(event: &str, id: &str, payload: &Value) -> Option<AgentSignal> {
    let id = id.to_string();
    let agent_type = text(payload, "agent_type").unwrap_or_default().to_string();
    let event = match event {
        "SubagentStart" => SubagentEvent::Started { id, agent_type },
        "PreToolUse" => SubagentEvent::Tool {
            id,
            agent_type,
            text: activity_for(event, payload),
        },
        "PermissionRequest" => SubagentEvent::Asking { id, agent_type },
        "SubagentStop" => SubagentEvent::Finished { id },
        _ => return None,
    };
    Some(AgentSignal::Subagent { event })
}

/// The parent's `PostToolUse` of a background subagent launch: names the task of `agentId`.
fn launch_signal(payload: &Value) -> Option<AgentSignal> {
    if !matches!(text(payload, "tool_name"), Some("Agent" | "Task")) {
        return None;
    }
    let response = payload.get("tool_response")?;
    if text(response, "status") != Some("async_launched") {
        return None;
    }
    let input = payload.get("tool_input").unwrap_or(&Value::Null);
    let description = text(response, "description").or_else(|| text(input, "description"));
    Some(AgentSignal::Subagent {
        event: SubagentEvent::Launched {
            id: text(response, "agentId")?.to_string(),
            agent_type: text(input, "subagent_type").unwrap_or("agent").to_string(),
            description: description.map(str::to_string),
        },
    })
}

/// The subagent entries of a `Stop` payload's `background_tasks`, whatever their status. Other
/// task types (a background shell) do not count. An entry without a usable id still counts.
fn running_subagents(tasks: &[Value]) -> Vec<RunningAgent> {
    tasks
        .iter()
        .enumerate()
        .filter(|(_, task)| text(task, "type") == Some("subagent"))
        .map(|(index, task)| RunningAgent {
            id: text(task, "id")
                .and_then(sanitize_session)
                .unwrap_or_else(|| format!("unknown-{index}")),
            agent_type: text(task, "agent_type").unwrap_or_default().to_string(),
            description: text(task, "description").map(str::to_string),
        })
        .collect()
}

/// What the agent is doing, from the hook payload: the prompt start on `UserPromptSubmit`, the
/// tool and its target on `PreToolUse`. Nothing for the other events.
fn activity_for(event: &str, payload: &Value) -> Option<String> {
    match event {
        "UserPromptSubmit" => payload
            .get("prompt")
            .and_then(Value::as_str)
            .and_then(prompt_activity),
        "PreToolUse" => {
            let tool = payload.get("tool_name").and_then(Value::as_str)?;
            let input = payload.get("tool_input").unwrap_or(&Value::Null);
            let cwd = payload.get("cwd").and_then(Value::as_str);
            tool_activity(tool, input, cwd)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
