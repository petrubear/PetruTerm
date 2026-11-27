//! What a sidebar agent card shows about its subagents. Pure logic, no UI. See
//! `specs/006-subagent-activity-cards/`.

// Used by the gpui binary only; the wgpu binary compiles this module but never calls it.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use super::{apply_detail, ActivityDetail, SubagentList};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentMark {
    Running,
    /// Waiting for the user to allow something.
    Waiting,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentView {
    pub mark: SubagentMark,
    pub agent_type: String,
    pub description: Option<String>,
    /// Latest tool text.
    pub tool: Option<String>,
    /// Since it started, or since it finished when done.
    pub age: Duration,
}

/// The subagents of a pane in start order, with their text filtered by the activity detail
/// level. `permission` is whether the pane is waiting on a permission prompt.
pub fn subagent_views(
    list: &SubagentList,
    now: Instant,
    detail: ActivityDetail,
    permission: bool,
) -> Vec<SubagentView> {
    list.visible(now)
        .map(|s| {
            let mark = if s.finished_at.is_some() {
                SubagentMark::Done
            } else if permission && s.asked_at.is_some() {
                SubagentMark::Waiting
            } else {
                SubagentMark::Running
            };
            SubagentView {
                mark,
                agent_type: s.agent_type.clone(),
                description: s
                    .description
                    .clone()
                    .filter(|_| detail == ActivityDetail::Full),
                tool: s.tool.as_deref().and_then(|t| apply_detail(detail, t)),
                age: now.saturating_duration_since(s.finished_at.unwrap_or(s.started)),
            }
        })
        .collect()
}

fn count(views: &[SubagentView], mark: SubagentMark) -> usize {
    views.iter().filter(|v| v.mark == mark).count()
}

/// One line for the whole group: `3 done`, `2 running, 1 needs you`, `1 of 3 done`, `2 running`.
pub fn subagent_summary(views: &[SubagentView]) -> String {
    let total = views.len();
    let done = count(views, SubagentMark::Done);
    let waiting = count(views, SubagentMark::Waiting);
    let running = count(views, SubagentMark::Running);
    if done == total {
        format!("{done} done")
    } else if waiting > 0 && running > 0 {
        format!("{running} running, {waiting} needs you")
    } else if waiting > 0 {
        format!("{waiting} needs you")
    } else if done > 0 {
        format!("{done} of {total} done")
    } else {
        format!("{running} running")
    }
}

/// Card body while the main turn has replied and subagents still run.
pub fn waiting_body(views: &[SubagentView]) -> String {
    let n = views.len() - count(views, SubagentMark::Done);
    let s = if n == 1 { "" } else { "s" };
    format!("Waiting for {n} subagent{s}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::agents::SubagentEvent;

    fn started(list: &mut SubagentList, id: &str, now: Instant) {
        list.apply(
            &SubagentEvent::Started {
                id: id.into(),
                agent_type: "Explore".into(),
            },
            now,
        );
    }

    fn asking(list: &mut SubagentList, id: &str, now: Instant) {
        list.apply(
            &SubagentEvent::Asking {
                id: id.into(),
                agent_type: "Explore".into(),
            },
            now,
        );
    }

    fn finished(list: &mut SubagentList, id: &str, now: Instant) {
        list.apply(&SubagentEvent::Finished { id: id.into() }, now);
    }

    fn views(list: &SubagentList, now: Instant, permission: bool) -> Vec<SubagentView> {
        subagent_views(list, now, ActivityDetail::Full, permission)
    }

    fn marked(marks: &[SubagentMark]) -> Vec<SubagentView> {
        marks
            .iter()
            .map(|&mark| SubagentView {
                mark,
                agent_type: "Explore".into(),
                description: None,
                tool: None,
                age: Duration::ZERO,
            })
            .collect()
    }

    #[test]
    fn marks_need_permission_to_wait() {
        use SubagentMark::{Done, Running, Waiting};
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut list = SubagentList::default();
        started(&mut list, "a", at(0));
        started(&mut list, "b", at(2));
        started(&mut list, "c", at(4));
        asking(&mut list, "a", at(5));
        finished(&mut list, "c", at(7));
        let marks = |permission| -> Vec<_> {
            views(&list, at(10), permission)
                .iter()
                .map(|v| (v.mark, v.age.as_secs()))
                .collect()
        };
        // age counts from the start, or from the finish when done
        assert_eq!(marks(true), [(Waiting, 10), (Running, 8), (Done, 3)]);
        assert_eq!(marks(false), [(Running, 10), (Running, 8), (Done, 3)]);
    }

    #[test]
    fn detail_levels_filter_text() {
        let now = Instant::now();
        let mut list = SubagentList::default();
        list.apply(
            &SubagentEvent::Launched {
                id: "a".into(),
                agent_type: "Explore".into(),
                description: Some("Find usages".into()),
            },
            now,
        );
        list.apply(
            &SubagentEvent::Tool {
                id: "a".into(),
                agent_type: "Explore".into(),
                text: Some("Bash: cargo test".into()),
            },
            now,
        );
        let at = |detail| {
            let v = subagent_views(&list, now, detail, false).remove(0);
            assert_eq!(v.agent_type, "Explore");
            (v.description, v.tool)
        };
        assert_eq!(
            at(ActivityDetail::Full),
            (Some("Find usages".into()), Some("Bash: cargo test".into()))
        );
        assert_eq!(at(ActivityDetail::Tool), (None, Some("Bash".into())));
        assert_eq!(at(ActivityDetail::Off), (None, None));
    }

    #[test]
    fn expired_entries_are_not_shown() {
        let t0 = Instant::now();
        let mut list = SubagentList::default();
        started(&mut list, "a", t0);
        assert!(views(&list, t0 + crate::term::agents::EXPIRY, false).is_empty());
    }

    #[test]
    fn summaries() {
        use SubagentMark::{Done, Running, Waiting};
        let s = |marks: &[SubagentMark]| subagent_summary(&marked(marks));
        assert_eq!(s(&[Done, Done, Done]), "3 done");
        assert_eq!(
            s(&[Running, Running, Waiting, Done]),
            "2 running, 1 needs you"
        );
        assert_eq!(s(&[Waiting, Done]), "1 needs you");
        assert_eq!(s(&[Done, Running, Running]), "1 of 3 done");
        assert_eq!(s(&[Running, Running]), "2 running");
    }

    #[test]
    fn waiting_body_counts_unfinished_subagents() {
        use SubagentMark::{Done, Running, Waiting};
        let s = |marks: &[SubagentMark]| waiting_body(&marked(marks));
        assert_eq!(s(&[Running, Done]), "Waiting for 1 subagent");
        assert_eq!(s(&[Running, Waiting, Done]), "Waiting for 2 subagents");
    }
}
