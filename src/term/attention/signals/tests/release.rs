//! A prompt must still be released after the pane was viewed, or when reconciling drops the
//! last asker.

use super::*;

/// A prompt that alerted while the user was away; then the user looks at the pane.
fn viewed_prompt(now: Instant) -> AttentionTracker {
    let mut t = AttentionTracker::new();
    send(&mut t, main_replied(&["a"]), now);
    send(&mut t, asking("a"), now);
    assert!(send(&mut t, permission(), now).is_some());
    t.clear(1);
    assert_eq!(pane(&t).state, AgentState::Idle);
    assert!(pane(&t).permission && pane(&t).subagents.any_asking());
    t
}

#[test]
fn clear_then_answer_returns_to_working_and_keeps_background() {
    let now = Instant::now();
    let mut t = viewed_prompt(now);
    let later = now + Duration::from_secs(5);
    assert!(t.answer(1, later));
    let p = pane(&t);
    assert_eq!(p.state, AgentState::Working);
    assert!(!p.permission && !p.unread && p.main_replied);
    assert_eq!(p.updated_at, Some(later));
}

#[test]
fn clear_then_main_working_is_still_held() {
    let now = Instant::now();
    let mut t = viewed_prompt(now);
    assert_eq!(send(&mut t, working(Some("Read: a.rs")), now), None);
    assert_eq!(pane(&t).state, AgentState::Idle);
    assert!(pane(&t).permission && pane(&t).subagents.any_asking());
    assert_eq!(pane(&t).activity, None);
}

#[test]
fn reconcile_dropping_the_only_asker_returns_to_working() {
    let now = Instant::now();
    for viewed in [false, true] {
        let mut t = AttentionTracker::new();
        send(&mut t, asking("a"), now);
        send(&mut t, permission(), now);
        if viewed {
            t.clear(1);
        }
        let later = now + Duration::from_secs(5);
        assert_eq!(send(&mut t, main_replied(&["b"]), later), None);
        let p = pane(&t);
        assert_eq!(p.state, AgentState::Working, "viewed: {viewed}");
        assert!(!p.permission && !p.unread && p.main_replied);
        assert_eq!(p.updated_at, Some(later));
    }
}

/// The stale-working rule reads `updated_at`: a resumed pane must not look old.
#[test]
fn a_release_by_a_subagent_signal_restarts_the_age() {
    let now = Instant::now();
    let later = now + Duration::from_secs(300);
    for event in [tool("a"), sub(SubagentEvent::Finished { id: "a".into() })] {
        let mut t = AttentionTracker::new();
        send(&mut t, asking("a"), now);
        send(&mut t, permission(), now);
        assert_eq!(send(&mut t, event.clone(), later), None, "{event:?}");
        assert_eq!(pane(&t).state, AgentState::Working);
        assert_eq!(pane(&t).updated_at, Some(later), "{event:?}");
    }
}

#[test]
fn reconcile_keeping_the_asker_or_a_main_prompt_stays() {
    let now = Instant::now();
    let mut t = AttentionTracker::new();
    send(&mut t, asking("a"), now);
    send(&mut t, permission(), now);
    send(&mut t, main_replied(&["a"]), now);
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission);

    // Nothing was asking: the prompt belongs to the main session.
    let mut t = AttentionTracker::new();
    send(&mut t, permission(), now);
    send(&mut t, main_replied(&[]), now);
    assert_eq!(pane(&t).state, AgentState::NeedsInput);
    assert!(pane(&t).permission);
}

#[test]
fn a_bell_or_notification_repeating_the_prompt_keeps_it() {
    let now = Instant::now();
    let osc = AttentionEvent::Notify {
        title: None,
        body: "Claude needs your permission".into(),
    };
    for event in [osc, AttentionEvent::Bell] {
        for viewed in [false, true] {
            let mut t = AttentionTracker::new();
            send(&mut t, asking("a"), now);
            assert!(send(&mut t, permission(), now).is_some());
            if viewed {
                t.clear(1);
            }
            assert_eq!(send(&mut t, event.clone(), now), None, "{event:?}");
            assert!(pane(&t).permission, "{event:?}");
            assert_eq!(send(&mut t, working(None), now), None);
            assert_ne!(pane(&t).state, AgentState::Working, "{event:?}");
            assert!(t.answer(1, now), "{event:?}");
            assert_eq!(pane(&t).state, AgentState::Working);
            assert!(!pane(&t).permission && !pane(&t).unread);
        }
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
