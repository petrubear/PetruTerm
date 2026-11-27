use super::*;

fn start(id: &str) -> SubagentEvent {
    SubagentEvent::Started {
        id: id.into(),
        agent_type: "Explore".into(),
    }
}

fn tool(id: &str, agent_type: &str) -> SubagentEvent {
    SubagentEvent::Tool {
        id: id.into(),
        agent_type: agent_type.into(),
        text: Some("Bash: ls".into()),
    }
}

fn ask(id: &str) -> SubagentEvent {
    SubagentEvent::Asking {
        id: id.into(),
        agent_type: "Explore".into(),
    }
}

fn finish(id: &str) -> SubagentEvent {
    SubagentEvent::Finished { id: id.into() }
}

fn ids(list: &SubagentList, now: Instant) -> Vec<String> {
    list.visible(now).map(|s| s.id.clone()).collect()
}

fn first(list: &SubagentList, now: Instant) -> Subagent {
    list.visible(now).next().unwrap().clone()
}

#[test]
fn start_tool_finish() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&tool("a", "Explore"), now);
    assert_eq!(ids(&list, now), ["a"]);
    assert_eq!(first(&list, now).tool.as_deref(), Some("Bash: ls"));
    list.apply(&finish("a"), now);
    assert_eq!(list.running_count(now), 0);
    assert_eq!(list.visible(now).count(), 1);
    list.clear();
    assert_eq!(list.visible(now).count(), 0);
}

#[test]
fn unknown_finish_is_ignored_and_reconcile_clears_a_late_start() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    list.apply(&finish("a"), now);
    assert_eq!(list.visible(now).count(), 0);
    list.apply(&start("a"), now);
    assert_eq!(list.running_count(now), 1);
    list.reconcile(&[], now);
    assert_eq!(list.running_count(now), 0);
}

#[test]
fn reconcile_creates_revives_and_describes() {
    let now = Instant::now();
    let later = now + Duration::from_secs(60);
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&finish("a"), now);
    list.apply(&start("b"), now);
    list.apply(&ask("b"), now);
    let listed = |id: &str, d: Option<&str>| RunningAgent {
        id: id.into(),
        agent_type: "Explore".into(),
        description: d.map(String::from),
    };
    list.reconcile(&[listed("a", Some("Find it")), listed("c", None)], later);
    assert_eq!(ids(&list, later), ["a", "b", "c"]);
    assert_eq!(list.running_count(later), 2);
    assert!(!list.any_asking());
    assert_eq!(first(&list, later).description.as_deref(), Some("Find it"));
    // A missing description does not erase a known one.
    list.reconcile(&[listed("a", None)], later);
    assert_eq!(first(&list, later).description.as_deref(), Some("Find it"));
}

#[test]
fn events_after_finish_are_ignored() {
    let now = Instant::now();
    let later = now + Duration::from_secs(5);
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&finish("a"), now);
    list.apply(&tool("a", "Explore"), later);
    list.apply(&ask("a"), later);
    list.apply(
        &SubagentEvent::Launched {
            id: "a".into(),
            agent_type: "Explore".into(),
            description: Some("late".into()),
        },
        later,
    );
    let a = first(&list, later);
    assert_eq!(a.finished_at, Some(now));
    assert_eq!((a.tool, a.description, a.asked_at), (None, None, None));
    list.apply(&start("a"), later);
    let a = first(&list, later);
    assert_eq!(a.finished_at, None);
    assert_eq!(a.started, later);
    assert_eq!(list.running_count(later), 1);
}

#[test]
fn empty_type_never_creates() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    let id = || "a".to_string();
    let empty = String::new;
    for event in [
        SubagentEvent::Launched {
            id: id(),
            agent_type: empty(),
            description: None,
        },
        tool("a", ""),
        SubagentEvent::Asking {
            id: id(),
            agent_type: empty(),
        },
    ] {
        list.apply(&event, now);
    }
    assert_eq!(list.visible(now).count(), 0);
    // A known entry still takes events without a type.
    list.apply(&start("a"), now);
    list.apply(&tool("a", ""), now);
    let a = first(&list, now);
    assert_eq!(a.agent_type, "Explore");
    assert!(a.tool.is_some());
}

#[test]
fn start_and_reconcile_create_untyped_entries_as_agent() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    list.apply(
        &SubagentEvent::Started {
            id: "a".into(),
            agent_type: String::new(),
        },
        now,
    );
    assert_eq!(first(&list, now).agent_type, "agent");
    let listed = |id: &str| RunningAgent {
        id: id.into(),
        agent_type: String::new(),
        description: None,
    };
    list.reconcile(&[listed("a"), listed("b")], now);
    let types: Vec<&str> = list.visible(now).map(|s| s.agent_type.as_str()).collect();
    assert_eq!(types, ["agent", "agent"]);
    assert_eq!(list.running_count(now), 2);
}

#[test]
fn non_start_events_create_unknown_entries() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    list.apply(&tool("a", "Explore"), now);
    list.apply(&ask("b"), now);
    list.apply(
        &SubagentEvent::Launched {
            id: "c".into(),
            agent_type: "Plan".into(),
            description: Some("Plan it".into()),
        },
        now,
    );
    assert_eq!(ids(&list, now), ["a", "b", "c"]);
    assert!(list.any_asking());
    let c = list.visible(now).last().unwrap();
    assert_eq!(c.description.as_deref(), Some("Plan it"));
}

#[test]
fn finished_entries_drop_only_when_none_run() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&start("b"), now);
    list.apply(&finish("a"), now);
    list.drop_finished_if_idle(now);
    assert_eq!(ids(&list, now), ["a", "b"]);
    list.apply(&finish("b"), now);
    list.drop_finished_if_idle(now);
    assert_eq!(list.visible(now).count(), 0);
}

#[test]
fn silent_entry_expires_after_30_minutes() {
    let now = Instant::now();
    let almost = now + EXPIRY - Duration::from_secs(1);
    let expired = now + EXPIRY;
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&start("b"), now);
    list.apply(&tool("b", ""), almost);
    assert_eq!(list.running_count(almost), 2);
    assert_eq!(ids(&list, expired), ["b"]);
    assert_eq!(list.running_count(expired), 1);
    // Finished entries do not expire.
    list.apply(&finish("b"), almost);
    assert_eq!(ids(&list, expired + EXPIRY), ["b"]);
}

#[test]
fn fifty_starts_keep_32() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    for i in 0..50 {
        list.apply(&start(&format!("a{i}")), now);
    }
    let kept: Vec<String> = (0..MAX_SUBAGENTS).map(|i| format!("a{i}")).collect();
    assert_eq!(ids(&list, now), kept);
    list.apply(&finish("a7"), now);
    list.apply(&finish("a3"), now);
    list.apply(&start("new"), now);
    let after = ids(&list, now);
    assert_eq!(after.len(), MAX_SUBAGENTS);
    // The oldest finished entry (by start order) makes room; the new one goes last.
    assert!(!after.contains(&"a3".to_string()));
    assert!(after.contains(&"a7".to_string()));
    assert_eq!(after.last().unwrap(), "new");
}

#[test]
fn oldest_ask_is_answered_first() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    assert!(!list.answer_oldest_ask(now));
    list.apply(&start("a"), now);
    list.apply(&start("b"), now);
    list.apply(&ask("b"), now + Duration::from_secs(1));
    list.apply(&ask("a"), now + Duration::from_secs(2));
    assert!(list.answer_oldest_ask(now));
    let asking = |list: &SubagentList| -> Vec<String> {
        list.visible(now)
            .filter(|s| s.asked_at.is_some())
            .map(|s| s.id.clone())
            .collect()
    };
    assert_eq!(asking(&list), ["a"]);
    list.apply(&tool("a", ""), now + Duration::from_secs(3));
    assert!(!list.any_asking());
    list.apply(&ask("a"), now + Duration::from_secs(4));
    list.apply(&finish("a"), now + Duration::from_secs(5));
    assert!(!list.any_asking());
    assert!(!list.answer_oldest_ask(now));
}

#[test]
fn reconcile_at_the_cap_never_evicts_a_listed_entry() {
    let now = Instant::now();
    let mut list = SubagentList::default();
    for i in 0..MAX_SUBAGENTS {
        list.apply(&start(&format!("a{i}")), now);
        list.apply(&finish(&format!("a{i}")), now);
    }
    let listed = |id: &str| RunningAgent {
        id: id.into(),
        agent_type: "Explore".into(),
        description: None,
    };
    list.reconcile(&[listed("new"), listed("a0")], now);
    let after = ids(&list, now);
    assert_eq!(after.first().unwrap(), "a0");
    assert_eq!(after.last().unwrap(), "new");
    assert_eq!(list.running_count(now), 2);
}

#[test]
fn expired_entries_free_their_slots() {
    let now = Instant::now();
    let later = now + EXPIRY;
    let mut list = SubagentList::default();
    for i in 0..MAX_SUBAGENTS {
        list.apply(&start(&format!("a{i}")), now);
    }
    list.apply(&start("new"), later);
    assert_eq!(ids(&list, later), ["new"]);
    // The event's own entry is gone too: it is unknown, so a finish does nothing and a
    // typed event recreates it.
    let much_later = later + EXPIRY;
    list.apply(&finish("new"), much_later);
    assert_eq!(ids(&list, much_later), Vec::<String>::new());
    list.apply(&tool("new", "Explore"), much_later);
    assert_eq!(first(&list, much_later).started, much_later);
}

#[test]
fn a_pending_ask_never_expires() {
    let now = Instant::now();
    let later = now + EXPIRY;
    let mut list = SubagentList::default();
    list.apply(&ask("a"), now);
    assert_eq!(ids(&list, later), ["a"]);
    assert_eq!(list.running_count(later), 1);
    list.apply(&start("b"), later);
    assert_eq!(ids(&list, later), ["a", "b"]);
    assert!(list.any_asking());
    // The authoritative list still finishes it.
    list.reconcile(&[], later);
    assert!(!list.any_asking());
    assert_eq!(list.running_count(later), 0);
    assert_eq!(first(&list, later).finished_at, Some(later));
}

#[test]
fn reconcile_keeps_a_listed_silent_entry() {
    let now = Instant::now();
    let later = now + EXPIRY;
    let mut list = SubagentList::default();
    list.apply(&start("a"), now);
    list.apply(&start("b"), now);
    list.reconcile(
        &[RunningAgent {
            id: "a".into(),
            agent_type: "Explore".into(),
            description: None,
        }],
        later,
    );
    assert_eq!(ids(&list, later), ["a"]);
    let a = first(&list, later);
    assert_eq!(a.started, now);
    assert_eq!(list.running_count(later), 1);
}

#[test]
fn an_answered_entry_does_not_expire_at_once() {
    let now = Instant::now();
    let later = now + EXPIRY + Duration::from_secs(1);
    let mut list = SubagentList::default();
    list.apply(&ask("a"), now);
    assert!(list.answer_oldest_ask(later));
    assert_eq!(ids(&list, later), ["a"]);
    assert_eq!(list.running_count(later), 1);
}
