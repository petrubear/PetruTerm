// Background scan behind the sidebar's "Agents" section: one `ps` run on a worker thread,
// results handed back through a static slot that `poll.rs` drains (same bridge shape as
// `workspace_info`). Scans only run while the Agents section is on screen and the window is
// focused, so a closed sidebar costs nothing. See `specs/001-agents-sidebar-tab/`.

use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::term::agents::{self, AgentDetection, PaneProbe, RecognizedAgent};

use super::sidebar::SidebarSection;
use super::GpuiShellRoot;
use crate::term::pty_activity;

/// Gap between scans while the section is visible (rows appear/disappear within 5 s).
const INTERVAL: Duration = Duration::from_secs(2);
/// A scan stuck this long (hung `ps`) no longer blocks new scans.
const STUCK_AFTER: Duration = Duration::from_secs(10);

/// A finished scan; the inner `None` means `ps` failed.
static PENDING: Mutex<Option<Option<Vec<AgentDetection>>>> = Mutex::new(None);

#[derive(Default)]
pub struct AgentScanState {
    detections: Vec<AgentDetection>,
    /// The latest scan worked, so `detections` says which agents are running.
    scanned: bool,
    last_spawn: Option<Instant>,
    in_flight: bool,
    force: bool,
}

impl AgentScanState {
    pub fn detections(&self) -> &[AgentDetection] {
        &self.detections
    }

    /// Ask for a scan on the next tick (section selected, sidebar opened, stale row hit).
    pub fn mark_due(&mut self) {
        self.force = true;
    }

    /// Take a finished scan's results. Returns `(drained, changed)`: whether a scan result
    /// arrived, and whether it differs from the previous one (caller re-renders).
    fn drain(&mut self) -> (bool, bool) {
        let Some(found) = PENDING.lock().unwrap().take() else {
            return (false, false);
        };
        (true, self.finish(found))
    }

    /// Store a scan's outcome; true when the list changed. A failed scan empties it.
    fn finish(&mut self, found: Option<Vec<AgentDetection>>) -> bool {
        self.in_flight = false;
        self.scanned = found.is_some();
        let found = found.unwrap_or_default();
        let changed = found != self.detections;
        self.detections = found;
        changed
    }

    /// `(terminal id, agent pid)` of the running agents; `None` unless the latest scan worked.
    fn live_agents(&self) -> Option<Vec<(usize, u32)>> {
        self.scanned.then(|| {
            self.detections
                .iter()
                .map(|d| (d.terminal_id, d.pid))
                .collect()
        })
    }

    fn due(&self, active: bool, now: Instant) -> bool {
        if !active {
            return false;
        }
        let elapsed = self.last_spawn.map(|t| now.duration_since(t));
        let wanted = self.force || elapsed.is_none_or(|e| e >= INTERVAL);
        let stuck = elapsed.is_some_and(|e| e >= STUCK_AFTER);
        wanted && (!self.in_flight || stuck)
    }

    fn start(&mut self, now: Instant, probes: Vec<PaneProbe>, known: Vec<RecognizedAgent>) {
        self.in_flight = true;
        self.force = false;
        self.last_spawn = Some(now);
        std::thread::Builder::new()
            .name("agent-scan".into())
            .spawn(move || {
                let found = detections_from(run_ps(), &probes, &known);
                *PENDING.lock().unwrap() = Some(found);
            })
            .ok();
    }
}

/// `None` when there is no process list to judge from (`ps` failed or listed nothing).
fn detections_from(
    ps: Option<String>,
    probes: &[PaneProbe],
    known: &[RecognizedAgent],
) -> Option<Vec<AgentDetection>> {
    let rows = agents::parse_ps_rows(&ps?);
    (!rows.is_empty()).then(|| agents::detect(&rows, probes, known))
}

fn run_ps() -> Option<String> {
    let out = Command::new("ps")
        .args(agents::PS_ARGS)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    String::from_utf8(out.stdout).ok()
}

/// Scan while the Agents list is on screen, and also while messaging is in use (a custom name
/// or acceptance is set): messages arrive when the sidebar is closed and the window is not
/// focused, and the router needs to know the target is still running. Idle users pay nothing.
fn scan_wanted(list_on_screen: bool, messaging_in_use: bool) -> bool {
    list_on_screen || messaging_in_use
}

/// Called from the poll loop each tick: drain finished scans and start one when due.
/// Returns true when the visible list changed.
pub(super) fn tick(root: &mut GpuiShellRoot, window_focused: bool) -> bool {
    let (drained, mut changed) = root.agent_scan.drain();
    let now = Instant::now();
    if drained {
        root.agent_sessions
            .retain_live(root.agent_scan.detections(), now);
        root.agent_names.retain_live(root.agent_scan.detections());
        root.agent_names
            .assign_defaults(root.agent_scan.detections());
        root.agent_accept.retain_live(root.agent_scan.detections());
        if let Some(mut live) = root.agent_scan.live_agents() {
            // A pane closed while the scan ran must not get a tracker entry again.
            live.retain(|(id, _)| root.terminals.contains_key(id));
            root.attention.bind_agents(&live);
            root.forget_emptied_subagent_rows(now);
        }
        // The editor closes without saving when its agent is gone or was replaced.
        let gone = root.agent_rename.as_ref().is_some_and(|r| {
            !root
                .agent_scan
                .detections()
                .iter()
                .any(|d| d.terminal_id == r.terminal_id && d.pid == r.pid)
        });
        if gone {
            root.agent_rename = None;
        }
        let compose_gone = root.agent_compose.as_ref().is_some_and(|c| {
            !root
                .agent_scan
                .detections()
                .iter()
                .any(|d| d.terminal_id == c.terminal_id && d.pid == c.pid)
        });
        if compose_gone {
            root.agent_compose = None;
        }
    }
    let on_screen = window_focused
        && root.sidebar.is_visible()
        && root.sidebar.active_section() == SidebarSection::Agents;
    // Terminal output does not repaint the sidebar by itself: poll the observed states.
    if on_screen && root.config.agents.output_state {
        let terminals = &root.terminals;
        let observed = root.agent_scan.detections().iter().filter_map(|d| {
            let t = terminals.get(&d.terminal_id)?;
            Some((d.terminal_id, t.pty.activity().last_agent_output_ms()))
        });
        changed |= root.agent_observer.poll(observed, pty_activity::now_ms());
    }
    let messaging = !root.agent_names.is_empty() || root.agent_accept.any();
    let active = scan_wanted(on_screen, messaging);
    if root.agent_scan.due(active, now) {
        let probes = root.agent_probes();
        let known = agents::merged_agents(agents::default_agents(), &root.config.agents.recognized);
        root.agent_scan.start(now, probes, known);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_only_when_active_and_interval_elapsed() {
        let mut s = AgentScanState::default();
        let t0 = Instant::now();
        assert!(!s.due(false, t0));
        assert!(s.due(true, t0));
        s.in_flight = true;
        s.last_spawn = Some(t0);
        assert!(!s.due(true, t0 + Duration::from_secs(3)));
        s.in_flight = false;
        assert!(!s.due(true, t0 + Duration::from_millis(500)));
        assert!(s.due(true, t0 + Duration::from_secs(2)));
    }

    #[test]
    fn a_failed_scan_reports_no_live_agents() {
        let mut s = AgentScanState::default();
        assert_eq!(s.live_agents(), None, "nothing scanned yet");
        let found = AgentDetection {
            terminal_id: 1,
            agent: "Claude Code".into(),
            color: None,
            pid: 100,
            session: None,
        };
        assert!(s.finish(Some(vec![found])));
        assert_eq!(s.live_agents(), Some(vec![(1, 100)]));
        // the list empties as before, but that says nothing about the agents
        assert!(s.finish(None));
        assert!(s.detections().is_empty());
        assert_eq!(s.live_agents(), None);
        assert!(!s.finish(Some(Vec::new())));
        assert_eq!(s.live_agents(), Some(Vec::new()), "really gone");
    }

    #[test]
    fn unusable_ps_output_is_a_failed_scan() {
        assert_eq!(detections_from(None, &[], &[]), None);
        assert_eq!(detections_from(Some(String::new()), &[], &[]), None);
        assert_eq!(
            detections_from(Some("1 0 1 0 launchd".into()), &[], &[]),
            Some(Vec::new())
        );
    }

    #[test]
    fn scan_runs_for_the_list_or_for_messaging_only() {
        assert!(!scan_wanted(false, false));
        assert!(scan_wanted(true, false));
        assert!(scan_wanted(false, true));
    }

    #[test]
    fn force_bypasses_interval_and_stuck_scan_is_replaced() {
        let mut s = AgentScanState::default();
        let t0 = Instant::now();
        s.last_spawn = Some(t0);
        s.mark_due();
        assert!(s.due(true, t0 + Duration::from_millis(10)));
        s.in_flight = true;
        assert!(!s.due(true, t0 + Duration::from_secs(5)));
        assert!(s.due(true, t0 + Duration::from_secs(11)));
    }
}
