// gpui-petruterm's root view: owns every `term::Terminal`, the workspace/
// tab/pane model and all chrome state, and renders terminals through
// `TerminalGridElement` (`terminal_element.rs`).

mod acp_bridge;
mod actions;
mod agent_accept;
mod agent_compose;
mod agent_menu;
mod agent_msg;
mod agent_names;
mod agent_observer;
mod agent_rename;
mod agent_rows;
mod agent_scan;
mod agent_sessions;
mod ai_actions;
mod ai_block;
mod attention;
mod blocks;
mod branch_picker;
mod chat_panel;
mod config_watch;
mod construct;
mod context_menu;
pub mod font_state;
mod info_overlay;
mod input;
mod key_map;
mod key_write;
mod language;
mod leader;
mod leader_dispatch;
mod mcp_overlay;
mod mouse;
mod palette;
mod palette_dispatch;
mod pane_view;
mod panes;
mod poll;
mod rasterize;
mod remote;
mod remote_overlay;
mod rename;
mod render;
mod render_callbacks;
mod render_chat_drawer;
mod render_sidebar;
mod resize_handle;
mod search_bar;
mod separator;
pub mod sidebar;
mod sidebar_nav;
mod snippets;
mod spawn_terminal;
mod standalone_keys;
pub mod status_bar;
pub mod tabs;
pub mod terminal_element;
mod terminal_ime;
mod terminal_output;
pub mod text_input;
mod toast;
mod workspace;
pub mod workspace_info;
mod workspace_snapshot;

pub use config_watch::spawn_config_watcher;
pub(crate) use spawn_terminal::{spawn_terminal, spawn_terminal_at};

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, FocusHandle, Focusable};

use crate::app::pty_schedule::WakeupGate;
use crate::config::Config;
use crate::llm::mcp::manager::McpManager;
use crate::llm::skills::SkillManager;
use crate::llm::steering::SteeringManager;
use crate::term::Terminal;
use crate::ui::palette::{Action, CommandPalette};
use crate::ui::search_bar::SearchBar;
use leader::LeaderAction;

/// The `Render` root view of the gpui-petruterm window.
pub struct GpuiShellRoot {
    /// One workspace per named group of tabs+panes+zoom-state.
    /// `terminals`/`wakeup_gates` below stay flat, keyed by terminal id,
    /// since ids are globally unique across every workspace and the poll
    /// loop wants one map to walk.
    workspaces: workspace::WorkspaceManager,
    /// terminal_id -> live Terminal handle. A tab's PaneForest only stores
    /// usize ids (matching src/ui/panes.rs's own design); this map is where
    /// the actual Rc<Terminal> lives, looked up by id for paint/key/resize.
    terminals: HashMap<usize, Rc<Terminal>>,
    /// `new()`'s initial terminal (id 0) and every later spawn (splits, new
    /// tabs) draw ids from this one counter.
    next_terminal_id: usize,
    pub focus_handle: FocusHandle,
    /// Dead-key / IME composition in flight (see `terminal_ime.rs`).
    ime_marked: Option<String>,
    /// Set by `write_key_to_terminal` when the current key's text should reach the PTY
    /// through the input method.
    ime_text_ok: bool,
    config: Config,
    wakeup_gates: HashMap<usize, Arc<WakeupGate>>,
    /// One `BlockManager` per terminal -- lives here, not on `Terminal`
    /// itself, since `Terminal.block_manager` has no interior mutability.
    /// Populated/cleaned at the same call sites as `wakeup_gates`.
    block_managers: HashMap<usize, crate::term::BlockManager>,
    /// Word typed since terminal's last prompt (for Tab-triggered expansion).
    snippet_word: String,
    /// In-flight git-branch scan for branch picker (see `branch_picker.rs`).
    branch_scan_rx: Option<crossbeam_channel::Receiver<Vec<String>>>,
    /// Text queued for chat composer by context menu, drained at render top.
    pending_send_to_chat: Option<String>,
    cursor_blink_on: bool,
    cursor_last_blink: std::time::Instant,
    /// Last-painted pixel bounds of every leaf/split in active tab.
    /// `Rc<RefCell<_>>` for `'static` closures to write into from frames.
    rect_cache: Rc<RefCell<panes::RectCache>>,
    /// Leader-key ("Ctrl+F" by default) chorded-input state -- ported from
    /// `src/app/input/mod.rs`'s `leader_active`/`leader_deadline`. `true`
    /// between the leader keypress and the very next keystroke (which is
    /// then consumed as the chord's second key, whatever it is).
    leader_active: bool,
    /// Set when `leader_active` flips true; cleared (by the poll loop, or by
    /// the next keystroke consuming the chord) once it's no longer needed.
    /// Checked against `Instant::now()` each poll tick (`poll.rs`), so a
    /// leader press with no follow-up key expires on its own after
    /// `config.leader.timeout_ms`.
    leader_deadline: Option<std::time::Instant>,
    /// True from a `Leader Option+Arrow` resize until a keystroke arrives
    /// with Option no longer held (or a non-arrow key) -- lets repeated
    /// arrow presses keep resizing without re-pressing the leader each time,
    /// matching `src/app/input/mod.rs`'s own `resize_mode` field.
    resize_mode: bool,
    /// Set when a two-key leader sub-prefix has been entered: `a` (AI),
    /// `W` (workspace) or `e` (sidebar). `leader_active`/`leader_deadline`
    /// stay re-armed while this is `Some` so the second key gets the same
    /// timeout as the first.
    leader_prefix: Option<char>,
    /// Single-key leader dispatch table, built once from `config.keys`'s
    /// `LEADER`-scoped bindings (`leader::build_leader_map`). Rebuilt
    /// wholesale on every config reload alongside the rest of `self.config`.
    leader_map: HashMap<String, LeaderAction>,
    /// Owned outright by `GpuiShellRoot`, like the wgpu app's own
    /// `tokio_rt`. `status_bar::poll_git_branch` spawns onto this each
    /// poll tick.
    tokio_rt: tokio::runtime::Runtime,
    /// Cached CWD of the active tab's focused terminal (status bar's CWD
    /// segment). Refreshed once per poll tick (`poll.rs`) rather than on
    /// every `render()` or focus-changing call site.
    cached_cwd: Option<std::path::PathBuf>,
    /// Git-branch fetch/cache state for the status bar's GitBranch segment.
    git_branch: status_bar::GitBranchState,
    /// Battery poll/cache state for the status bar's Battery segment --
    /// `None` on a desktop Mac / non-macOS with no battery to report.
    battery: status_bar::BatteryState,
    /// Exit-code cache for the status bar's ExitCode segment, mtime-gated
    /// against the active pane's shell-context file.
    exit_code: status_bar::ExitCodeState,
    /// The in-progress tab rename, `Some` only while `Leader ,` is being
    /// answered. Owning it here (rather than inside `TabManager`) keeps the
    /// tab data model free of gpui types, the same separation `StatusBar` and
    /// `PaneForest` already keep.
    ///
    /// Pinned to the target tab's **id** (`Tab.id`), not its index or "the
    /// active tab" -- the active tab can change out from under a rename
    /// (`Cmd+2`, `Leader n`, a tab click) while the editor is still open, and
    /// ids (unlike indices) stay stable across that. Commit resolves against
    /// this id via `TabManager::rename_tab`, and `render_tab_bar` places the
    /// editor on the cell whose `tab.id` matches it -- both independent of
    /// whichever tab happens to be active by the time either runs.
    tab_rename: Option<(usize, gpui::Entity<text_input::TextInput>)>,
    /// Scroll state of the tab row, and the (active tab id, tab count) it last scrolled for.
    tab_scroll: gpui::ScrollHandle,
    tab_scroll_key: Option<(usize, usize)>,
    /// The in-progress workspace rename, `Some` only while `Leader W ,` is
    /// being answered. Unlike `tab_rename`, a workspace id is globally
    /// unique (one shared counter on `WorkspaceManager`, not one per
    /// workspace) so no cross-workspace collision risk exists here -- see
    /// `switch_workspace_to_index`'s doc comment (`actions.rs`) for why
    /// `tab_rename` doesn't get the same guarantee.
    workspace_rename: Option<(usize, gpui::Entity<text_input::TextInput>)>,
    /// The workspace sidebar drawer -- one global drawer on the LEFT,
    /// mirroring `chat`'s drawer on the right (`render.rs`'s `middle_row`).
    sidebar: sidebar::WorkspaceSidebar,
    /// Sidebar's keyboard-focus identity (distinct from root focus_handle).
    sidebar_focus_handle: FocusHandle,
    /// Live sidebar width, user-adjustable via the drag handle on its right
    /// edge (`resize_handle.rs`). `sidebar::render::DEFAULT_SIDEBAR_WIDTH_PX`
    /// is only the starting value.
    sidebar_width_px: f32,
    /// Live chat drawer width, user-adjustable via the drag handle on its
    /// left edge (`render_chat_drawer.rs`). `chat_panel::DEFAULT_PANEL_WIDTH_PX`
    /// is only the starting value.
    chat_width_px: f32,
    /// The AI chat panel -- one global drawer, not one per pane (see
    /// `chat_panel/mod.rs`'s doc comment on why the wgpu build's
    /// `panel_id`/`set_active_terminal` plumbing has no equivalent here).
    chat: chat_panel::ChatPanelView,
    /// The inline `Ctrl+Space` AI block -- a genuinely separate surface from
    /// `chat`, with its own state machine, composer, and streaming channel
    /// (see `ai_block.rs`'s doc comment on why the two must never share a
    /// channel).
    ai_block: ai_block::AiBlockView,
    /// Skill metadata loaded from `~/.config/petruterm/skills/` (+ project-
    /// local, if trusted) at startup -- read directly by the sidebar.
    skill_manager: SkillManager,
    /// Steering-file content loaded the same way, at the same time.
    steering_manager: SteeringManager,
    /// MCP server connections, started once at startup (mirrors the wgpu
    /// build's own blocking `tokio_rt.block_on(mgr.start_all(&cfg))`).
    /// `Arc` because tool-calling would need to share it with a spawned
    /// async task, same as the wgpu build's own `mcp_manager` field.
    mcp_manager: Arc<McpManager>,
    /// The read-only content popup every sidebar row's activation opens
    /// -- see `info_overlay.rs`'s own doc comment for why it's
    /// modal and why that makes its `is_visible()` guard correct.
    info_overlay: info_overlay::InfoOverlay,
    /// Pairing QR for the phone app -- see `remote_overlay.rs`.
    remote_overlay: remote_overlay::RemoteOverlay,
    /// The command palette's own state (query, filtered results, selected
    /// index, visibility) -- `crate::ui::palette::CommandPalette`, used
    /// directly rather than copied. `gpui_shell` opens it via
    /// `open_with_items(..)` with its own filtered list
    /// (`palette_dispatch.rs`) since some wgpu actions have no `gpui_shell`
    /// equivalent.
    palette: CommandPalette,
    /// The palette's query input -- a single persistent `TextInput` entity
    /// (unlike tab/workspace rename, which build a fresh one per edit; the
    /// palette opens/closes far more often, so its content is cleared and
    /// refocused on each open instead of rebuilding the widget). Its own
    /// `Submit`/`Cancel` actions are bound inside `TextInput`'s own
    /// `"TextInput"` key context (`text_input/mod.rs`'s
    /// `register_key_bindings`) and consumed by gpui's action-dispatch
    /// before they ever reach `on_key_down`'s bubble listener -- the
    /// `cx.subscribe` callback in `construct.rs` is how this struct reacts
    /// to them instead.
    palette_query: gpui::Entity<text_input::TextInput>,
    /// Keeps the palette's result list scrolled to the keyboard selection.
    palette_scroll: gpui::ScrollHandle,
    /// Set when the palette confirms an action with no `Window` in hand
    /// (`cx.subscribe` callback) -- `render()`'s own top drains and
    /// dispatches it every frame. Same constraint the chat `/q` close has.
    pending_palette_action: Option<Action>,
    /// In-terminal text search (`Cmd+F`) -- `crate::ui::search_bar::
    /// SearchBar`, reused directly; drives real GPU-paint highlighting too.
    search_bar: SearchBar,
    /// The search query's own persistent `TextInput` entity -- same
    /// "cleared and refocused on each open, not rebuilt" shape as the
    /// palette's `palette_query`.
    search_query: gpui::Entity<text_input::TextInput>,
    /// The right-click context menu's own state -- see `context_menu.rs`'s
    /// own doc comment for why this isn't a reuse of `ContextMenu`.
    context_menu: context_menu::ContextMenu,
    /// Transient top-right notification -- see `toast.rs`'s own doc comment.
    toast: Option<(String, std::time::Instant)>,
    /// Per-terminal "needs the user" state (OSC 9/99/777 notifications, optionally BEL) --
    /// see `attention.rs`.
    attention: crate::term::attention::AttentionTracker,
    /// The panes on screen on the previous tick (see `attention.rs`).
    attention_seen: Vec<usize>,
    /// Branch / PR / listening ports per workspace, shown in the sidebar (slice 4).
    workspace_info: workspace_info::WorkspaceInfoState,
    /// Recognized-agent detections for the sidebar Agents section -- see `agent_scan.rs`.
    agent_scan: agent_scan::AgentScanState,
    /// Session ids announced by agent hooks -- see `agent_sessions.rs`.
    agent_sessions: agent_sessions::AgentSessions,
    /// User-assigned names of running agents -- see `agent_names.rs`.
    agent_names: agent_names::AgentNames,
    /// Output-based state of agent panes, for repaint detection -- see `agent_observer.rs`.
    agent_observer: agent_observer::AgentObserver,
    /// Inline rename editor open on an Agents row, if any -- see `agent_rename.rs`.
    agent_rename: Option<agent_rename::AgentRename>,
    /// Rename requested from the agent menu; `render()` opens the editor (it needs a `Window`).
    pending_agent_rename: Option<usize>,
    /// Send-message requested from the agent menu; `render()` opens the editor.
    pending_agent_compose: Option<usize>,
    /// Inline send-message editor open on an Agents row, if any -- see `agent_compose.rs`.
    agent_compose: Option<agent_compose::AgentCompose>,
    /// Agents that accepted agent-to-agent messages -- see `agent_accept.rs`.
    agent_accept: agent_accept::AgentAccept,
    /// Router state of agent-to-agent messaging (limits) -- see `agent_msg.rs`.
    msg: agent_msg::AgentMsgState,
    /// Confirmed inline agent action, drained at `render()`'s top.
    pending_agent_action: Option<crate::llm::agent_action::AgentAction>,
    /// Exit code of a terminal that has been reaped, keyed by the id it
    /// had while alive -- `self.terminals` no longer has an entry for it
    /// by the time this map is read. Evicted FIFO via `closed_terminal_order`.
    terminal_exit_codes: HashMap<usize, i32>,
    /// Final grid contents of a reaped terminal, captured just before its
    /// last `Rc<Terminal>` is dropped. Evicted FIFO via `closed_terminal_order`.
    terminal_final_output: HashMap<usize, String>,
    /// Insertion order of closed terminal ids, so `terminal_exit_codes` and
    /// `terminal_final_output` can be evicted oldest-first once they exceed
    /// `MAX_CLOSED_TERMINALS` -- mirrors `Mux::closed_terminal_order`.
    closed_terminal_order: std::collections::VecDeque<usize>,
    /// ACP `terminal/wait_for_exit` requests still waiting on a terminal
    /// that hasn't exited yet -- resolved on a later poll tick once
    /// `terminal_exit_code` returns `Some`. Mirrors `UiManager::pending_
    /// acp_wait_for_exit`.
    pending_acp_wait_for_exit: Vec<(usize, tokio::sync::oneshot::Sender<i32>)>,
    /// A confirmed `ConfirmDisplay::Run` command, drained at the top of
    /// `render()` (no `Window` where it's set). Mirrors `pending_agent_
    /// action`'s own placement.
    pending_pty_run: Option<String>,
}

impl Focusable for GpuiShellRoot {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
