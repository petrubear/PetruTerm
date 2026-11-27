//! Subagent reports sent from agent hooks to the app: wire types and their sanitizing. Pure
//! logic, no UI. See `specs/006-subagent-activity-cards/`.

// Used by the gpui binary only; the wgpu binary compiles this module but never calls it.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

use super::activity::clean_activity;
use super::names::sanitize_session;

/// Most entries kept in a `MainReplied` list.
pub const MAX_RUNNING: usize = 24;
/// Longest agent type, in characters.
pub const MAX_TYPE_CHARS: usize = 32;
/// Longest task description, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 40;

/// A change to one subagent. `agent_type` is empty when the hook did not name it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SubagentEvent {
    Started {
        id: String,
        agent_type: String,
    },
    Launched {
        id: String,
        agent_type: String,
        description: Option<String>,
    },
    Tool {
        id: String,
        agent_type: String,
        text: Option<String>,
    },
    Asking {
        id: String,
        agent_type: String,
    },
    Finished {
        id: String,
    },
}

/// A subagent still running when the main turn replied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningAgent {
    pub id: String,
    pub agent_type: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "signal", rename_all = "snake_case")]
pub enum AgentSignal {
    Subagent { event: SubagentEvent },
    MainReplied { running: Vec<RunningAgent> },
    UserPrompt,
    PermissionPrompt,
    SessionReset,
}

impl AgentSignal {
    /// Validate ids and clean and cap every text. `None` for a subagent event with a bad id;
    /// a `MainReplied` only loses its bad entries (an empty list is meaningful).
    pub fn sanitized(self) -> Option<AgentSignal> {
        Some(match self {
            Self::Subagent { event } => Self::Subagent {
                event: event.sanitized()?,
            },
            Self::MainReplied { running } => Self::MainReplied {
                running: running
                    .into_iter()
                    .filter_map(RunningAgent::sanitized)
                    .take(MAX_RUNNING)
                    .collect(),
            },
            other @ (Self::UserPrompt | Self::PermissionPrompt | Self::SessionReset) => other,
        })
    }
}

impl SubagentEvent {
    fn sanitized(self) -> Option<Self> {
        Some(match self {
            Self::Started { id, agent_type } => Self::Started {
                id: sanitize_session(&id)?,
                agent_type: clean_type(&agent_type),
            },
            Self::Launched {
                id,
                agent_type,
                description,
            } => Self::Launched {
                id: sanitize_session(&id)?,
                agent_type: clean_type(&agent_type),
                description: description.and_then(|d| clean_description(&d)),
            },
            Self::Tool {
                id,
                agent_type,
                text,
            } => Self::Tool {
                id: sanitize_session(&id)?,
                agent_type: clean_type(&agent_type),
                text: text.and_then(|t| clean_activity(&t)),
            },
            Self::Asking { id, agent_type } => Self::Asking {
                id: sanitize_session(&id)?,
                agent_type: clean_type(&agent_type),
            },
            Self::Finished { id } => Self::Finished {
                id: sanitize_session(&id)?,
            },
        })
    }
}

impl RunningAgent {
    fn sanitized(self) -> Option<Self> {
        Some(Self {
            id: sanitize_session(&self.id)?,
            agent_type: clean_type(&self.agent_type),
            description: self.description.and_then(|d| clean_description(&d)),
        })
    }
}

fn clean_capped(text: &str, max: usize) -> Option<String> {
    clean_activity(text).map(|c| c.chars().take(max).collect())
}

fn clean_type(text: &str) -> String {
    clean_capped(text, MAX_TYPE_CHARS).unwrap_or_default()
}

fn clean_description(text: &str) -> Option<String> {
    clean_capped(text, MAX_DESCRIPTION_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(id: &str, agent_type: &str) -> AgentSignal {
        AgentSignal::Subagent {
            event: SubagentEvent::Started {
                id: id.into(),
                agent_type: agent_type.into(),
            },
        }
    }

    #[test]
    fn sanitized_caps_the_running_list() {
        let text = "日本 ".repeat(667);
        let running = (0..1000)
            .map(|i| RunningAgent {
                id: format!("a{i}"),
                agent_type: text.clone(),
                description: Some(text.clone()),
            })
            .collect();
        let out = AgentSignal::MainReplied { running }.sanitized().unwrap();
        let AgentSignal::MainReplied { running } = &out else {
            panic!("kind changed");
        };
        assert_eq!(running.len(), MAX_RUNNING);
        for r in running {
            assert_eq!(r.agent_type.chars().count(), MAX_TYPE_CHARS);
            let d = r.description.as_deref().unwrap();
            assert_eq!(d.chars().count(), MAX_DESCRIPTION_CHARS);
        }
        let json = serde_json::to_string(&out).unwrap();
        assert!(json.len() < 12_000, "{} bytes", json.len());
        assert_eq!(serde_json::from_str::<AgentSignal>(&json).unwrap(), out);
    }

    #[test]
    fn sanitized_rejects_bad_ids() {
        assert_eq!(started("../x", "Explore").sanitized(), None);
        let running = ["../x", "ok"]
            .map(|id| RunningAgent {
                id: id.into(),
                agent_type: "Explore".into(),
                description: None,
            })
            .to_vec();
        let Some(AgentSignal::MainReplied { running }) =
            AgentSignal::MainReplied { running }.sanitized()
        else {
            panic!("dropped");
        };
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].id, "ok");
        let empty = AgentSignal::MainReplied { running: vec![] };
        assert_eq!(empty.clone().sanitized(), Some(empty));
    }

    #[test]
    fn sanitized_cleans_every_variant() {
        let id = || "a".to_string();
        let long = "x\n".repeat(200);
        let clean = |event| match (AgentSignal::Subagent { event }).sanitized() {
            Some(AgentSignal::Subagent { event }) => event,
            other => panic!("{other:?}"),
        };
        let SubagentEvent::Tool {
            text, agent_type, ..
        } = clean(SubagentEvent::Tool {
            id: id(),
            agent_type: " \x07 ".into(),
            text: Some(long.clone()),
        })
        else {
            panic!("kind changed");
        };
        assert_eq!(agent_type, "");
        let text = text.unwrap();
        assert_eq!(text.chars().count(), 80);
        assert!(!text.contains('\n'));
        let SubagentEvent::Launched { description, .. } = clean(SubagentEvent::Launched {
            id: id(),
            agent_type: long.clone(),
            description: Some("  ".into()),
        }) else {
            panic!("kind changed");
        };
        assert_eq!(description, None);
        for event in [
            SubagentEvent::Asking {
                id: "../x".into(),
                agent_type: id(),
            },
            SubagentEvent::Finished { id: String::new() },
        ] {
            assert_eq!(AgentSignal::Subagent { event }.sanitized(), None);
        }
        for s in [
            AgentSignal::UserPrompt,
            AgentSignal::PermissionPrompt,
            AgentSignal::SessionReset,
        ] {
            assert_eq!(s.clone().sanitized(), Some(s));
        }
    }
}
