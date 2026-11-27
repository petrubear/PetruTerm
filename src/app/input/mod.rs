use crate::app::mux::Mux;
use crate::app::renderer::RenderContext;
use crate::app::ui::UiManager;
use crate::config::Config;
use crate::llm::chat_panel::PanelState;
use crate::term::attention::is_answer_input;
use crate::ui::palette::Action;
use alacritty_terminal::term::TermMode;
use std::collections::HashMap;
use std::time::Instant;
use winit::event::{ElementState, KeyEvent, Modifiers};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

pub mod key_map;

/// Active separator drag: identifies which Split is being resized via mouse.
pub struct SeparatorDragState {
    /// Stable ID of the Split node being dragged — does not change as layout updates.
    pub node_id: u32,
}

/// Manages keyboard and mouse input state, including the leader key and cursor blinking.
pub struct InputHandler {
    pub modifiers: Modifiers,
    pub leader_active: bool,
    pub leader_deadline: Option<Instant>,
    pub leader_timeout_ms: u64,
    /// Maps leader-key characters (e.g. "a", "%") → Action, built from `config.keys`.
    pub leader_map: HashMap<String, Action>,
    /// Maps (modifier set, character) → Action for "normal" keybind style,
    /// built from `config.keys`'s non-LEADER bindings. Empty (and inert)
    /// under "tmux" style, since keybinds.lua's tmux table has no non-LEADER
    /// entries.
    pub direct_map: HashMap<(crate::config::keybind_view::Mods, String), Action>,

    // Mouse state
    pub mouse_pos: (f64, f64),
    pub mouse_left_pressed: bool,
    /// True once the mouse moves between LMB press and release. Used to decide
    /// whether a click was a drag (keep selection) or a plain click (clear it,
    /// so a single-cell selection doesn't linger with inverted colours).
    pub mouse_dragged: bool,
    /// Pixel position where the left button was pressed. Used for drag-threshold detection.
    pub mouse_press_pos: (f64, f64),
    pub scroll_pixel_accum: f64,
    /// Consecutive click count (1 = single, 2 = double, 3+ = triple) for selection type.
    pub click_count: u32,
    pub last_click_time: Instant,
    pub last_click_cell: (usize, usize),
    /// Active separator drag (mouse drag resize). Set on LMB press near a separator.
    pub dragging_separator: Option<SeparatorDragState>,

    // Cursor blink state
    pub cursor_blink_on: bool,
    pub cursor_last_blink: Instant,

    /// Set when a <leader>+Option+Arrow pane-resize keybind fires so that
    /// `app/mod.rs` knows to call `resize_terminals_for_panel` afterward.
    pub pane_ratio_adjusted: bool,
    /// Set when <leader>+e+e fires so `app/mod.rs` can toggle the sidebar.
    pub toggle_sidebar_requested: bool,
    /// Set by Leader+u / Cmd+Shift+U; the App jumps to the next pane that needs attention.
    pub jump_unread_requested: bool,
    /// Set true whenever `handle_key_input` synchronously writes bytes to a PTY
    /// (typing, snippet expansion, Ctrl-L clear, KKP disambiguation, etc.). Reset
    /// at the top of every key press. `app/mod.rs` reads it to arm the PTY-echo
    /// grace window only when a write actually happened, instead of on every key.
    pub pty_written: bool,
    /// Terminal ids that received a key able to answer a permission prompt; drained by
    /// `App::process_attention_events`.
    pub answered_panes: Vec<usize>,
    /// Pane resize mode: activated by <leader>+Option+Arrow. Arrows keep resizing
    /// while Option is held; cleared when Option is released.
    pub resize_mode: bool,
    /// Rolling buffer of printable chars sent to the PTY since the last Enter/Ctrl-C.
    /// Used only for snippet Tab-trigger matching — cleared on newline, backspace trims.
    input_echo: String,
    /// Timestamp of the last keypress that was forwarded to the terminal.
    /// Used to measure input-to-pixel latency under RUST_LOG=petruterm=debug.
    pub last_key_instant: Option<std::time::Instant>,
    /// Set when the first key of a two-key leader sequence is pressed (e.g. 'W' for workspace).
    pub leader_prefix: Option<char>,
}

impl InputHandler {
    pub fn new(config: &Config) -> Self {
        let leader_map = HashMap::new();
        let direct_map = HashMap::new();
        let mut handler = Self {
            modifiers: Modifiers::default(),
            leader_active: false,
            leader_deadline: None,
            leader_timeout_ms: config.leader.timeout_ms,
            leader_map,
            direct_map,
            mouse_pos: (0.0, 0.0),
            mouse_left_pressed: false,
            mouse_dragged: false,
            mouse_press_pos: (0.0, 0.0),
            scroll_pixel_accum: 0.0,
            click_count: 0,
            last_click_time: Instant::now(),
            last_click_cell: (usize::MAX, usize::MAX),
            dragging_separator: None,
            cursor_blink_on: true,
            cursor_last_blink: Instant::now(),
            pane_ratio_adjusted: false,
            toggle_sidebar_requested: false,
            jump_unread_requested: false,
            pty_written: false,
            answered_panes: Vec::new(),
            resize_mode: false,
            input_echo: String::new(),
            last_key_instant: None,
            leader_prefix: None,
        };
        handler.rebuild_keybind_maps(config);
        handler
    }

    /// (Re)builds `leader_map` and `direct_map` from `config.keys`. Called once from `new()`
    /// and again on every hot-reload (`app_state.rs::check_config_reload`) so an edited
    /// `keybinds.lua` -- including a `keybind_style` switch -- takes effect without a restart.
    pub fn rebuild_keybind_maps(&mut self, config: &Config) {
        let leader_view = crate::config::keybind_view::leader_bindings_view(config);
        self.leader_map = leader_view
            .bindings
            .iter()
            .filter_map(|kb| {
                let action = kb.action.parse::<Action>().ok()?;
                Some((kb.key.clone(), action))
            })
            .collect();

        let direct_view = crate::config::keybind_view::direct_bindings_view(config);
        self.direct_map = direct_view
            .bindings
            .iter()
            .filter_map(|kb| {
                let action = kb.action.parse::<Action>().ok()?;
                let mods = crate::config::keybind_view::parse_mods(&kb.mods);
                Some(((mods, kb.key.clone()), action))
            })
            .collect();
    }

    /// Update click count for multi-click detection. Returns 1 / 2 / 3+ based on timing and position.
    pub fn register_click(&mut self, cell: (usize, usize)) -> u32 {
        const DOUBLE_CLICK_MS: u128 = 500;
        let same_cell = self.last_click_cell == cell;
        let within_time = self.last_click_time.elapsed().as_millis() < DOUBLE_CLICK_MS;
        self.click_count = if same_cell && within_time {
            (self.click_count + 1).min(3)
        } else {
            1
        };
        self.last_click_time = Instant::now();
        self.last_click_cell = cell;
        self.click_count
    }

    pub fn update_cursor_blink(&mut self) -> bool {
        const BLINK_MS: u64 = 530;
        if self.cursor_last_blink.elapsed() >= std::time::Duration::from_millis(BLINK_MS) {
            self.cursor_blink_on = !self.cursor_blink_on;
            self.cursor_last_blink = Instant::now();
            return true;
        }
        false
    }

    /// Convert a pixel position to a viewport (col, row) without clamping to terminal bounds.
    /// `y` must already be adjusted for tab bar height by the caller.
    /// Caller is responsible for subtracting pane offsets and clamping to terminal size.
    pub fn pixel_to_cell(
        &self,
        x: f64,
        y: f64,
        config: &Config,
        render_ctx: &Option<RenderContext>,
    ) -> (usize, usize) {
        let pad = &config.window.padding;
        let (cw, ch) = render_ctx
            .as_ref()
            .map(|rc| (rc.shaper.cell_width as f64, rc.shaper.cell_height as f64))
            .unwrap_or((8.0, 16.0));
        let col = ((x - pad.left as f64) / cw).floor().max(0.0) as usize;
        let row = ((y - pad.top as f64) / ch).floor().max(0.0) as usize;
        (col, row)
    }

    pub fn send_mouse_report(&self, button: u8, col: usize, row: usize, pressed: bool, mux: &Mux) {
        let Some(terminal) = mux.active_terminal() else {
            return;
        };
        let (any_mouse, sgr, _) = terminal.mouse_mode_flags();
        if !any_mouse {
            return;
        }
        if sgr {
            let c = if pressed { 'M' } else { 'm' };
            terminal.write_input(format!("\x1b[<{button};{};{}{c}", col + 1, row + 1).as_bytes());
        } else if pressed {
            let b = button.saturating_add(32);
            let x = ((col + 1) as u8).saturating_add(32);
            let y = ((row + 1) as u8).saturating_add(32);
            terminal.write_input(&[0x1b, b'[', b'M', b, x, y]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_key_input(
        &mut self,
        event: &KeyEvent,
        event_loop: &ActiveEventLoop,
        config: &mut Config,
        mux: &mut Mux,
        ui: &mut UiManager,
        render_ctx: &mut Option<RenderContext>,
        window: Option<&winit::window::Window>,
        wakeup_proxy: winit::event_loop::EventLoopProxy<()>,
    ) {
        if event.state != ElementState::Pressed {
            return;
        }
        self.pty_written = false;
        self.cursor_blink_on = true;
        self.cursor_last_blink = Instant::now();

        // Close the context menu on any key press.
        if ui.context_menu.visible {
            ui.context_menu.close();
        }

        if self.leader_active {
            if let Some(deadline) = self.leader_deadline {
                if Instant::now() >= deadline {
                    self.leader_active = false;
                    self.leader_deadline = None;
                    self.leader_prefix = None;
                }
            }
        }

        let cmd = self.modifiers.state().super_key();
        let ctrl = self.modifiers.state().control_key();
        let shift = self.modifiers.state().shift_key();
        let option = self.modifiers.state().alt_key();

        // ── Pane resize mode — hold Option + press arrows to resize ──────────
        // Activated by <leader>+Option+Arrow. Active while Option is held;
        // ModifiersChanged clears resize_mode when Option is released.
        if self.resize_mode && self.modifiers.state().alt_key() {
            use crate::ui::panes::FocusDir;
            let dir_opt = match &event.logical_key {
                Key::Named(NamedKey::ArrowLeft) => Some(FocusDir::Left),
                Key::Named(NamedKey::ArrowRight) => Some(FocusDir::Right),
                Key::Named(NamedKey::ArrowUp) => Some(FocusDir::Up),
                Key::Named(NamedKey::ArrowDown) => Some(FocusDir::Down),
                _ => match &event.physical_key {
                    PhysicalKey::Code(KeyCode::ArrowLeft) => Some(FocusDir::Left),
                    PhysicalKey::Code(KeyCode::ArrowRight) => Some(FocusDir::Right),
                    PhysicalKey::Code(KeyCode::ArrowUp) => Some(FocusDir::Up),
                    PhysicalKey::Code(KeyCode::ArrowDown) => Some(FocusDir::Down),
                    _ => None,
                },
            };
            if let Some(dir) = dir_opt {
                mux.cmd_adjust_pane_ratio(dir, 0.05);
                self.pane_ratio_adjusted = true;
                return;
            }
        }

        // ── Rename prompts (tab / workspace) ────────────────────────────────
        if ui.handle_rename_key(mux, &event.logical_key, cmd, ctrl) {
            return;
        }

        // ── Direct (non-leader) keybind dispatch — "normal" keybind style ──
        if config.keybind_style == crate::config::schema::KeybindStyle::Normal {
            if let Key::Character(s) = &event.logical_key {
                let mods = crate::config::keybind_view::Mods {
                    cmd,
                    shift,
                    ctrl,
                    option,
                };
                if let Some(action) = self.direct_map.get(&(mods, s.to_string())).cloned() {
                    if let Some(rc) = render_ctx.as_mut() {
                        ui.handle_palette_action(action, mux, rc, config, window, wakeup_proxy);
                    }
                    return;
                }
            }
        }

        // ── Hardcoded "normal"-only shortcuts ────────────────────────────
        // Hardcoded, not config.keys: Cmd+B mirrors the hardcoded tmux-style
        // sidebar toggle, and arrow keys are Key::Named, which KeyBind can't match.
        if config.keybind_style == crate::config::schema::KeybindStyle::Normal {
            // Cmd+Shift+U → jump to the next pane that needs attention.
            if cmd && shift && !ctrl && !option {
                if let Key::Character(s) = &event.logical_key {
                    if s.eq_ignore_ascii_case("u") {
                        self.jump_unread_requested = true;
                        return;
                    }
                }
            }
            if cmd && !shift && !ctrl && !option {
                if let Key::Character(s) = &event.logical_key {
                    if s.as_str() == "b" {
                        self.toggle_sidebar_requested = true;
                        return;
                    }
                }
            }
            if cmd && (option || ctrl) && !shift {
                use crate::ui::panes::FocusDir;
                let dir_opt = match &event.logical_key {
                    Key::Named(NamedKey::ArrowLeft) => Some(FocusDir::Left),
                    Key::Named(NamedKey::ArrowRight) => Some(FocusDir::Right),
                    Key::Named(NamedKey::ArrowUp) => Some(FocusDir::Up),
                    Key::Named(NamedKey::ArrowDown) => Some(FocusDir::Down),
                    _ => match &event.physical_key {
                        PhysicalKey::Code(KeyCode::ArrowLeft) => Some(FocusDir::Left),
                        PhysicalKey::Code(KeyCode::ArrowRight) => Some(FocusDir::Right),
                        PhysicalKey::Code(KeyCode::ArrowUp) => Some(FocusDir::Up),
                        PhysicalKey::Code(KeyCode::ArrowDown) => Some(FocusDir::Down),
                        _ => None,
                    },
                };
                if let Some(dir) = dir_opt {
                    if option {
                        // Cmd+Option+Arrow: move focus. No config.keys
                        // equivalent exists for this today either (tmux
                        // style uses h/j/k/l, not arrows).
                        if let Some(rc) = render_ctx.as_mut() {
                            ui.handle_palette_action(
                                Action::FocusPane(dir),
                                mux,
                                rc,
                                config,
                                window,
                                wakeup_proxy,
                            );
                        }
                    } else {
                        // Cmd+Ctrl+Arrow: resize. No resize_mode tracking
                        // needed here (unlike the leader+Option+Arrow path
                        // above) -- Cmd+Ctrl held is itself the complete,
                        // repeatable trigger; there's no leader state to
                        // stay latched past.
                        mux.cmd_adjust_pane_ratio(dir, 0.05);
                        self.pane_ratio_adjusted = true;
                    }
                    return;
                }
            }
        }

        // ── Leader key activation — checked BEFORE panel/palette handlers so that
        // Ctrl+<leader.key> always activates the leader even when the AI panel is focused.
        if ctrl
            && !shift
            && !cmd
            && config.keybind_style == crate::config::schema::KeybindStyle::Tmux
        {
            if let Key::Character(s) = &event.logical_key {
                if s.as_str() == config.leader.key.as_str() {
                    self.leader_active = true;
                    self.leader_deadline = Some(
                        Instant::now() + std::time::Duration::from_millis(self.leader_timeout_ms),
                    );
                    return;
                }
            }
        }

        // ── Leader key dispatch ───────────────────────────────────────────────
        if self.leader_active {
            // Modifier key presses (Shift, Ctrl, Alt, Super) must not consume the
            // leader — otherwise pressing e.g. ^F % (which requires Shift) would
            // have the Shift keydown event silently discard the pending leader.
            if matches!(
                &event.logical_key,
                Key::Named(
                    NamedKey::Shift
                        | NamedKey::Alt
                        | NamedKey::Control
                        | NamedKey::Super
                        | NamedKey::Meta
                        | NamedKey::Hyper
                )
            ) {
                return;
            }
            self.leader_active = false;
            self.leader_deadline = None;
            let leader_prefix = self.leader_prefix.take();

            // <leader> + Option/Alt + ←→↑↓ → resize pane (TD-042).
            // On macOS, Option+Arrow may arrive as Key::Character (OS word-nav transform),
            // so fall back to physical_key when logical_key is not a Named arrow (TD-045).
            let alt = self.modifiers.state().alt_key();
            if alt {
                use crate::ui::panes::FocusDir;
                let dir_opt = match &event.logical_key {
                    Key::Named(named) => match named {
                        NamedKey::ArrowLeft => Some(FocusDir::Left),
                        NamedKey::ArrowRight => Some(FocusDir::Right),
                        NamedKey::ArrowUp => Some(FocusDir::Up),
                        NamedKey::ArrowDown => Some(FocusDir::Down),
                        _ => None,
                    },
                    _ => match &event.physical_key {
                        PhysicalKey::Code(KeyCode::ArrowLeft) => Some(FocusDir::Left),
                        PhysicalKey::Code(KeyCode::ArrowRight) => Some(FocusDir::Right),
                        PhysicalKey::Code(KeyCode::ArrowUp) => Some(FocusDir::Up),
                        PhysicalKey::Code(KeyCode::ArrowDown) => Some(FocusDir::Down),
                        _ => None,
                    },
                };
                if let Some(dir) = dir_opt {
                    mux.cmd_adjust_pane_ratio(dir, 0.05);
                    self.pane_ratio_adjusted = true;
                    self.resize_mode = true; // stay in resize mode for subsequent arrows
                    return;
                }
            }

            if let Key::Character(s) = &event.logical_key {
                // ── Sub-leader dispatch ───────────────────────────────────────
                match leader_prefix {
                    // 'a' prefix → AI actions.
                    Some('a') => {
                        let action = match s.as_str() {
                            "a" => Some(Action::ToggleAiPanel),
                            "c" => Some(Action::ClearAiContext),
                            "e" => Some(Action::ExplainLastOutput),
                            "f" => Some(Action::FixLastError),
                            "z" => Some(Action::UndoLastWrite),
                            _ => None,
                        };
                        if let Some(action) = action {
                            if let Some(rc) = render_ctx.as_mut() {
                                ui.handle_palette_action(
                                    action,
                                    mux,
                                    rc,
                                    config,
                                    window,
                                    wakeup_proxy,
                                );
                            }
                        }
                        return;
                    }
                    // 'e' prefix → explorer / sidebar.
                    Some('e') => {
                        if s.as_str() == "e" {
                            self.toggle_sidebar_requested = true;
                        }
                        return;
                    }
                    // 'W' prefix → workspace actions.
                    Some('W') => {
                        let action = match s.as_str() {
                            "n" => Some(Action::NewWorkspace),
                            "&" => Some(Action::CloseWorkspace),
                            "," => Some(Action::RenameWorkspace),
                            "j" => Some(Action::NextWorkspace),
                            "k" => Some(Action::PrevWorkspace),
                            "s" => Some(Action::SaveWorkspace),
                            "L" => Some(Action::OpenSavedWorkspaces),
                            _ => None,
                        };
                        if let Some(action) = action {
                            if let Some(rc) = render_ctx.as_mut() {
                                ui.handle_palette_action(
                                    action,
                                    mux,
                                    rc,
                                    config,
                                    window,
                                    wakeup_proxy,
                                );
                            }
                        }
                        return;
                    }
                    _ => {}
                }

                // ── Single-key leader dispatch ────────────────────────────────
                // Leader+s → toggle sidebar (alias for Leader+e+e).
                if s.as_str() == "s" {
                    self.toggle_sidebar_requested = true;
                    return;
                }
                // Leader+u → jump to the next pane that needs attention.
                if s.as_str() == "u" {
                    self.jump_unread_requested = true;
                    return;
                }
                // Leader+z → toggle zoom on focused pane.
                if s.as_str() == "z" {
                    if let Some(rc) = render_ctx.as_mut() {
                        ui.handle_palette_action(
                            Action::ZoomPane,
                            mux,
                            rc,
                            config,
                            window,
                            wakeup_proxy,
                        );
                    }
                    return;
                }
                // Leader+w → new workspace (single key, no sub-prefix).
                if s.as_str() == "w" {
                    if let Some(rc) = render_ctx.as_mut() {
                        ui.handle_palette_action(
                            Action::NewWorkspace,
                            mux,
                            rc,
                            config,
                            window,
                            wakeup_proxy,
                        );
                    }
                    return;
                }

                // Enter prefix mode for 'a' (AI), 'e' (explorer) and 'W' (workspace).
                match s.as_str() {
                    "a" | "e" | "W" => {
                        let prefix = s.chars().next().unwrap();
                        self.leader_prefix = Some(prefix);
                        self.leader_active = true;
                        self.leader_deadline = Some(
                            Instant::now()
                                + std::time::Duration::from_millis(self.leader_timeout_ms),
                        );
                        return;
                    }
                    _ => {}
                }
                // Leader + 1-9: select tab by index (hardcoded, like Cmd+1-9)
                if let Ok(n) = s.parse::<usize>() {
                    if (1..=9).contains(&n) {
                        mux.tabs.switch_to_index(n - 1);
                        return;
                    }
                }
                let key = s.to_ascii_lowercase();
                let action = self
                    .leader_map
                    .get(s.as_str())
                    .or_else(|| self.leader_map.get(key.as_str()))
                    .cloned();
                if let Some(action) = action {
                    if action == Action::Quit {
                        event_loop.exit();
                        return;
                    }
                    if let Some(rc) = render_ctx.as_mut() {
                        ui.handle_palette_action(action, mux, rc, config, window, wakeup_proxy);
                    }
                }
            }
            return;
        }

        // ── Ctrl+Space — toggle inline AI block ──────────────────────────────
        if ctrl && !shift && !cmd {
            if let Key::Named(NamedKey::Space) = &event.logical_key {
                if ui.ai_block.is_visible() {
                    ui.ai_block.close();
                } else {
                    ui.ai_block.open();
                }
                return;
            }
        }

        // ── Inline AI block input ────────────────────────────────────────────
        if ui.ai_block.is_visible() && !cmd {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    ui.ai_block.close();
                }
                Key::Named(NamedKey::Enter) => {
                    if ui.ai_block.is_typing() {
                        ui.submit_ai_block_query(wakeup_proxy, mux.active_shell_pid());
                    } else if ui.ai_block.is_done() {
                        ui.run_ai_block_command(mux);
                    }
                }
                Key::Named(NamedKey::Backspace) => ui.ai_block.backspace(),
                Key::Named(NamedKey::Space) => ui.ai_block.type_char(' '),
                Key::Character(s) => {
                    for ch in s.chars() {
                        ui.ai_block.type_char(ch);
                    }
                }
                _ => {}
            }
            return;
        }

        // ── Chat panel Cmd+C / Cmd+V ─────────────────────────────────────────
        if ui.is_panel_visible() && ui.panel_focused && cmd {
            if let Key::Character(s) = &event.logical_key {
                match s.as_str() {
                    "v" => {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if let Ok(text) = cb.get_text() {
                                for ch in text.chars() {
                                    ui.panel_mut().type_char(ch);
                                }
                            }
                        }
                        return;
                    }
                    "c" => {
                        let text = ui.panel().input.clone();
                        if !text.is_empty() {
                            std::thread::spawn(move || {
                                let _ =
                                    arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text));
                            });
                        }
                        return;
                    }
                    "a" => {
                        ui.panel_mut().clear_input();
                        return;
                    }
                    _ => {}
                }
            }
        }

        // ── Chat panel input ─────────────────────────────────────────────────
        if ui.is_panel_visible() && ui.panel_focused && !cmd {
            // ── Confirmation prompt mode ──────────────────────────────────────
            if matches!(
                ui.panel().state,
                crate::llm::chat_panel::PanelState::AwaitingConfirm
            ) {
                match &event.logical_key {
                    Key::Character(s) if s.as_str() == "y" => ui.confirm_yes(),
                    Key::Named(NamedKey::Enter) => ui.confirm_yes(),
                    Key::Character(s) if s.as_str() == "n" => ui.confirm_no(),
                    Key::Named(NamedKey::Escape) => ui.confirm_no(),
                    _ => {}
                }
                return;
            }
            // ── Inline agent action confirm ───────────────────────────────────
            if matches!(
                ui.panel().state,
                crate::llm::chat_panel::PanelState::ConfirmAction(_)
            ) {
                match &event.logical_key {
                    Key::Character(s) if s.as_str() == "y" => ui.confirm_action_yes(),
                    Key::Named(NamedKey::Enter) => ui.confirm_action_yes(),
                    Key::Character(s) if s.as_str() == "a" => ui.confirm_action_always(),
                    Key::Character(s) if s.as_str() == "n" => ui.confirm_action_no(),
                    Key::Named(NamedKey::Escape) => ui.confirm_action_no(),
                    _ => {}
                }
                return;
            }

            // ── File picker mode ──────────────────────────────────────────────
            if ui.file_picker_focused {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Tab) => {
                        ui.panel_mut().close_file_picker();
                        ui.file_picker_focused = false;
                    }
                    Key::Named(NamedKey::Enter) => {
                        let cwd = mux
                            .active_cwd()
                            .or_else(|| std::env::current_dir().ok())
                            .unwrap_or_default();
                        let filtered: Vec<std::path::PathBuf> = ui
                            .panel()
                            .filtered_picker_items()
                            .into_iter()
                            .cloned()
                            .collect();
                        ui.panel_mut().picker_confirm(&cwd, &filtered);
                    }
                    Key::Named(NamedKey::ArrowUp) => ui.panel_mut().picker_move_up(),
                    Key::Named(NamedKey::ArrowDown) => {
                        let len = ui.panel().filtered_picker_items().len();
                        ui.panel_mut().picker_move_down(len);
                    }
                    Key::Named(NamedKey::Backspace) => ui.panel_mut().picker_backspace(),
                    Key::Named(NamedKey::Space) => ui.panel_mut().picker_type_char(' '),
                    Key::Character(s) => {
                        for ch in s.chars() {
                            ui.panel_mut().picker_type_char(ch);
                        }
                    }
                    _ => {}
                }
                return;
            }

            // ── Chat input mode ───────────────────────────────────────────────
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if matches!(ui.panel().state, PanelState::Error(_)) {
                        ui.panel_mut().dismiss_error();
                    } else {
                        // Escape unfocuses the panel (returns to terminal) without closing it.
                        // Use leader+a or /q to close.
                        ui.panel_focused = false;
                        ui.file_picker_focused = false;
                    }
                }
                Key::Named(NamedKey::Enter) => {
                    if shift {
                        ui.panel_mut().type_char('\n');
                    } else if ui.panel().is_idle() {
                        let input = ui.panel().input.trim().to_string();
                        if input.is_empty() {
                            ui.chat_panel_run_command(mux);
                        } else if input.starts_with('/') {
                            ui.handle_slash_command(&input, config, wakeup_proxy);
                        } else {
                            let cwd = mux
                                .active_cwd()
                                .or_else(|| std::env::current_dir().ok())
                                .unwrap_or_default();
                            ui.submit_ai_query(wakeup_proxy, cwd, mux.active_shell_pid());
                        }
                    }
                }
                Key::Named(NamedKey::Tab) => {
                    // Open file picker — CWD from the active terminal's shell process.
                    let cwd = mux
                        .active_cwd()
                        .or_else(|| std::env::current_dir().ok())
                        .unwrap_or_default();
                    ui.open_file_picker_async(cwd);
                    ui.file_picker_focused = true;
                }
                Key::Named(NamedKey::Backspace) => ui.panel_mut().backspace(),
                Key::Named(NamedKey::Space) => ui.panel_mut().type_char(' '),
                Key::Named(NamedKey::ArrowLeft) => ui.panel_mut().move_cursor_left(),
                Key::Named(NamedKey::ArrowRight) => ui.panel_mut().move_cursor_right(),
                Key::Named(NamedKey::Home) => ui.panel_mut().move_cursor_home(),
                Key::Named(NamedKey::End) => ui.panel_mut().move_cursor_end(),
                Key::Named(NamedKey::ArrowUp) if !ui.panel_mut().cursor_up() => {
                    ui.panel_mut().history_up();
                }
                Key::Named(NamedKey::ArrowUp) => {}
                Key::Named(NamedKey::ArrowDown) if !ui.panel_mut().cursor_down() => {
                    ui.panel_mut().history_down();
                }
                Key::Named(NamedKey::ArrowDown) => {}
                Key::Character(s)
                    if ctrl
                        && s.as_str() == "s"
                        && ui.panel().is_idle()
                        && !ui.panel().input.trim().is_empty() =>
                {
                    // Ctrl+S: submit query (alternative to Enter).
                    let cwd = mux
                        .active_cwd()
                        .or_else(|| std::env::current_dir().ok())
                        .unwrap_or_default();
                    ui.submit_ai_query(wakeup_proxy, cwd, mux.active_shell_pid());
                }
                Key::Character(s) => {
                    for ch in s.chars() {
                        ui.panel_mut().type_char(ch);
                    }
                }
                _ => {}
            }
            return;
        }

        if ui.palette.visible {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => ui.palette.close(),
                Key::Named(NamedKey::Enter) => {
                    if let Some(action) = ui.palette.confirm() {
                        let rc = render_ctx.as_mut().expect("RenderContext");
                        ui.handle_palette_action(action, mux, rc, config, window, wakeup_proxy);
                    }
                }
                Key::Named(NamedKey::ArrowUp) => ui.palette.select_up(),
                Key::Named(NamedKey::ArrowDown) => ui.palette.select_down(),
                Key::Named(NamedKey::Backspace) => ui.palette.backspace(),
                Key::Character(s) => {
                    for ch in s.chars() {
                        ui.palette.type_char(ch);
                    }
                }
                _ => {}
            }
            return;
        }

        // ── Cmd+F — open search bar ──────────────────────────────────────────────
        if cmd && !shift && !ctrl {
            if let Key::Character(s) = &event.logical_key {
                if s.as_str() == "f" {
                    if ui.search_bar.visible {
                        ui.search_bar.close();
                    } else {
                        ui.search_bar.open();
                    }
                    return;
                }
            }
        }

        // ── Search bar input ─────────────────────────────────────────────────
        if ui.search_bar.visible && !cmd {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    ui.search_bar.close();
                }
                Key::Named(NamedKey::Enter) => {
                    if shift {
                        ui.search_bar.prev_match();
                    } else {
                        ui.search_bar.next_match();
                    }
                }
                Key::Named(NamedKey::Backspace) => ui.search_bar.backspace(),
                Key::Named(NamedKey::Space) => ui.search_bar.type_char(' '),
                Key::Character(s) => {
                    for ch in s.chars() {
                        ui.search_bar.type_char(ch);
                    }
                }
                _ => {}
            }
            return;
        }

        // ── F12 — toggle debug HUD ───────────────────────────────────────────
        if let Key::Named(NamedKey::F12) = &event.logical_key {
            if let Some(rc) = render_ctx.as_mut() {
                rc.hud_visible = !rc.hud_visible;
            }
            return;
        }

        if cmd && !shift && !ctrl {
            if let Key::Character(s) = &event.logical_key {
                match s.as_str() {
                    // System clipboard — always Cmd+C / Cmd+V, not configurable via leader.
                    "q" => {
                        event_loop.exit();
                        return;
                    }
                    "k" => {
                        if let Some(terminal) = mux.active_terminal_mut() {
                            terminal.clear_screen_and_scrollback();
                            terminal.block_manager.clear();
                            // Nudge the shell (Ctrl+L) to redraw its prompt on
                            // the freshly cleared screen.
                            terminal.write_input(b"\x0c");
                            self.pty_written = true;
                        }
                        return;
                    }
                    "c" => {
                        if let Some(terminal) = mux.active_terminal() {
                            if let Some(text) = terminal.selection_text() {
                                std::thread::spawn(move || {
                                    let _ = arboard::Clipboard::new()
                                        .and_then(|mut cb| cb.set_text(text));
                                });
                            }
                        }
                        return;
                    }
                    "v" => {
                        ui.request_paste_async(wakeup_proxy.clone());
                        return;
                    }
                    // Cmd+1-9: switch tab by index (standard macOS pattern).
                    _ => {
                        if let Ok(n) = s.parse::<usize>() {
                            if (1..=9).contains(&n) {
                                mux.tabs.switch_to_index(n - 1);
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Tab: try snippet trigger expansion first; fall through to PTY on no match.
        if event.logical_key == Key::Named(NamedKey::Tab)
            && !self.modifiers.state().shift_key()
            && !self.modifiers.state().control_key()
            && self.try_expand_snippet(config, mux)
        {
            return;
        }

        self.send_key_to_active_terminal(
            event,
            mux,
            config.keyboard.option_as_meta,
            config.input_ghost_text,
        );
    }

    /// Try to expand a snippet trigger from `input_echo`. If the last contiguous
    /// non-whitespace word matches a trigger, write backspaces + body and return true.
    /// Returns false if no trigger matched (caller should send a regular Tab).
    fn try_expand_snippet(&mut self, config: &Config, mux: &Mux) -> bool {
        if config.snippets.iter().all(|s| s.trigger.is_none()) {
            return false;
        }
        // Extract the last word (non-space sequence) from the echo buffer.
        let word: &str = self
            .input_echo
            .trim_end()
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("");
        if word.is_empty() {
            return false;
        }

        if let Some(snippet) = config
            .snippets
            .iter()
            .find(|s| s.trigger.as_deref() == Some(word))
        {
            if let Some(terminal) = mux.active_terminal() {
                // Erase the trigger word with backspaces.
                let backspaces = vec![0x7fu8; word.len()];
                terminal.scroll_to_bottom();
                terminal.write_input(&backspaces);
                terminal.write_input(snippet.body.as_bytes());
                self.pty_written = true;
                // Clear the word from the echo buffer.
                let trim_len = self.input_echo.trim_end().len();
                let new_len = trim_len.saturating_sub(word.len());
                self.input_echo.truncate(new_len);
            }
            return true;
        }
        false
    }

    pub fn send_key_to_active_terminal(
        &mut self,
        event: &KeyEvent,
        mux: &mut Mux,
        option_as_meta: bool,
        input_ghost_text: bool,
    ) {
        let mode = mux
            .active_terminal()
            .map(|t| *t.term.lock().mode())
            .unwrap_or(TermMode::empty());

        if let Some(data) =
            key_map::translate_key(&event.logical_key, self.modifiers, mode, option_as_meta)
        {
            // Update the echo buffer for snippet trigger detection.
            match &event.logical_key {
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Escape) => {
                    self.input_echo.clear();
                }
                Key::Named(NamedKey::Backspace) => {
                    self.input_echo.pop();
                }
                // Only track printable chars; reset on Ctrl sequences (data != s.as_bytes()).
                Key::Character(s) if data == s.as_bytes() => {
                    self.input_echo.push_str(s);
                    // Cap buffer to avoid unbounded growth.
                    if self.input_echo.len() > 256 {
                        let keep = self.input_echo.len() - 256;
                        self.input_echo.drain(..keep);
                    }
                }
                _ => {}
            }

            let focused = mux.focused_terminal_id();
            if let Some(terminal) = mux.active_terminal_mut() {
                terminal.scroll_to_bottom();
                terminal.input_shadow.on_key(event, &self.modifiers);
                self.last_key_instant = Some(std::time::Instant::now());
                // Every path below writes bytes to the PTY (ghost accept or the
                // main translate_key data), so arm the echo-grace window here.
                self.pty_written = true;

                // I-3: Tab or ArrowRight at end of buf → accept ghost text completion.
                // Only fires when input_ghost_text is enabled to avoid interfering with
                // zsh-autosuggestions (which also intercepts ArrowRight at end-of-line).
                let is_accept_key = matches!(
                    &event.logical_key,
                    Key::Named(NamedKey::Tab) | Key::Named(NamedKey::ArrowRight)
                );
                if is_accept_key {
                    let at_buf_end = terminal.input_shadow.cursor
                        == terminal.input_shadow.buf.len()
                        && terminal.input_shadow.active;
                    if input_ghost_text {
                        if let Some(suffix) = terminal.input_shadow.accept_ghost() {
                            terminal.write_input(suffix.as_bytes());
                            terminal.clear_selection();
                            return;
                        }
                    }
                    // If we're at buf-end but didn't accept a ghost (either disabled or no
                    // match), the shell (e.g. zsh-autosuggestions) will move the terminal
                    // cursor into text the shadow doesn't know about. Deactivate so the
                    // I-2 syntax overlay doesn't compute a wrong cmd_start_col.
                    if at_buf_end {
                        terminal.input_shadow.active = false;
                        terminal.input_shadow.ghost = None;
                    }
                }

                terminal.write_input(&data);
                terminal.clear_selection();
                if is_answer_input(&data) {
                    self.answered_panes.push(focused);
                }
            }
        }
    }
}
