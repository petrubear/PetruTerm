//! Per-pane "does this pane need the user" tracking, shared by both binaries (wgpu `Mux` and
//! gpui `GpuiShellRoot`). Pure state, no UI and no window dependencies.
//!
//! State is keyed by terminal id, never by tab index or position: tabs can be reordered
//! (gpui drag-and-drop) and wgpu archives inactive workspaces, so positions are not stable.
//! Tab / workspace indicators are derived by aggregating terminal ids at render time.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::agents::{AgentSignal, SubagentList};

mod signals;
pub use signals::is_answer_input;

/// Color of the unread tab dot and the pane ring (warm orange, distinct from accent colors).
pub const ATTENTION_COLOR: [f32; 4] = [1.0, 0.65, 0.2, 1.0];

/// Minimum gap between two accepted attention events from the same pane. Agents and scripts
/// can print notification sequences in a loop, and the text is untrusted.
const MIN_EVENT_GAP: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Idle,
    Working,
    NeedsInput,
    Done,
}

impl AgentState {
    /// Name used on the control socket and the remote protocol.
    pub fn label(self) -> &'static str {
        match self {
            AgentState::Idle => "idle",
            AgentState::Working => "working",
            AgentState::NeedsInput => "needs-input",
            AgentState::Done => "done",
        }
    }

    fn rank(self) -> u8 {
        match self {
            AgentState::Idle => 0,
            AgentState::Working => 1,
            AgentState::Done => 2,
            AgentState::NeedsInput => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttentionEvent {
    /// OSC 9 / 99 / 777 notification from the program running in the pane.
    Notify {
        title: Option<String>,
        body: String,
    },
    Bell,
    /// Explicit state reported by an agent hook (`petruterm hook` / `petruterm notify`).
    State {
        state: AgentState,
        title: Option<String>,
        message: Option<String>,
        /// What the agent is doing right now; kept only while `Working`.
        activity: Option<String>,
    },
    /// A subagent or session report from an agent hook. Never alerts.
    Agent(AgentSignal),
    /// The agent is waiting for the user to allow something.
    Permission {
        title: Option<String>,
        message: Option<String>,
    },
}

/// A native notification the caller should deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub title: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct PaneAttention {
    pub state: AgentState,
    /// Set when an event arrived while the user was not looking at the pane.
    pub unread: bool,
    pub last_message: Option<String>,
    /// Current action of a working agent; separate from `last_message` so it never outlives
    /// the `Working` state or reaches notifications and the remote protocol.
    pub activity: Option<String>,
    /// When the last accepted event changed this pane's state or message.
    pub updated_at: Option<Instant>,
    last_event_at: Option<Instant>,
    pub subagents: SubagentList,
    /// The main turn replied while subagents were still running.
    #[cfg_attr(not(test), allow(dead_code))] // gpui only; the wgpu bin does not read it
    pub main_replied: bool,
    /// The pane is waiting on a permission prompt.
    pub permission: bool,
    last_answer: Option<Instant>,
    agent_pid: Option<u32>,
}

impl PaneAttention {
    fn new() -> Self {
        Self {
            state: AgentState::Idle,
            unread: false,
            last_message: None,
            activity: None,
            updated_at: None,
            last_event_at: None,
            subagents: SubagentList::default(),
            main_replied: false,
            permission: false,
            last_answer: None,
            agent_pid: None,
        }
    }
}

/// Highest-priority state and unread flag across a set of panes (a tab or a workspace).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Aggregate {
    pub state: AgentState,
    pub unread: bool,
}

#[derive(Default)]
pub struct AttentionTracker {
    panes: HashMap<usize, PaneAttention>,
}

impl AttentionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an event for `terminal_id`.
    ///
    /// `observed` is true when the user is looking at the pane right now (it is the focused
    /// pane of the active tab and the window is active). `bell_attention` is the
    /// `agents.bell_attention` setting. Returns an [`Alert`] when a native notification
    /// should be shown.
    pub fn apply(
        &mut self,
        terminal_id: usize,
        event: AttentionEvent,
        observed: bool,
        bell_attention: bool,
        now: Instant,
    ) -> Option<Alert> {
        let (title, body) = match event {
            AttentionEvent::State {
                state,
                title,
                message,
                activity,
            } => return self.apply_report(terminal_id, state, title, message, activity, observed),
            AttentionEvent::Permission { title, message } => {
                return self.apply_permission(terminal_id, title, message, observed, now)
            }
            AttentionEvent::Agent(signal) => {
                self.apply_signal(terminal_id, signal, now);
                return None;
            }
            AttentionEvent::Notify { title, body } => (title, body),
            AttentionEvent::Bell if bell_attention => (None, "Bell".to_string()),
            AttentionEvent::Bell => return None,
        };
        let pane = self
            .panes
            .entry(terminal_id)
            .or_insert_with(PaneAttention::new);
        if pane
            .last_event_at
            .is_some_and(|t| now.saturating_duration_since(t) < MIN_EVENT_GAP)
        {
            return None;
        }
        pane.last_event_at = Some(now);
        pane.updated_at = Some(now);
        pane.state = AgentState::NeedsInput;
        pane.activity = None;
        pane.last_message = Some(body.clone());
        if observed {
            return None;
        }
        pane.unread = true;
        // With a permission prompt pending, this repeats it: no second alert.
        (!pane.permission).then_some(Alert { title, body })
    }

    /// Hook-reported state. Not rate-limited (hooks fire in quick bursts and each transition
    /// matters). `Working` / `Idle` mean the user just acted or the agent resumed, so the
    /// unread flag drops; `NeedsInput` / `Done` raise it unless the pane is being observed.
    fn apply_state(
        &mut self,
        terminal_id: usize,
        state: AgentState,
        title: Option<String>,
        message: Option<String>,
        activity: Option<String>,
        observed: bool,
    ) -> Option<Alert> {
        let pane = self
            .panes
            .entry(terminal_id)
            .or_insert_with(PaneAttention::new);
        pane.state = state;
        pane.updated_at = Some(Instant::now());
        if message.is_some() {
            pane.last_message = message.clone();
        }
        if state != AgentState::Working {
            pane.activity = None;
        } else if activity.is_some() {
            pane.activity = activity;
        }
        match state {
            AgentState::Idle | AgentState::Working => {
                pane.unread = false;
                None
            }
            AgentState::NeedsInput | AgentState::Done if observed => None,
            AgentState::NeedsInput | AgentState::Done => {
                pane.unread = true;
                let body = message.unwrap_or_else(|| {
                    match state {
                        AgentState::Done => "Finished",
                        _ => "Needs your input",
                    }
                    .to_string()
                });
                Some(Alert { title, body })
            }
        }
    }

    /// The user is now looking at this pane: clear its indicator.
    pub fn clear(&mut self, terminal_id: usize) {
        if let Some(pane) = self.panes.get_mut(&terminal_id) {
            pane.unread = false;
            if matches!(pane.state, AgentState::NeedsInput | AgentState::Done) {
                pane.state = AgentState::Idle;
            }
        }
    }

    /// The user came back to this pane: a finished turn has been seen, so `Done` becomes
    /// `Idle`. Anything else (including `NeedsInput`, which still wants an answer) is kept.
    /// Returns true when the state changed.
    #[cfg_attr(not(test), allow(dead_code))] // gpui only; the wgpu bin does not use it
    pub fn dismiss_done(&mut self, terminal_id: usize) -> bool {
        match self.panes.get_mut(&terminal_id) {
            Some(p) if p.state == AgentState::Done => {
                p.state = AgentState::Idle;
                p.unread = false;
                true
            }
            _ => false,
        }
    }

    /// Forget a closed pane.
    pub fn remove(&mut self, terminal_id: usize) {
        self.panes.remove(&terminal_id);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn get(&self, terminal_id: usize) -> Option<&PaneAttention> {
        self.panes.get(&terminal_id)
    }

    /// Current action of a working agent in this pane (cleared whenever it leaves `Working`).
    #[cfg_attr(not(test), allow(dead_code))] // gpui sidebar only; the wgpu bin does not use it
    pub fn activity(&self, terminal_id: usize) -> Option<&str> {
        self.panes
            .get(&terminal_id)
            .and_then(|p| p.activity.as_deref())
    }

    pub fn is_unread(&self, terminal_id: usize) -> bool {
        self.panes.get(&terminal_id).is_some_and(|p| p.unread)
    }

    /// Aggregate over the given panes. `None` when none of them has any attention state.
    pub fn aggregate(&self, ids: impl IntoIterator<Item = usize>) -> Option<Aggregate> {
        let mut agg: Option<Aggregate> = None;
        for pane in ids.into_iter().filter_map(|id| self.panes.get(&id)) {
            let cur = agg.get_or_insert(Aggregate {
                state: AgentState::Idle,
                unread: false,
            });
            if pane.state.rank() > cur.state.rank() {
                cur.state = pane.state;
            }
            cur.unread |= pane.unread;
        }
        agg
    }

    #[cfg_attr(not(test), allow(dead_code))] // gpui sidebar only; the wgpu bin does not use it
    /// Last message of the most urgent pane that has one (unread first, then by state).
    pub fn message_for(&self, ids: impl IntoIterator<Item = usize>) -> Option<&str> {
        ids.into_iter()
            .filter_map(|id| self.panes.get(&id))
            .filter(|p| p.last_message.is_some())
            .max_by_key(|p| (p.unread, p.state.rank()))
            .and_then(|p| p.last_message.as_deref())
    }

    /// Next unread pane after `current` in `order` (wrapping). `current` itself is considered
    /// last, so repeated presses cycle through every unread pane.
    pub fn next_unread(&self, order: &[usize], current: Option<usize>) -> Option<usize> {
        if order.is_empty() {
            return None;
        }
        let start = current
            .and_then(|c| order.iter().position(|&id| id == c))
            .map_or(0, |i| i + 1);
        (0..order.len())
            .map(|off| order[(start + off) % order.len()])
            .find(|&id| self.is_unread(id))
    }
}

/// Tracks which panes the user can see between ticks. `visible` is every pane of the active
/// tab (just the zoomed one when zoomed) while the window is active, empty otherwise. Returns
/// the panes that have just come into view (tab, workspace or zoom switch, or back to the
/// window), once per arrival.
#[cfg_attr(not(test), allow(dead_code))] // gpui only; the wgpu bin does not use it
pub fn newly_visible(seen: &mut Vec<usize>, visible: &[usize]) -> Vec<usize> {
    let arrived = visible
        .iter()
        .copied()
        .filter(|id| !seen.contains(id))
        .collect();
    seen.clear();
    seen.extend_from_slice(visible);
    arrived
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notify(body: &str) -> AttentionEvent {
        AttentionEvent::Notify {
            title: None,
            body: body.to_string(),
        }
    }

    #[test]
    fn unobserved_notify_marks_unread_and_alerts() {
        let mut t = AttentionTracker::new();
        let alert = t.apply(1, notify("hi"), false, false, Instant::now());
        assert_eq!(
            alert,
            Some(Alert {
                title: None,
                body: "hi".into()
            })
        );
        let p = t.get(1).unwrap();
        assert!(p.unread);
        assert_eq!(p.state, AgentState::NeedsInput);
        assert_eq!(p.last_message.as_deref(), Some("hi"));
    }

    #[test]
    fn observed_notify_does_not_alert_or_mark_unread() {
        let mut t = AttentionTracker::new();
        assert_eq!(t.apply(1, notify("hi"), true, false, Instant::now()), None);
        assert!(!t.is_unread(1));
    }

    #[test]
    fn bell_ignored_unless_enabled() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert_eq!(t.apply(1, AttentionEvent::Bell, false, false, now), None);
        assert!(t.get(1).is_none());
        let alert = t.apply(1, AttentionEvent::Bell, false, true, now);
        assert_eq!(alert.map(|a| a.body), Some("Bell".to_string()));
        assert!(t.is_unread(1));
    }

    fn state(state: AgentState, message: Option<&str>) -> AttentionEvent {
        AttentionEvent::State {
            state,
            title: Some("Claude Code".into()),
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

    #[test]
    fn dismiss_done_only_clears_a_finished_turn() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert!(!t.dismiss_done(1), "unknown pane");
        t.apply(1, state(AgentState::Done, None), true, false, now);
        assert_eq!(t.get(1).unwrap().state, AgentState::Done);
        assert!(t.dismiss_done(1));
        assert_eq!(t.get(1).unwrap().state, AgentState::Idle);
        assert!(!t.dismiss_done(1), "already idle");
        t.apply(2, working(Some("Bash: ls")), false, false, now);
        assert!(!t.dismiss_done(2));
        assert_eq!(t.get(2).unwrap().state, AgentState::Working);
        t.apply(
            3,
            state(AgentState::NeedsInput, Some("Allow?")),
            true,
            false,
            now,
        );
        assert!(
            !t.dismiss_done(3),
            "a pending question is not dismissed by looking"
        );
        assert_eq!(t.get(3).unwrap().state, AgentState::NeedsInput);
    }

    #[test]
    fn newly_visible_reports_each_arrival_once() {
        let mut seen = Vec::new();
        assert_eq!(newly_visible(&mut seen, &[1, 2]), vec![1, 2]);
        assert_eq!(
            newly_visible(&mut seen, &[1, 2]),
            Vec::<usize>::new(),
            "still there"
        );
        assert_eq!(newly_visible(&mut seen, &[3]), vec![3], "another tab");
        assert_eq!(
            newly_visible(&mut seen, &[]),
            Vec::<usize>::new(),
            "window inactive"
        );
        assert_eq!(
            newly_visible(&mut seen, &[3, 4]),
            vec![3, 4],
            "back in the window"
        );
        assert_eq!(
            newly_visible(&mut seen, &[4]),
            Vec::<usize>::new(),
            "a split was zoomed"
        );
        assert_eq!(newly_visible(&mut seen, &[3, 4]), vec![3], "and unzoomed");
    }

    #[test]
    fn activity_is_set_replaced_and_kept_while_working() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        t.apply(1, working(Some("Bash: ls")), false, false, now);
        assert_eq!(t.activity(1), Some("Bash: ls"));
        t.apply(1, working(Some("Read: a.rs")), false, false, now);
        assert_eq!(t.activity(1), Some("Read: a.rs"));
        t.apply(1, working(None), false, false, now);
        assert_eq!(t.activity(1), Some("Read: a.rs"));
        assert_eq!(t.activity(2), None);
    }

    #[test]
    fn activity_is_cleared_by_every_other_state_and_by_notifications() {
        let now = Instant::now();
        for s in [AgentState::NeedsInput, AgentState::Done, AgentState::Idle] {
            let mut t = AttentionTracker::new();
            t.apply(1, working(Some("Bash: ls")), false, false, now);
            t.apply(1, state(s, None), false, false, now);
            assert_eq!(t.activity(1), None, "{s:?}");
            // A new working event without activity does not bring the old one back.
            t.apply(1, working(None), false, false, now);
            assert_eq!(t.activity(1), None);
        }
        let mut t = AttentionTracker::new();
        t.apply(1, working(Some("Bash: ls")), false, false, now);
        t.apply(1, notify("hi"), false, false, now);
        assert_eq!(t.activity(1), None);
    }

    #[test]
    fn activity_is_dropped_with_the_pane_and_never_reaches_the_message() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        t.apply(1, working(Some("Bash: ls")), false, false, now);
        assert_eq!(t.get(1).unwrap().last_message, None);
        assert_eq!(t.message_for([1]), None);
        t.remove(1);
        assert_eq!(t.activity(1), None);
    }

    #[test]
    fn hook_states_drive_unread_and_alerts() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert_eq!(
            t.apply(1, state(AgentState::Working, None), false, false, now),
            None
        );
        assert_eq!(t.get(1).unwrap().state, AgentState::Working);
        assert!(!t.is_unread(1));
        let alert = t
            .apply(1, state(AgentState::Done, None), false, false, now)
            .unwrap();
        assert_eq!(alert.body, "Finished");
        assert_eq!(alert.title.as_deref(), Some("Claude Code"));
        assert!(t.is_unread(1));
        // The user answers: the next prompt clears the dot.
        t.apply(1, state(AgentState::Working, None), true, false, now);
        assert!(!t.is_unread(1));
    }

    #[test]
    fn hook_needs_input_uses_message_and_respects_observed() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        let alert = t
            .apply(
                1,
                state(AgentState::NeedsInput, Some("Allow Bash?")),
                false,
                false,
                now,
            )
            .unwrap();
        assert_eq!(alert.body, "Allow Bash?");
        assert_eq!(
            t.get(1).unwrap().last_message.as_deref(),
            Some("Allow Bash?")
        );
        assert_eq!(
            t.apply(2, state(AgentState::NeedsInput, None), true, false, now),
            None
        );
        assert!(!t.is_unread(2));
    }

    #[test]
    fn hook_states_are_not_rate_limited() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert!(t
            .apply(1, state(AgentState::NeedsInput, None), false, false, now)
            .is_some());
        assert!(t
            .apply(1, state(AgentState::Done, None), false, false, now)
            .is_some());
    }

    #[test]
    fn clear_keeps_working_state() {
        let mut t = AttentionTracker::new();
        t.apply(
            1,
            state(AgentState::Working, None),
            false,
            false,
            Instant::now(),
        );
        t.clear(1);
        assert_eq!(t.get(1).unwrap().state, AgentState::Working);
    }

    #[test]
    fn rate_limit_drops_rapid_events() {
        let mut t = AttentionTracker::new();
        let t0 = Instant::now();
        assert!(t.apply(1, notify("a"), false, false, t0).is_some());
        assert!(t
            .apply(
                1,
                notify("b"),
                false,
                false,
                t0 + Duration::from_millis(200)
            )
            .is_none());
        assert_eq!(t.get(1).unwrap().last_message.as_deref(), Some("a"));
        assert!(t
            .apply(
                1,
                notify("c"),
                false,
                false,
                t0 + Duration::from_millis(1100)
            )
            .is_some());
    }

    #[test]
    fn rate_limit_is_per_pane() {
        let mut t = AttentionTracker::new();
        let t0 = Instant::now();
        assert!(t.apply(1, notify("a"), false, false, t0).is_some());
        assert!(t.apply(2, notify("b"), false, false, t0).is_some());
    }

    #[test]
    fn clear_resets_unread_and_state() {
        let mut t = AttentionTracker::new();
        t.apply(1, notify("hi"), false, false, Instant::now());
        t.clear(1);
        let p = t.get(1).unwrap();
        assert!(!p.unread);
        assert_eq!(p.state, AgentState::Idle);
    }

    #[test]
    fn remove_forgets_pane() {
        let mut t = AttentionTracker::new();
        t.apply(1, notify("hi"), false, false, Instant::now());
        t.remove(1);
        assert!(t.get(1).is_none());
    }

    #[test]
    fn aggregate_takes_highest_priority_and_any_unread() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert_eq!(t.aggregate([1, 2]), None);
        t.apply(1, notify("x"), true, false, now); // NeedsInput, read
        t.apply(2, notify("y"), false, false, now); // NeedsInput, unread
        let agg = t.aggregate([1, 2, 3]).unwrap();
        assert_eq!(agg.state, AgentState::NeedsInput);
        assert!(agg.unread);
        let only_read = t.aggregate([1]).unwrap();
        assert!(!only_read.unread);
    }

    #[test]
    fn message_for_prefers_unread_then_urgent_state() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        assert_eq!(t.message_for([1, 2]), None);
        t.apply(1, state(AgentState::Done, Some("old")), true, false, now);
        t.apply(
            2,
            state(AgentState::NeedsInput, Some("ask")),
            false,
            false,
            now,
        );
        t.apply(3, state(AgentState::Working, None), false, false, now);
        assert_eq!(t.message_for([1, 2, 3]), Some("ask"));
        assert_eq!(t.message_for([1, 3]), Some("old"));
    }

    #[test]
    fn next_unread_cycles_and_wraps() {
        let mut t = AttentionTracker::new();
        let now = Instant::now();
        t.apply(2, notify("a"), false, false, now);
        t.apply(4, notify("b"), false, false, now);
        let order = [1, 2, 3, 4];
        assert_eq!(t.next_unread(&order, None), Some(2));
        assert_eq!(t.next_unread(&order, Some(2)), Some(4));
        assert_eq!(t.next_unread(&order, Some(4)), Some(2));
        assert_eq!(t.next_unread(&order, Some(1)), Some(2));
        t.clear(2);
        t.clear(4);
        assert_eq!(t.next_unread(&order, Some(1)), None);
        assert_eq!(t.next_unread(&[], None), None);
    }
}
