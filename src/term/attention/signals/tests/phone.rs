//! What the phone is told: it must end up in step with the desktop's prompt.

use super::*;

type Told = Vec<(String, String)>;

fn tell(t: &mut AttentionTracker, event: AttentionEvent, now: Instant) -> Told {
    let mut told = Told::new();
    t.apply_reporting(1, event, false, true, now, &mut |s, m| {
        told.push((s.into(), m.into()))
    });
    told
}

fn answered(t: &mut AttentionTracker, now: Instant) -> (bool, Told) {
    let mut told = Told::new();
    let changed = t.answer_reporting(1, now, &mut |s, m| told.push((s.into(), m.into())));
    (changed, told)
}

fn report(state: &str, message: &str) -> Told {
    vec![(state.into(), message.into())]
}

/// Subagents `ids` ask, then the prompt arrives.
fn prompted(ids: &[&str], now: Instant) -> AttentionTracker {
    let mut t = AttentionTracker::new();
    for id in ids {
        assert!(tell(&mut t, asking(id), now).is_empty());
    }
    assert_eq!(
        tell(&mut t, permission(), now),
        report("needs-input", "Allow?")
    );
    t
}

#[test]
fn an_answer_that_releases_the_prompt_reports_working() {
    let now = Instant::now();
    for viewed in [false, true] {
        let mut t = prompted(&["a"], now);
        if viewed {
            t.clear(1);
        }
        assert_eq!(answered(&mut t, now), (true, report("working", "")));
        // Only once.
        assert_eq!(answered(&mut t, now), (false, vec![]));
    }
}

#[test]
fn an_answer_that_only_clears_a_mark_reports_nothing() {
    let now = Instant::now();
    let mut t = prompted(&["a", "b"], now);
    assert_eq!(answered(&mut t, now), (true, vec![]));
    assert_eq!(answered(&mut t, now), (true, report("working", "")));
    // A mark without a prompt yet.
    let mut t = AttentionTracker::new();
    tell(&mut t, asking("a"), now);
    assert_eq!(answered(&mut t, now), (true, vec![]));
}

#[test]
fn a_signal_that_releases_the_prompt_reports_working() {
    let now = Instant::now();
    let finished = sub(SubagentEvent::Finished { id: "a".into() });
    for event in [tool("a"), finished, main_replied(&["b"])] {
        let mut t = prompted(&["a"], now);
        assert_eq!(
            tell(&mut t, event.clone(), now),
            report("working", ""),
            "{event:?}"
        );
        assert!(tell(&mut t, event, now).is_empty(), "only once");
    }
}

#[test]
fn a_signal_that_keeps_or_drops_the_prompt_reports_nothing() {
    let now = Instant::now();
    let reset = AttentionEvent::Agent(AgentSignal::SessionReset);
    for event in [tool("b"), main_replied(&["a"]), reset] {
        let mut t = prompted(&["a"], now);
        assert!(tell(&mut t, event.clone(), now).is_empty(), "{event:?}");
    }
}

#[test]
fn working_is_not_reported_while_the_desktop_holds_the_prompt() {
    let now = Instant::now();
    for viewed in [false, true] {
        let mut t = prompted(&["a"], now);
        if viewed {
            t.clear(1);
        }
        assert!(tell(&mut t, working(None), now).is_empty());
    }
}

#[test]
fn other_reports_are_forwarded_as_they_are() {
    let now = Instant::now();
    // A main-session prompt is ended by its own next report.
    let mut t = prompted(&[], now);
    assert_eq!(tell(&mut t, working(None), now), report("working", ""));
    // So is a held prompt, by anything but working.
    for (s, label) in [(AgentState::Done, "done"), (AgentState::Idle, "idle")] {
        let mut t = prompted(&["a"], now);
        assert_eq!(tell(&mut t, state(s, None), now), report(label, ""));
    }
    // Reports do not wait for the tracker to change: a repeat is still sent.
    let mut t = AttentionTracker::new();
    for _ in 0..2 {
        assert_eq!(tell(&mut t, working(None), now), report("working", ""));
    }
    assert!(tell(&mut t, AttentionEvent::Bell, now).is_empty());
}
