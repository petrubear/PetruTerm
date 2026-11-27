//! Replays the event sequence observed from Claude Code 2.1.327 (one session, two background
//! subagents) through the hook mapping and the tracker. See
//! `specs/006-subagent-activity-cards/`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::claude::Claude;
use super::contract::PANE;
use super::AgentIntegration;
use crate::term::attention::{AgentState, Alert, AttentionTracker, PaneAttention};

const A: &str = "a1f0c2d3e4";
const B: &str = "b9e8d7c6f5";
/// Ids that never started.
const X: &str = "c0ffee0123";
const Y: &str = "d00dfeed45";

type Row = (u32, &'static str, Value);

fn prompt(row: u32, text: &str) -> Row {
    (row, "UserPromptSubmit", json!({ "prompt": text }))
}

fn from_agent(row: u32, event: &'static str, id: &str, kind: &str) -> Row {
    let payload = json!({
        "agent_id": id,
        "agent_type": kind,
        "tool_name": if row == 17 { "Write" } else { "Bash" },
        "tool_input": { "command": "cargo check", "file_path": "/p/a.rs" },
    });
    (row, event, payload)
}

fn launch(first: u32, id: &str, kind: &str) -> [Row; 3] {
    let pre = json!({ "tool_name": "Agent", "tool_input": { "subagent_type": kind } });
    let post = json!({
        "tool_name": "Agent",
        "tool_input": { "subagent_type": kind },
        "tool_response": {
            "isAsync": true, "status": "async_launched", "agentId": id, "description": "Task"
        },
    });
    [
        (first, "PreToolUse", pre),
        from_agent(first + 1, "SubagentStart", id, kind),
        (first + 2, "PostToolUse", post),
    ]
}

fn stop(row: u32, event: &'static str, agent: Option<(&str, &str)>, bg: &[&str]) -> Row {
    let tasks: Vec<Value> = bg
        .iter()
        .map(|id| json!({ "id": id, "type": "subagent", "status": "running" }))
        .collect();
    let mut payload = json!({ "background_tasks": tasks });
    if let Some((id, kind)) = agent {
        payload["agent_id"] = json!(id);
        payload["agent_type"] = json!(kind);
    }
    (row, event, payload)
}

fn notification(row: u32, kind: &str, message: &str) -> Row {
    let payload = json!({ "notification_type": kind, "message": message });
    (row, "Notification", payload)
}

/// Rows 1-22 of the observed sequence; row 11 is two events.
fn sequence() -> Vec<Row> {
    let general = "general-purpose";
    let report = "<task-notification>\nExample report";
    let mut rows = vec![prompt(1, "\n\nExample request")];
    rows.extend(launch(2, A, general));
    rows.extend(launch(5, B, "Explore"));
    rows.extend([
        from_agent(8, "PreToolUse", A, general),
        from_agent(9, "PermissionRequest", A, general),
        stop(10, "Stop", None, &[A, B]),
        from_agent(11, "PreToolUse", B, "Explore"),
        from_agent(11, "PermissionRequest", B, "Explore"),
        notification(12, "permission_prompt", "Claude needs your permission"),
        stop(13, "SubagentStop", Some((B, "Explore")), &[A, B]),
        prompt(14, report),
        stop(15, "Stop", None, &[A]),
        stop(16, "SubagentStop", Some((X, "")), &[A]),
        from_agent(17, "PreToolUse", A, general),
        stop(18, "SubagentStop", Some((A, general)), &[A]),
        prompt(19, report),
        stop(20, "Stop", None, &[]),
        stop(21, "SubagentStop", Some((Y, "")), &[]),
        notification(22, "idle_prompt", "Claude is waiting for your input"),
    ]);
    rows
}

/// The pane after one row, and the instant it was applied.
struct Seen {
    row: u32,
    pane: PaneAttention,
    now: Instant,
}

fn replay(rows: Vec<Row>) -> (Vec<(u32, Alert)>, Vec<Seen>) {
    let start = Instant::now();
    let mut tracker = AttentionTracker::new();
    let mut alerts = Vec::new();
    let mut seen: Vec<Seen> = Vec::new();
    for (row, event, payload) in rows {
        // Row 22 came 60 s after row 21.
        let late = if row == 22 { 60 } else { 0 };
        let now = start + Duration::from_secs(u64::from(row) + late);
        let events = Claude
            .on_hook(event, &payload, PANE)
            .map(|m| m.into_events())
            .unwrap_or_default();
        for (_, event) in events {
            if let Some(alert) = tracker.apply(1, event, false, false, now) {
                alerts.push((row, alert));
            }
        }
        let pane = tracker.get(1).expect("row 1 creates the pane").clone();
        seen.retain(|s| s.row != row);
        seen.push(Seen { row, pane, now });
    }
    (alerts, seen)
}

fn at(seen: &[Seen], row: u32) -> &Seen {
    seen.iter().find(|s| s.row == row).expect("replayed row")
}

fn alert(row: u32, body: &str) -> (u32, Alert) {
    let alert = Alert {
        title: Some("Claude Code".into()),
        body: body.into(),
    };
    (row, alert)
}

#[test]
fn observed_sequence_alerts_done_once() {
    let (alerts, seen) = replay(sequence());
    assert_eq!(
        alerts,
        [
            alert(12, "Claude needs your permission"),
            alert(20, "Finished")
        ]
    );
    let state = |row| at(&seen, row).pane.state;
    assert_eq!(state(10), AgentState::Working);
    assert!(at(&seen, 10).pane.main_replied);
    assert_eq!(state(11), state(10));
    assert_eq!(state(16), state(15));
    assert_eq!(state(16), AgentState::NeedsInput);
    let after = at(&seen, 17);
    assert_eq!(after.pane.state, AgentState::Working);
    assert!(after.pane.main_replied);
    assert_eq!(after.pane.subagents.running_count(after.now), 1);
    assert_eq!(state(22), AgentState::Done);
}

#[test]
fn sequence_without_subagent_start_matches() {
    // Old installs never registered SubagentStart, PostToolUse or PermissionRequest.
    let rows = sequence()
        .into_iter()
        .filter(|(_, event, _)| {
            !["SubagentStart", "PostToolUse", "PermissionRequest"].contains(event)
        })
        .collect();
    let (alerts, seen) = replay(rows);
    assert_eq!(
        alerts,
        [
            alert(12, "Claude needs your permission"),
            alert(20, "Finished")
        ]
    );
    assert_eq!(at(&seen, 13).pane.state, AgentState::NeedsInput);
    assert_eq!(at(&seen, 14).pane.state, AgentState::Working);
    let after = at(&seen, 17);
    assert_eq!(after.pane.subagents.visible(after.now).count(), 2);
    assert_eq!(at(&seen, 22).pane.state, AgentState::Done);
}
