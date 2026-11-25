# PetruTerm - Japanese UI: language toggle, UI font, furigana

> Draft 2026-11-16 (design discussed with the user, nothing built yet).
> **Goal:** every element of the app's own UI can be shown in Japanese, switched live from the
> first item of the command palette (no restart). Terminal content is never translated.

## Decisions already made

- Japanese only, no mixed "Japanese + English" mode.
- Furigana is wanted, where there is room for it.
- Two font settings: the terminal (console) font stays MonolisaCode; the UI font is separate,
  equal to the console font by default, and swaps to a Japanese font while the UI is Japanese.
- The language toggle is the first item in the command palette and the choice persists.

## Current state (verified 2026-11-16)

- `rust-i18n` is already wired. `locales/en.toml` (90 lines) and `es.toml` (58 lines). The locale is
  chosen once at startup in `src/i18n.rs` from `LANG`/`LC_ALL`/`LC_MESSAGES`.
- Only status bar and AI strings use `t!()`. Most gpui chrome (palette items, context menu,
  sidebar, tabs, settings, placeholders) is hard-coded English.
- `FontConfig.family` (`src/config/schema.rs`) is the single font for terminal and chrome.
  The chrome reads it through `font_state::font_family()` (17 call sites in 14 files).
  `font_state::reload_font_config` re-measures cell size and metrics.
- MonolisaCode has no CJK glyphs.

## Scope

Translated: palette, context menus, native menu bar, tabs, sidebar (workspaces, agents, MCP,
skills, steering), status bar, AI/chat panel labels, search bar, toasts, overlays, remote overlay,
notifications, UI-visible error messages.

Not translated: terminal output, keybind names (`Leader`, `Ctrl+F`), config keys, log lines,
LLM system prompts. (Making an agent answer in Japanese is a separate setting.)

## Stage 0 - Font spike (do this first)

Purpose: find out how a Japanese UI font behaves in the chrome before touching every string.

1. Config: add `font.ui_family` (default `nil` = same as `family`) and `font.ui_family_ja`
   (default `"Hiragino Sans"`). Keep `family` as it is, so no existing config breaks.
2. `font_state`: keep the terminal font and the UI font as separate values.
   `font_family()` (the chrome's call) returns the UI font for the active language; the grid keeps
   using the console font. Measure metrics per font.
3. Icons: Nerd Font / Powerline glyphs used in the chrome must stay on the console font. Japanese
   UI fonts do not contain them. Find where icons are drawn inline with text (one private-use
   glyph literal found in `gpui_shell` so far, more may be built from `char` constants) and render
   them with an explicit console-font family.
4. Throwaway test surface: a hard-coded Japanese label set (palette rows, one context menu, the
   status bar, a tab pill) with an icon in the same row, plus a Japanese filename printed in the
   terminal.
5. Questions the spike must answer, and what happens for each outcome:
   - Do icons render next to Japanese text? If not: split text and icon runs everywhere.
   - Do fixed-width rows (status bar segments, palette keybind column, tab pills) survive a
     proportional font? If not: measure text instead of assuming cell widths.
   - Row height with the Japanese font: does `header_row_min_height` need to be per-language?
   - Does a Japanese filename in the terminal grid render and align acceptably with MonolisaCode
     plus the existing fallback? Report only. Fixing wide-character fallback is out of scope.
   - Does `reload_font_config` swap fonts live without artifacts or a stale glyph cache?
6. Exit criteria: a short write-up of the answers; go / no-go on using a proportional UI font;
   adjust the later stages if needed. The spike code is discarded or kept only where it is already
   the real design (config fields, `font_state` split).

## Stage 1 - Language switch

1. A `Language` setting (`en`, `es`, `ja`; `ja.toml` added). Precedence: saved choice in the
   state file, then `LANG` detection, then `en`.
2. Switching calls `rust_i18n::set_locale`, swaps the effective UI font (Stage 0), rebuilds anything
   that cached translated strings, then `cx.notify()`.
3. Command palette: the first item is the language toggle (label shows the target, for example
   "Language: 日本語" / "Language: English"). The palette items are built on demand, or hold a
   key instead of a finished string, and the fuzzy matcher searches the current language.
4. Native menu bar (muda) titles get rebuilt on a language change.
5. Persist the choice (state file in the config dir, separate from `config.lua` so hot reload
   does not fight it).

## Stage 2 - String sweep

Move the hard-coded strings area by area into `locales/*.toml`, adding the key to `en`, `es`
and `ja` together:
palette, context menus, tabs, sidebar, status bar, AI/chat panel, search bar, toasts, overlays,
agents/pmsg views, notifications, error messages shown in the UI.

- Keep keys grouped by area, like the existing `[status]` and `[ai]` tables.
- A test fails if a key present in `en.toml` is missing in `ja.toml` (and `es.toml`).
- Check Japanese widths on every fixed-width surface as each area lands.

## Stage 3 - Furigana

- Markup in `ja.toml` strings: `{設定|せってい}` (base|reading). Plain kana and ASCII need no
  markup. Readings are written by hand with the translation, not generated.
- A small `ruby_text` element renders annotated chunks as a column (small reading above the base),
  and the rest as normal text. `t_ruby!`-style helper returns the parsed segments, with the plain
  base text available for search and accessibility.
- Where: palette, context menus, sidebar, settings, AI/chat panel, overlays (surfaces with spare
  row height). Not in the tab pills and status bar (fixed height): plain kanji there.
- A second palette toggle, "Furigana on/off", right under the language toggle. Persisted the
  same way. When off, the markup is stripped and the base text is shown.
- Row heights grow only when furigana is on and the string actually contains annotated chunks.

## Config summary

```lua
font = {
  family       = "MonolisaCode Nerd Font",  -- terminal (console) font
  ui_family    = nil,                       -- nil = same as family
  ui_family_ja = "Hiragino Sans",           -- UI font while the language is Japanese
}
```

## Open points

- The Japanese strings are written by the assistant. They should be reviewed by the user, and
  every string lives in `ja.toml`, so corrections are a one-file edit.
- Wide (2-cell) Japanese characters in the terminal grid depend on the renderer's fallback font;
  perfect alignment would need a combined Latin + Japanese monospace font. Not part of this
  work. Stage 0 only reports how it behaves.
- Installing a font is the user's decision; the defaults use fonts that ship with macOS.

## Risks

- Proportional UI font breaks layouts that assume monospace cells (Stage 0 point 5).
- Missing icon glyphs in the Japanese UI font (tofu boxes) if icons are not pinned to the
  console font.
- Cached translated strings that do not refresh on a live switch (palette items, menu bar).
- Row height growth from furigana in surfaces with fixed heights.
