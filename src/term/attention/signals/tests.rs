use std::time::{Duration, Instant};

use super::super::{AgentState, Alert, AttentionEvent, AttentionTracker, PaneAttention};
use super::{is_answer_input, LATE_PROMPT};
use crate::term::agents::{AgentSignal, RunningAgent, SubagentEvent};

mod release;

fn send(t: &mut AttentionTracker, event: AttentionEvent, now: Instant) -> Option<Alert> {
    t.apply(1, event, false, true, now)
}

fn state(state: AgentState, message: Option<&str>) -> AttentionEvent {
    AttentionEvent::State {
        state,
        title: None,
        message: message.map(str::to_string),
        activity: None,
    }
}

fn working(activity: Option<&str>) -> AttentionEvent {
    AttentionEvent::State {
        state: AgentState::Working,
        title: None,
        message: None,
        activity: activity.map(str::to_string),
    }
}

fn permission() -> AttentionEvent {
    AttentionEvent::Permission {
        title: Some("Claude Code".into()),
        message: Some("Allow?".into()),
    }
}

fn sub(event: SubagentEvent) -> AttentionEvent {
    AttentionEvent::Agent(AgentSignal::Subagent { event })
}

fn started(id: &str) -> AttentionEvent {
    sub(SubagentEvent::Started {
        id: id.into(),
        agent_type: "Explore".into(),
    })
}

fn asking(id: &str) -> AttentionEvent {
    sub(SubagentEvent::Asking {
        id: id.into(),
        agent_type: "Explore".into(),
    })
}

fn tool(id: &str) -> AttentionEvent {
    sub(SubagentEvent::Tool {
        id: id.into(),
        agent_type: "Explore".into(),
        text: Some("Bash: ls".into()),
    })
}

fn main_replied(ids: &[&str]) -> AttentionEvent {
    AttentionEvent::Agent(AgentSignal::MainReplied {
        running: ids
            .iter()
            .map(|id| RunningAgent {
                id: (*id).into(),
                agent_type: "Explore".into(),
                description: None,
            })
            .collect(),
    })
}

fn pane(t: &AttentionTracker) -> &PaneAttention {
    t.get(1).unwrap()
}

fn asking_ids(t: &AttentionTracker, now: Instant) -> Vec<String> {
    pane(t)
        .subagents
        .visible(now)
        .filter(|s| s.asked_at.is_some())
        .map(|s| s.id.clone())
        .collect()
}

fn listed(t: &AttentionTracker, now: Instant) -> usize {
    pane(t).subagents.visible(now).count()
}

#[test]
fn permission_then_answer_returns_to_working_and_keeps_background() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, working(None), now);
    send(&mut t, started("a"), now);
    send(&mut t, main_replied(&["a"]), now);
    send(&mut t, asking("a"), now);
    assert!(send(&mut t, permission(), now).is_some());
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission && pane(&t).unread && pane(&t).main_replied);

    let later = now + Duration::from_secs(5);
    assert!(t.answer(1, later));
    let p = pane(&t);
    assert_eq!(p.state, AgentState::Working);
    assert!(!p.permission && !p.unread && p.main_replied);
    assert_eq!(p.updated_at, Some(later));
    assert!(!p.subagents.any_asking());
}

#[test]
fn answer_before_the_notification_suppresses_it() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, working(None), now);
    send(&mut t, asking("a"), now);
    assert!(t.answer(1, now), "the mark cleared");
    let before = pane(&t).updated_at;
    assert_eq!(send(&mut t, permission(), now + LATE_PROMPT / 2), None);
    assert_eq!(pane(&t).state, AgentState::Working);
    assert!(!pane(&t).permission && !pane(&t).unread);
    assert_eq!(pane(&t).last_message, None);
    assert_eq!(pane(&t).updated_at, before);

    assert!(send(&mut t, permission(), now + Duration::from_secs(3)).is_some());
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission);
}

#[test]
fn answer_ignores_needs_input_that_is_not_a_permission() {
    let now = Instant::now();
    let failure = state(AgentState::NeedsInput, Some("API error"));
    let notify = AttentionEvent::Notify {
        title: None,
        body: "hi".into(),
    };
    // Each alone; only a hook report also replaces a permission prompt.
    let cases = [
        (failure.clone(), false),
        (failure, true),
        (notify, false),
        (AttentionEvent::Bell, false),
    ];
    for (event, prompted) in cases {
        let mut t = AttentionTracker::new();
        if prompted {
            send(&mut t, permission(), now);
        }
        send(&mut t, event.clone(), now);
        assert!(!pane(&t).permission, "{event:?}");
        assert!(!t.answer(1, now), "{event:?}");
        assert_eq!(pane(&t).state, AgentState::NeedsInput);
        assert!(pane(&t).unread);
    }
}

#[test]
fn a_rate_limited_event_keeps_the_prompt() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, AttentionEvent::Bell, now);
    send(&mut t, permission(), now);
    assert_eq!(send(&mut t, AttentionEvent::Bell, now), None);
    assert!(pane(&t).permission);
}

#[test]
fn answer_without_a_prompt_changes_nothing() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    assert!(!t.answer(1, now));
    assert!(t.get(1).is_none(), "a plain shell gets no entry");
    for s in [AgentState::Working, AgentState::Done, AgentState::Idle] {
        send(&mut t, state(s, None), now);
        let before = (pane(&t).unread, pane(&t).updated_at);
        assert!(!t.answer(1, now));
        assert_eq!(pane(&t).state, s);
        assert_eq!((pane(&t).unread, pane(&t).updated_at), before);
    }
}

#[test]
fn queued_prompts_answer_one_at_a_time() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    send(&mut t, working(None), now);
    send(&mut t, asking("a"), at(0));
    send(&mut t, asking("b"), at(10));
    assert!(send(&mut t, permission(), at(20)).is_some());

    assert!(t.answer(1, at(30)));
    assert_eq!(asking_ids(&t, at(30)), ["b"]);
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission);

    // B is still asking, so its notification is not taken for a late one.
    assert!(send(&mut t, permission(), at(40)).is_some());

    assert!(t.answer(1, at(50)));
    assert!(asking_ids(&t, at(50)).is_empty());
    assert_eq!(pane(&t).state, AgentState::Working);
    assert!(!pane(&t).permission);
}

#[test]
fn askers_next_tool_clears_the_prompt() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, asking("a"), now);
    send(&mut t, permission(), now);
    let later = now + Duration::from_secs(5);
    assert_eq!(send(&mut t, tool("a"), later), None);
    assert_eq!(pane(&t).state, AgentState::Working);
    assert!(!pane(&t).permission && !pane(&t).unread);
    assert_eq!(pane(&t).updated_at, Some(later));
}

#[test]
fn another_subagents_tool_does_not() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, asking("a"), now);
    send(&mut t, permission(), now);
    send(&mut t, tool("b"), now);
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission && pane(&t).unread);
}

#[test]
fn a_main_session_prompt_ignores_subagent_activity() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, started("a"), now);
    send(&mut t, permission(), now);
    send(&mut t, tool("a"), now);
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission);
}

#[test]
fn main_activity_does_not_hide_a_subagent_prompt() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, asking("a"), now);
    send(&mut t, permission(), now);
    send(&mut t, main_replied(&["a"]), now);
    let before = pane(&t).updated_at;
    assert_eq!(send(&mut t, working(Some("Read: a.rs")), now), None);
    let p = pane(&t);
    assert_eq!(p.state, AgentState::NeedsInput);
    assert!(p.permission && p.unread && !p.main_replied);
    assert_eq!(p.last_message.as_deref(), Some("Allow?"));
    assert_eq!(p.activity, None);
    assert_eq!(p.updated_at, before);
}

#[test]
fn working_idle_and_done_end_a_prompt_and_the_background_flag() {
    let now = Instant::now();
    for s in [AgentState::Working, AgentState::Idle, AgentState::Done] {
        let mut t = AttentionTracker::new();
        send(&mut t, main_replied(&["a"]), now);
        send(&mut t, permission(), now);
        send(&mut t, state(s, None), now);
        assert_eq!(pane(&t).state, s);
        assert!(!pane(&t).permission && !pane(&t).main_replied, "{s:?}");
    }
}

#[test]
fn main_replied_follows_the_running_list() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, working(Some("Bash: ls")), now);
    send(&mut t, started("a"), now);
    send(&mut t, main_replied(&["b"]), now);
    assert!(pane(&t).main_replied);
    assert_eq!(pane(&t).activity, None);
    assert_eq!(pane(&t).subagents.running_count(now), 1);
    send(&mut t, main_replied(&[]), now);
    assert!(!pane(&t).main_replied);
    assert_eq!(pane(&t).subagents.running_count(now), 0);
}

#[test]
fn user_prompt_drops_finished_entries_only_when_idle() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    let prompt = AttentionEvent::Agent(AgentSignal::UserPrompt);
    send(&mut t, started("a"), now);
    send(&mut t, started("b"), now);
    send(&mut t, sub(SubagentEvent::Finished { id: "a".into() }), now);
    send(&mut t, prompt.clone(), now);
    assert_eq!(listed(&t, now), 2);
    send(&mut t, sub(SubagentEvent::Finished { id: "b".into() }), now);
    send(&mut t, prompt, now);
    assert_eq!(listed(&t, now), 0);
}

#[test]
fn signals_never_alert() {
    let mut t = AttentionTracker::new();
    let now = Instant::now();
    send(&mut t, state(AgentState::Done, None), now);
    t.clear(1);
    let before = pane(&t).updated_at;
    for event in [
        started("a"),
        asking("a"),
        tool("a"),
        main_replied(&["a"]),
        sub(SubagentEvent::Finished { id: "a".into() }),
        AttentionEvent::Agent(AgentSignal::UserPrompt),
        AttentionEvent::Agent(AgentSignal::PermissionPrompt),
        AttentionEvent::Agent(AgentSignal::SessionReset),
    ] {
        assert_eq!(send(&mut t, event.clone(), now), None, "{event:?}");
        assert!(!pane(&t).unread, "{event:?}");
        assert_eq!(pane(&t).state, AgentState::Idle, "{event:?}");
        assert_eq!(pane(&t).updated_at, before, "{event:?}");
    }
}

fn busy(t: &mut AttentionTracker, now: Instant) {
    send(t, main_replied(&["a"]), now);
    send(t, permission(), now);
}

fn assert_reset(t: &AttentionTracker, now: Instant) {
    assert_eq!(listed(t, now), 0);
    assert!(!pane(t).main_replied && !pane(t).permission);
}

#[test]
fn session_reset_and_pid_change_clear_the_list() {
    let now = Instant::now();
    let mut t = AttentionTracker::new();
    busy(&mut t, now);
    send(
        &mut t,
        AttentionEvent::Agent(AgentSignal::SessionReset),
        now,
    );
    assert_reset(&t, now);

    busy(&mut t, now);
    t.bind_agents(&[(1, 100)]);
    t.bind_agents(&[(1, 100)]);
    assert_eq!(listed(&t, now), 1, "same agent");
    assert!(pane(&t).main_replied && pane(&t).permission);
    t.bind_agents(&[(1, 200)]);
    assert_reset(&t, now);
    // The new pid is remembered: the next scan does not reset again.
    busy(&mut t, now);
    t.bind_agents(&[(1, 200)]);
    assert_eq!(listed(&t, now), 1);
    // The agent is gone.
    t.bind_agents(&[]);
    assert_reset(&t, now);
    // And the pane is unbound again.
    busy(&mut t, now);
    t.bind_agents(&[]);
    assert_eq!(listed(&t, now), 1);
}

#[test]
fn a_pane_bound_before_its_first_event_is_remembered() {
    let now = Instant::now();
    let mut t = AttentionTracker::new();
    t.bind_agents(&[(1, 100)]);
    assert_eq!(pane(&t).updated_at, None);
    busy(&mut t, now);
    t.bind_agents(&[]);
    assert_reset(&t, now);
}

#[test]
fn never_bound_pane_keeps_it() {
    let now = Instant::now();
    let mut t = AttentionTracker::new();
    busy(&mut t, now);
    t.bind_agents(&[]);
    t.bind_agents(&[(2, 100)]);
    assert_eq!(listed(&t, now), 1);
    assert!(pane(&t).main_replied && pane(&t).permission);
}

#[test]
fn answer_input_accepts_enter_escape_digits() {
    let fixed: [&[u8]; 6] = [
        b"\r",
        b"\x1b",
        b"\x1b[13u",
        b"\x1b[13;1u",
        b"\x1b[27u",
        b"\x1b[27;1u",
    ];
    for bytes in fixed {
        assert!(is_answer_input(bytes), "{bytes:?}");
    }
    for digit in b'0'..=b'9' {
        assert!(is_answer_input(&[digit]), "{digit}");
    }
}

#[test]
fn answer_input_rejects_navigation_and_text() {
    let rejected: [&str; 9] = [
        "\x1b[A",
        "\x1b[B",
        "\x1bOA",
        "\x1b[13;2u",
        "12",
        "y",
        "ñ",
        "hello\r",
        "",
    ];
    for text in rejected {
        assert!(!is_answer_input(text.as_bytes()), "{text:?}");
    }
}
