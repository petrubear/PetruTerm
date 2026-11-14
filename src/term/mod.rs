pub mod agents;
pub mod attention;
pub mod blocks;
pub mod color;
pub mod flag_db;
pub mod input_shadow;
pub mod messaging;
pub mod osc133;
pub mod osc_notify;
pub mod pty;
pub mod pty_activity;
pub mod search;
pub mod snapshot;
pub mod tee;
pub mod tokenizer;

pub use alacritty_terminal::vte::ansi::CursorShape;
pub use blocks::BlockManager;
pub use input_shadow::InputShadow;
pub use osc133::Osc133Marker;
pub use pty::{Pty, PtyEvent, PtyEventProxy, Wakeup};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config as TermConfig, TermMode};
use alacritty_terminal::Term;
use anyhow::Result;
use std::cell::Cell;
use std::sync::Arc;

use crate::app::pty_schedule::WakeupGate;
use crate::config::Config;

/// Cursor rendering info extracted from the terminal for one frame.
#[derive(Debug, Clone, Copy)]
pub struct CursorInfo {
    pub col: usize,
    pub row: usize,
    pub shape: CursorShape,
    pub visible: bool,
}

/// Minimal struct implementing `alacritty_terminal::grid::Dimensions`
/// so we can construct a `Term` without needing a full SizeInfo.
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
    pub scrollback: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows + self.scrollback
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

/// Wraps an alacritty_terminal::Term instance + its PTY for a single pane.
pub struct Terminal {
    /// The alacritty terminal state (grid, parser, scrollback).
    /// Shared with the PTY I/O thread via FairMutex.
    pub term: Arc<FairMutex<Term<PtyEventProxy>>>,
    /// The PTY (process I/O, input notifier).
    pub pty: Pty,
    /// Current terminal dimensions. `Cell` rather than plain `u16` so
    /// `resize` can take `&self`: callers hold terminals behind `Rc<Terminal>`
    /// (gpui_shell, for cheap sharing into per-frame render elements) where
    /// `&mut Terminal` isn't obtainable without an unsound `Rc::get_mut`
    /// assumption. Every other piece of resizable state here (`term`, `pty`)
    /// is already interior-mutable for the same reason.
    pub cols: Cell<u16>,
    pub rows: Cell<u16>,
    /// PID of the shell child process (for CWD resolution).
    pub child_pid: u32,
    /// OSC 133 command block tracker for this pane.
    /// Value of `PETRUTERM_PANE_ID` in this pane's shell; maps control-socket messages back
    /// to this terminal.
    pub pane_uid: u64,
    pub block_manager: BlockManager,
    /// Shadow of the current input line for decoration (syntax colour, ghost text).
    pub input_shadow: InputShadow,
}

impl Terminal {
    /// Create a new terminal pane: initialize the grid and spawn the shell.
    /// `cell_width` / `cell_height` are physical pixel dimensions of one cell
    /// (used in the TIOCSWINSZ ioctl for image-protocol-aware programs).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        config: &Config,
        cols: u16,
        rows: u16,
        cell_width: u16,
        cell_height: u16,
        wakeup: Wakeup,
        wakeup_gate: Arc<WakeupGate>,
        working_directory: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        let term_config = TermConfig {
            scrolling_history: config.scrollback_lines as usize,
            kitty_keyboard: true,
            ..Default::default()
        };

        let size = TermSize {
            cols: cols as usize,
            rows: rows as usize,
            scrollback: config.scrollback_lines as usize,
        };

        let pane_uid = crate::ipc::next_pane_uid();
        let (pty, term) = Pty::spawn(
            config,
            cols,
            rows,
            cell_width,
            cell_height,
            wakeup,
            wakeup_gate,
            working_directory,
            term_config,
            &size,
            &crate::ipc::pane_env(pane_uid, &config.shell),
        )?;

        let child_pid = pty.child_pid;

        Ok(Self {
            term,
            pty,
            cols: Cell::new(cols),
            rows: Cell::new(rows),
            child_pid,
            pane_uid,
            block_manager: BlockManager::new(),
            input_shadow: InputShadow::new(),
        })
    }

    /// Resize the terminal grid and PTY.
    pub fn resize(
        &self,
        cols: u16,
        rows: u16,
        scrollback: usize,
        cell_width: u16,
        cell_height: u16,
    ) {
        self.cols.set(cols);
        self.rows.set(rows);

        let new_size = TermSize {
            cols: cols as usize,
            rows: rows as usize,
            scrollback,
        };
        self.term.lock().resize(new_size);

        self.pty.resize(cols, rows, cell_width, cell_height);
    }

    /// Write keyboard input bytes to the PTY.
    pub fn write_input(&self, data: &[u8]) {
        self.pty.write(data);
    }

    /// Subscribe to this pane's output: the first chunk is a snapshot of the current
    /// screen, then raw PTY bytes follow in order. See `tee` for the ordering guarantee.
    pub fn subscribe_remote(
        &self,
        capacity: usize,
    ) -> crossbeam_channel::Receiver<tee::RemoteChunk> {
        let term = self.term.lock_unfair();
        self.pty
            .tee
            .subscribe(snapshot::snapshot_ansi(&*term), capacity)
    }

    /// Clear the visible screen and scrollback, moving the cursor home.
    ///
    /// The erase sequence is fed through the VTE parser (the grid output path,
    /// same as `clear`'s output) so the clear is deterministic. Writing it to
    /// the PTY stdin instead would depend on the tty echo mode and not reliably
    /// clear the grid.
    pub fn clear_screen_and_scrollback(&self) {
        use alacritty_terminal::vte::ansi::{Processor as VteProcessor, StdSyncHandler};
        let mut processor: VteProcessor<StdSyncHandler> = VteProcessor::new();
        let mut term = self.term.lock();
        processor.advance(&mut *term, b"\x1b[H\x1b[2J\x1b[3J");
    }

    /// Start a new text selection at the given viewport cell coordinate.
    /// Adjusts for display_offset so the selection is anchored in buffer space.
    pub fn start_selection(&self, col: usize, row: usize, ty: SelectionType) {
        let mut term = self.term.lock();
        let display_offset = term.grid().display_offset() as i32;
        let point = Point::new(Line(row as i32 - display_offset), Column(col));
        term.selection = Some(Selection::new(ty, point, Direction::Left));
    }

    /// Extend the active selection to the given viewport cell coordinate.
    /// Adjusts for display_offset so the selection tracks the scrolled position.
    pub fn update_selection(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let display_offset = term.grid().display_offset() as i32;
        let point = Point::new(Line(row as i32 - display_offset), Column(col));
        if let Some(sel) = &mut term.selection {
            sel.update(point, Direction::Right);
            // Include both end cells whichever way the drag goes. With the fixed sides above,
            // a right-to-left drag dropped the cell under the pointer and the cell it started on.
            sel.include_all();
        }
    }

    /// Return the currently selected text, if any.
    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    /// Clear any active selection.
    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    /// Scroll the viewport by `delta` lines (positive = toward history,
    /// negative = toward the live bottom -- verified against
    /// `alacritty_terminal::grid::Grid::scroll_display`'s own
    /// `Scroll::Delta` handling, which clamps `display_offset + delta`
    /// into `[0, history_size]`; `display_offset` increasing means further
    /// back in scrollback).
    pub fn scroll_display(&self, delta: i32) {
        self.term.lock().scroll_display(Scroll::Delta(delta));
    }

    /// Scroll the viewport to the bottom (display_offset = 0).
    pub fn scroll_to_bottom(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// Return (display_offset, history_size) for scroll bar positioning.
    /// display_offset = 0 means at the bottom; display_offset = history_size means at the top.
    pub fn scrollback_info(&self) -> (usize, usize) {
        self.with_term(|term| {
            let offset = term.grid().display_offset();
            let history = term.grid().history_size();
            (offset, history)
        })
    }

    /// Cursor position and shape for the current frame.
    pub fn cursor_info(&self) -> CursorInfo {
        self.with_term(|term| {
            let content = term.renderable_content();
            CursorInfo {
                col: content.cursor.point.column.0,
                row: content.cursor.point.line.0.max(0) as usize,
                shape: content.cursor.shape,
                visible: content.display_offset == 0 && content.cursor.shape != CursorShape::Hidden,
            }
        })
    }

    /// Return whether bracketed paste mode is active.
    pub fn bracketed_paste_mode(&self) -> bool {
        self.term.lock().mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn is_alt_screen(&self) -> bool {
        self.term.lock().mode().contains(TermMode::ALT_SCREEN)
    }

    /// Return the active mouse mode flags: (any_reporting, sgr, motion).
    pub fn mouse_mode_flags(&self) -> (bool, bool, bool) {
        let mode = *self.term.lock().mode();
        let any = mode.intersects(
            TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG,
        );
        let sgr = mode.contains(TermMode::SGR_MOUSE);
        let motion = mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG);
        (any, sgr, motion)
    }

    /// Lock and inspect the terminal grid. The closure receives a reference
    /// to the locked Term for read-only access during rendering.
    pub fn with_term<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&Term<PtyEventProxy>) -> R,
    {
        f(&self.term.lock())
    }
}

// ── CWD resolution ────────────────────────────────────────────────────────────

/// Returns the current working directory of a process by PID.
/// On macOS uses `proc_pidinfo`; on Linux reads `/proc/{pid}/cwd`.
pub fn process_cwd(pid: u32) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use std::mem;
        let mut info: libc::proc_vnodepathinfo = unsafe { mem::zeroed() };
        let size = mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        let ret = unsafe {
            libc::proc_pidinfo(
                pid as libc::pid_t,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                &mut info as *mut _ as *mut libc::c_void,
                size,
            )
        };
        if ret <= 0 {
            return None;
        }
        // vip_path is [[c_char; 32]; 32] = 1024 bytes; reinterpret in-place, no allocation.
        // SAFETY: c_char is i8 on macOS; reinterpreting as u8 is always valid for path bytes.
        let path_bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(info.pvi_cdir.vip_path.as_ptr() as *const u8, 1024)
        };
        let end = path_bytes.iter().position(|&b| b == 0).unwrap_or(1024);
        let s = std::str::from_utf8(&path_bytes[..end]).ok()?;
        if s.is_empty() {
            return None;
        }
        Some(std::path::PathBuf::from(s))
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::fs::read_link(format!("/proc/{}/cwd", pid)).ok()
    }
}

#[cfg(test)]
mod notify_pty_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    /// End to end: a real PTY child prints notification sequences and they come out of the
    /// reader thread as `PtyEvent::Notify` (BEL and ST terminators, emoji, ConEmu progress
    /// ignored). The "shell" is a script so no line editor sits between us and the bytes.
    #[test]
    fn real_pty_child_notification_sequences_become_notify_events() {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("fake-shell.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf '\\033]9;first \u{2705}\\007\\033]9;4;1;50\\007\\033]777;notify;T;b;c\\033\\\\'\nsleep 5\n",
        )
        .expect("write script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        let config = Config {
            shell: script.to_string_lossy().into_owned(),
            ..Config::default()
        };
        let terminal = Terminal::new(
            &config,
            80,
            24,
            8,
            16,
            Arc::new(|| {}),
            Arc::new(WakeupGate::new()),
            Some(dir.path().to_path_buf()),
        )
        .expect("spawn the fake shell in a PTY");

        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while got.len() < 2 && Instant::now() < deadline {
            if let Ok(PtyEvent::Notify(n)) =
                terminal.pty.rx.recv_timeout(Duration::from_millis(100))
            {
                got.push(n);
            }
        }
        assert_eq!(
            got,
            vec![
                osc_notify::OscNotification {
                    title: None,
                    body: "first ✅".to_string()
                },
                osc_notify::OscNotification {
                    title: Some("T".to_string()),
                    body: "b;c".to_string()
                },
            ]
        );
    }

    /// A subscriber attached after some output gets that output in the snapshot, and output
    /// produced afterwards as live chunks.
    #[test]
    fn real_pty_remote_subscriber_gets_snapshot_then_live_output() {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("fake-shell.sh");
        let marker = dir.path().join("go");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf 'before'\nwhile [ ! -e '{}' ]; do sleep 0.05; done\nprintf 'after'\nsleep 5\n",
                marker.display()
            ),
        )
        .expect("write script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let config = Config {
            shell: script.to_string_lossy().into_owned(),
            ..Config::default()
        };
        let terminal = Terminal::new(
            &config,
            80,
            24,
            8,
            16,
            Arc::new(|| {}),
            Arc::new(WakeupGate::new()),
            Some(dir.path().to_path_buf()),
        )
        .expect("spawn the fake shell in a PTY");

        // Wait until "before" reached the grid, then subscribe and release the script.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !String::from_utf8_lossy(&snapshot::snapshot_ansi(&*terminal.term.lock()))
            .contains("before")
        {
            assert!(Instant::now() < deadline, "shell never printed");
            std::thread::sleep(Duration::from_millis(20));
        }
        let rx = terminal.subscribe_remote(64);
        std::fs::write(&marker, "").expect("release script");

        let first = rx.recv_timeout(Duration::from_secs(5)).expect("snapshot");
        match first {
            tee::RemoteChunk::Snapshot(s) => {
                assert!(String::from_utf8_lossy(&s).contains("before"));
            }
            other => panic!("expected snapshot first, got {other:?}"),
        }
        let mut live = Vec::new();
        while !String::from_utf8_lossy(&live).contains("after") {
            match rx
                .recv_timeout(Duration::from_secs(5))
                .expect("live output")
            {
                tee::RemoteChunk::Output(b) => live.extend(b),
                other => panic!("expected output, got {other:?}"),
            }
        }
        assert!(!String::from_utf8_lossy(&live).contains("before"));
    }

    /// The shell of a new pane sees its own `PETRUTERM_PANE_ID` (matching `pane_uid`) and
    /// `PETRUTERM_BIN`, so hooks run inside it can report back.
    #[test]
    fn real_pty_child_sees_pane_identity_env() {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("fake-shell.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf '\\033]9;%s|%s\\007' \"$PETRUTERM_PANE_ID\" \"$PETRUTERM_BIN\"\nsleep 5\n",
        )
        .expect("write script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let config = Config {
            shell: script.to_string_lossy().into_owned(),
            ..Config::default()
        };
        let terminal = Terminal::new(
            &config,
            80,
            24,
            8,
            16,
            Arc::new(|| {}),
            Arc::new(WakeupGate::new()),
            Some(dir.path().to_path_buf()),
        )
        .expect("spawn the fake shell in a PTY");

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut body = None;
        while body.is_none() && Instant::now() < deadline {
            if let Ok(PtyEvent::Notify(n)) =
                terminal.pty.rx.recv_timeout(Duration::from_millis(100))
            {
                body = Some(n.body);
            }
        }
        let body = body.expect("notify event with env values");
        let (id, bin) = body.split_once('|').expect("id|bin");
        assert_eq!(id, terminal.pane_uid.to_string());
        assert!(!bin.is_empty());
    }
}
