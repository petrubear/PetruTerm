//! Agent signals on the socket message, and the events they become.

use super::{parse_line, Message};
use crate::term::agents::{AgentSignal, SubagentEvent};
use crate::term::attention::{AgentState, AttentionEvent};

fn msg(state: Option<&str>, signal: AgentSignal) -> Message {
    Message {
        pane: 7,
        state: state.map(str::to_string),
        title: Some("Claude Code".into()),
        body: Some("Allow?".into()),
        signal: Some(signal),
        ..Message::default()
    }
}

fn finished(id: &str) -> AgentSignal {
    AgentSignal::Subagent {
        event: SubagentEvent::Finished { id: id.into() },
    }
}

#[test]
fn into_events_orders_state_before_signal() {
    let events = msg(Some("working"), AgentSignal::UserPrompt).into_events();
    assert!(matches!(
        events.as_slice(),
        [
            (
                7,
                AttentionEvent::State {
                    state: AgentState::Working,
                    ..
                }
            ),
            (7, AttentionEvent::Agent(AgentSignal::UserPrompt)),
        ]
    ));
}

#[test]
fn permission_message_yields_one_permission_event() {
    let mut m = msg(Some("needs-input"), AgentSignal::PermissionPrompt);
    m.body = Some("Allow\x1b?".into());
    let events = m.into_events();
    assert_eq!(
        events,
        [(
            7,
            AttentionEvent::Permission {
                title: Some("Claude Code".into()),
                message: Some(crate::term::osc_notify::sanitize("Allow\x1b?")),
            }
        )]
    );
    // Without a needs-input state it stays an ordinary signal.
    let events = msg(Some("working"), AgentSignal::PermissionPrompt).into_events();
    assert!(matches!(
        events.as_slice(),
        [
            (_, AttentionEvent::State { .. }),
            (_, AttentionEvent::Agent(AgentSignal::PermissionPrompt)),
        ]
    ));
}

#[test]
fn signal_only_message_yields_one_agent_event() {
    let m = Message {
        pane: 7,
        signal: Some(finished("a1")),
        ..Message::default()
    };
    assert_eq!(
        m.into_events(),
        [(7, AttentionEvent::Agent(finished("a1")))]
    );
    // A signal that fails sanitizing is dropped; the state report survives.
    let events = msg(Some("done"), finished("../x")).into_events();
    assert!(matches!(
        events.as_slice(),
        [(_, AttentionEvent::State { .. })]
    ));
}

#[test]
fn phone_report_skips_agent_signals() {
    let state = msg(Some("done"), AgentSignal::UserPrompt).into_events();
    assert_eq!(state[0].1.phone_report(), Some(("done", "Allow?")));
    assert_eq!(state[1].1.phone_report(), None);
    let permission = AttentionEvent::Permission {
        title: None,
        message: None,
    };
    assert_eq!(permission.phone_report(), Some(("needs-input", "")));
    assert_eq!(AttentionEvent::Bell.phone_report(), None);
}

#[test]
fn signal_field_is_optional_on_the_wire() {
    let old = parse_line(r#"{"pane":3,"state":"working"}"#).unwrap();
    assert_eq!(old.signal, None);
    assert!(!serde_json::to_string(&old).unwrap().contains("signal"));
    let m = msg(None, finished("a1"));
    let json = serde_json::to_string(&m).unwrap();
    assert_eq!(parse_line(&json), Some(m));
}
