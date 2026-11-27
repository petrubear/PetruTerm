// Text input for the terminal through macOS's input method machinery (dead keys such as
// Option+n then n -> "ñ", accents on international layouts, IME composition).
//
// Printable text is not written from `on_key_down`: `key_write.rs` leaves it alone and sets
// `ime_text_ok`, gpui then hands the key to the input method, which either composes (dead key:
// `replace_and_mark_text_in_range`) or delivers final text (`replace_text_in_range`), and that
// text is what reaches the PTY. Keys that `on_key_down` already wrote stop propagation so the
// input method never sees them a second time.

use std::ops::Range;

use gpui::{
    canvas, prelude::*, Bounds, Context, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, Pixels, UTF16Selection, Window,
};

use super::GpuiShellRoot;

/// Zero-size element that registers the root view as the window's input handler while the
/// terminal (the root focus handle) has focus.
pub fn anchor(view: Entity<GpuiShellRoot>, focus: FocusHandle) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
        },
    )
    .absolute()
    .size_full()
}

impl GpuiShellRoot {
    /// Window-space rect of the focused terminal's cursor cell.
    fn cursor_rect(&self) -> Option<Bounds<Pixels>> {
        let ws = self.workspaces.active();
        let tid = ws.tab_panes[ws.tabs.active_index()].focused_terminal;
        let leaf = *self.rect_cache.borrow().leaves.get(&tid)?;
        let cursor = self.terminals.get(&tid)?.cursor_info();
        let (w, h) = super::font_state::measured_cell_size();
        Some(Bounds {
            origin: gpui::point(
                leaf.origin.x + w * (cursor.col as f32),
                leaf.origin.y + h * (cursor.row as f32),
            ),
            size: gpui::size(w, h),
        })
    }

    fn write_ime_text(&mut self, text: &str) {
        let active_ws = self.workspaces.active();
        let tid = active_ws.tab_panes[active_ws.tabs.active_index()].focused_terminal;
        if let Some(terminal) = self.terminals.get(&tid) {
            terminal.scroll_to_bottom();
            terminal.write_input(text.as_bytes());
            self.note_user_input(tid, text.as_bytes());
        }
    }
}

impl EntityInputHandler for GpuiShellRoot {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.ime_marked
            .as_ref()
            .map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.ime_marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_composing = self.ime_marked.take().is_some();
        // Text the key handler did not claim (leader chords, overlays) is not for the PTY.
        if was_composing || self.ime_text_ok {
            self.ime_text_ok = false;
            self.write_ime_text(text);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_marked = (!new_text.is_empty()).then(|| new_text.to_string());
        // Redraw: the composition text is painted at the cursor (`terminal_element.rs`).
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The cursor cell, so the input method opens its candidate window next to it.
        self.cursor_rect().or(Some(element_bounds))
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
