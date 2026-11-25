// UI language switch (English <-> Japanese), applied live: new locale, new UI font, redraw.

use super::{font_state, GpuiShellRoot};

impl GpuiShellRoot {
    /// Palette item #1. Swaps the rust-i18n locale and the UI font family, rebuilds the
    /// palette's own item list (its names are translated strings), then redraws.
    pub(super) fn toggle_language(&mut self, cx: &mut gpui::Context<Self>) {
        let japanese = !font_state::ui_japanese();
        font_state::set_ui_japanese(japanese);
        rust_i18n::set_locale(if japanese { "ja" } else { "en" });
        self.palette.rebuild_keybinds(&self.config);
        // The terminal grid's font system carries the locale (kanji fallback): rebuild it.
        font_state::reload_font_config(self.config.font.clone(), cx);
        cx.notify();
    }
}
