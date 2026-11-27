//! Tracker rules for agent signals and permission prompts. See
//! `specs/006-subagent-activity-cards/`.

use std::time::{Duration, Instant};

use super::{AgentState, Alert, AttentionEvent, AttentionTracker, PaneAttention};
use crate::term::agents::AgentSignal;

/// A permission notification arriving this soon after an answer is about the answered prompt.
pub const LATE_PROMPT: Duration = Duration::from_secs(2);

/// Whether `bytes`, sent by the user to a pane, can answer a permission prompt: exactly
/// Enter, Escape (legacy or Kitty protocol form) or one ASCII digit.
pub fn is_answer_input(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        b"\r" | b"\x1b" | [b'0'..=b'9'] | b"\x1b[13u" | b"\x1b[13;1u" | b"\x1b[27u" | b"\x1b[27;1u"
    )
}

impl AttentionEvent {
    /// State label and message to forward to the phone; `None` for events that are not a state.
    pub fn phone_report(&self) -> Option<(&'static str, &str)> {
        let (state, message) = match self {
            Self::State { state, message, .. } => (*state, message),
            Self::Permission { message, .. } => (AgentState::NeedsInput, message),
            Self::Notify { .. } | Self::Bell | Self::Agent(_) => return None,
        };
        Some((state.label(), message.as_deref().unwrap_or("")))
    }
}

impl PaneAttention {
    /// A subagent's prompt is pending, so a report of `state` from the main agent is ignored.
    fn holds(&self, state: AgentState) -> bool {
        state == AgentState::Working && self.permission && self.subagents.any_asking()
    }

    /// The permission prompt is gone and the agent carries on.
    fn resume(&mut self) {
        self.state = AgentState::Working;
        self.permission = false;
        self.unread = false;
    }

    /// Forget everything that belonged to the pane's agent session.
    fn reset_session(&mut self) {
        self.subagents.clear();
        self.main_replied = false;
        self.permission = false;
    }
}

impl AttentionTracker {
    /// [`Self::apply`] for the apps: `phone` gets `(state, message)` for a hook-reported state,
    /// except a `working` the desktop ignores because it holds a prompt, and `working` when a
    /// signal releases a prompt. Call it per event, in order.
    pub fn apply_reporting(
        &mut self,
        terminal_id: usize,
        event: AttentionEvent,
        observed: bool,
        bell_attention: bool,
        now: Instant,
        phone: &mut dyn FnMut(&str, &str),
    ) -> Option<Alert> {
        if let AttentionEvent::Agent(signal) = event {
            if self.apply_signal(terminal_id, signal, now) {
                phone(AgentState::Working.label(), "");
            }
            return None;
        }
        if let Some((state, message)) = event.phone_report() {
            let held = matches!(
                event,
                AttentionEvent::State { state, .. }
                    if self.panes.get(&terminal_id).is_some_and(|p| p.holds(state))
            );
            if !held {
                phone(state, message);
            }
        }
        self.apply(terminal_id, event, observed, bell_attention, now)
    }

    /// [`Self::answer`] for the apps: `phone` gets `working` when the answer releases the
    /// prompt, not when it only clears a subagent's mark.
    pub fn answer_reporting(
        &mut self,
        terminal_id: usize,
        now: Instant,
        phone: &mut dyn FnMut(&str, &str),
    ) -> bool {
        let prompted = self.panes.get(&terminal_id).is_some_and(|p| p.permission);
        let changed = self.answer(terminal_id, now);
        // `answer` ends a prompt only by releasing it.
        if prompted && !self.panes.get(&terminal_id).is_some_and(|p| p.permission) {
            phone(AgentState::Working.label(), "");
        }
        changed
    }

    fn pane_mut(&mut self, terminal_id: usize) -> &mut PaneAttention {
        self.panes
            .entry(terminal_id)
            .or_insert_with(PaneAttention::new)
    }

    /// A hook-reported state. Main agent activity does not end a subagent's permission prompt.
    pub(super) fn apply_report(
        &mut self,
        terminal_id: usize,
        state: AgentState,
        title: Option<String>,
        message: Option<String>,
        activity: Option<String>,
        observed: bool,
    ) -> Option<Alert> {
        let pane = self.pane_mut(terminal_id);
        if state != AgentState::NeedsInput {
            pane.main_replied = false;
        }
        if pane.holds(state) {
            return None;
        }
        pane.permission = false;
        self.apply_state(terminal_id, state, title, message, activity, observed)
    }

    /// A permission prompt: a needs-input report, unless the user has already answered it.
    pub(super) fn apply_permission(
        &mut self,
        terminal_id: usize,
        title: Option<String>,
        message: Option<String>,
        observed: bool,
        now: Instant,
    ) -> Option<Alert> {
        let pane = self.pane_mut(terminal_id);
        let just_answered = pane
            .last_answer
            .is_some_and(|t| now.saturating_duration_since(t) <= LATE_PROMPT);
        if just_answered && !pane.subagents.any_asking() {
            return None;
        }
        let alert = self.apply_report(
            terminal_id,
            AgentState::NeedsInput,
            title,
            message,
            None,
            observed,
        );
        self.pane_mut(terminal_id).permission = true;
        alert
    }

    /// Never alerts or marks unread; touches `updated_at` only when it releases a prompt.
    /// Returns true when it does.
    pub(super) fn apply_signal(
        &mut self,
        terminal_id: usize,
        signal: AgentSignal,
        now: Instant,
    ) -> bool {
        let pane = self.pane_mut(terminal_id);
        let was_asking = pane.subagents.any_asking();
        match signal {
            AgentSignal::Subagent { event } => pane.subagents.apply(&event, now),
            AgentSignal::MainReplied { running } => {
                pane.subagents.reconcile(&running, now);
                pane.main_replied = !running.is_empty();
                pane.activity = None;
            }
            AgentSignal::UserPrompt => pane.subagents.drop_finished_if_idle(now),
            AgentSignal::SessionReset => pane.reset_session(),
            // Only meaningful with its needs-input report (`AttentionEvent::Permission`).
            AgentSignal::PermissionPrompt => {}
        }
        // The last asker moved on or is gone, so the prompt is too.
        let released = pane.permission && was_asking && !pane.subagents.any_asking();
        if released {
            pane.resume();
            // Else the stale-working rule shows the resumed pane as idle at once.
            pane.updated_at = Some(now);
        }
        released
    }

    /// The user answered in this pane. Approval sends no hook event, so this clears the oldest
    /// pending request. Returns true when a mark or the state changed.
    pub fn answer(&mut self, terminal_id: usize, now: Instant) -> bool {
        let Some(pane) = self.panes.get_mut(&terminal_id) else {
            return false;
        };
        let cleared = pane.subagents.answer_oldest_ask(now);
        pane.last_answer = Some(now);
        // `Idle` with a prompt pending means the user has viewed it (`clear`).
        let waiting = matches!(pane.state, AgentState::NeedsInput | AgentState::Idle);
        if pane.subagents.any_asking() || !pane.permission || !waiting {
            return cleared;
        }
        pane.resume();
        pane.updated_at = Some(now);
        true
    }

    /// Tie each pane to the pid of its running agent, as `(terminal id, pid)`. A pane whose
    /// agent was replaced or is gone loses its session data.
    #[cfg_attr(not(test), allow(dead_code))] // gpui only; the wgpu bin does not scan agents
    pub fn bind_agents(&mut self, live: &[(usize, u32)]) {
        for (id, pane) in &mut self.panes {
            let current = live.iter().find(|(t, _)| t == id).map(|&(_, pid)| pid);
            if pane.agent_pid.is_some() && pane.agent_pid != current {
                pane.reset_session();
                pane.agent_pid = None;
            }
        }
        for &(id, pid) in live {
            self.pane_mut(id).agent_pid = Some(pid);
        }
    }
}

#[cfg(test)]
mod tests;
