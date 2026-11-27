//! The subagents of one pane's agent session, in start order. Pure logic, no UI. See
//! `specs/006-subagent-activity-cards/`.

// Used by the gpui binary only; the wgpu binary compiles this module but never calls it.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use super::signal::{RunningAgent, SubagentEvent};

/// An unfinished entry silent for this long is hidden, and removed by the next update (its
/// finish was probably lost). One waiting for permission is silent by nature and never expires.
pub const EXPIRY: Duration = Duration::from_secs(30 * 60);
/// Most entries kept per pane.
pub const MAX_SUBAGENTS: usize = 32;
/// Type given to a started or listed subagent that was not named.
const FALLBACK_TYPE: &str = "agent";

#[derive(Debug, Clone)]
pub struct Subagent {
    pub id: String,
    pub agent_type: String,
    pub description: Option<String>,
    /// Latest tool text.
    pub tool: Option<String>,
    pub started: Instant,
    pub last_event: Instant,
    pub finished_at: Option<Instant>,
    /// When it asked for permission, until answered.
    pub asked_at: Option<Instant>,
}

impl Subagent {
    fn new(id: &str, agent_type: &str, now: Instant) -> Self {
        Self {
            id: id.to_string(),
            agent_type: agent_type.to_string(),
            description: None,
            tool: None,
            started: now,
            last_event: now,
            finished_at: None,
            asked_at: None,
        }
    }

    fn revive(&mut self, now: Instant) {
        self.tool = None;
        self.started = now;
        self.last_event = now;
        self.finished_at = None;
        self.asked_at = None;
    }

    fn finish(&mut self, now: Instant) {
        self.last_event = now;
        self.finished_at = Some(now);
        self.asked_at = None;
    }

    fn is_running(&self, now: Instant) -> bool {
        self.finished_at.is_none() && !self.is_expired(now)
    }

    fn is_expired(&self, now: Instant) -> bool {
        self.finished_at.is_none()
            && self.asked_at.is_none()
            && now.saturating_duration_since(self.last_event) >= EXPIRY
    }
}

#[derive(Debug, Clone, Default)]
pub struct SubagentList {
    /// Start order.
    entries: Vec<Subagent>,
}

impl SubagentList {
    pub fn apply(&mut self, event: &SubagentEvent, now: Instant) {
        self.entries.retain(|e| !e.is_expired(now));
        match event {
            SubagentEvent::Started { id, agent_type } => {
                if let Some(entry) = self.find(id) {
                    if entry.finished_at.is_some() {
                        entry.revive(now);
                    }
                    entry.last_event = now;
                } else {
                    self.create(id, type_or_fallback(agent_type), now);
                }
            }
            SubagentEvent::Launched {
                id,
                agent_type,
                description,
            } => {
                if let Some(entry) = self.live_entry(id, agent_type, now) {
                    if description.is_some() {
                        entry.description.clone_from(description);
                    }
                }
            }
            SubagentEvent::Tool {
                id,
                agent_type,
                text,
            } => {
                if let Some(entry) = self.live_entry(id, agent_type, now) {
                    entry.tool.clone_from(text);
                    entry.asked_at = None;
                }
            }
            SubagentEvent::Asking { id, agent_type } => {
                if let Some(entry) = self.live_entry(id, agent_type, now) {
                    entry.asked_at = Some(now);
                }
            }
            SubagentEvent::Finished { id } => {
                if let Some(entry) = self.find(id).filter(|e| e.finished_at.is_none()) {
                    entry.finish(now);
                }
            }
        }
    }

    /// Apply the authoritative list of running subagents: finish the others, create or revive
    /// the listed ones.
    pub fn reconcile(&mut self, running: &[RunningAgent], now: Instant) {
        let listed = |id: &str| running.iter().any(|r| r.id == id);
        self.entries.retain(|e| !e.is_expired(now) || listed(&e.id));
        for entry in &mut self.entries {
            if entry.finished_at.is_none() && !listed(&entry.id) {
                entry.finish(now);
            }
        }
        // Revive known entries first, so that making room for new ones cannot evict them.
        for agent in running {
            if let Some(entry) = self.find(&agent.id) {
                if entry.finished_at.is_some() {
                    entry.revive(now);
                }
            }
        }
        for agent in running {
            if self.find(&agent.id).is_none() {
                self.create(&agent.id, type_or_fallback(&agent.agent_type), now);
            }
            if let Some(entry) = self.find(&agent.id) {
                entry.last_event = now;
                if agent.description.is_some() {
                    entry.description.clone_from(&agent.description);
                }
            }
        }
    }

    /// Forget finished entries, but only while nothing is running.
    pub fn drop_finished_if_idle(&mut self, now: Instant) {
        if self.running_count(now) == 0 {
            self.entries.retain(|e| e.finished_at.is_none());
        }
    }

    /// Entries to show: all but the expired ones.
    pub fn visible(&self, now: Instant) -> impl Iterator<Item = &Subagent> + '_ {
        self.entries.iter().filter(move |e| !e.is_expired(now))
    }

    pub fn running_count(&self, now: Instant) -> usize {
        self.entries.iter().filter(|e| e.is_running(now)).count()
    }

    pub fn any_asking(&self) -> bool {
        self.entries.iter().any(|e| e.asked_at.is_some())
    }

    /// Clear the earliest pending permission request; `false` when nothing was asking.
    pub fn answer_oldest_ask(&mut self, now: Instant) -> bool {
        let oldest = self
            .entries
            .iter_mut()
            .filter(|e| e.asked_at.is_some())
            .min_by_key(|e| e.asked_at);
        match oldest {
            Some(entry) => {
                entry.asked_at = None;
                // The wait was silent; restart the expiry clock.
                entry.last_event = now;
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn find(&mut self, id: &str) -> Option<&mut Subagent> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// The unfinished entry an event applies to, created when unknown; marks it as heard from.
    fn live_entry(&mut self, id: &str, agent_type: &str, now: Instant) -> Option<&mut Subagent> {
        if self.find(id).is_none() {
            self.create(id, agent_type, now);
        }
        let entry = self.find(id).filter(|e| e.finished_at.is_none())?;
        entry.last_event = now;
        Some(entry)
    }

    /// Append a new entry. Needs a type; when full, the oldest finished entry makes room.
    fn create(&mut self, id: &str, agent_type: &str, now: Instant) {
        if agent_type.is_empty() {
            return;
        }
        if self.entries.len() >= MAX_SUBAGENTS {
            let Some(i) = self.entries.iter().position(|e| e.finished_at.is_some()) else {
                return;
            };
            self.entries.remove(i);
        }
        self.entries.push(Subagent::new(id, agent_type, now));
    }
}

fn type_or_fallback(agent_type: &str) -> &str {
    if agent_type.is_empty() {
        FALLBACK_TYPE
    } else {
        agent_type
    }
}

#[cfg(test)]
mod tests;
