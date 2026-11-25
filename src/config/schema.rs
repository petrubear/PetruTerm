use secrecy::SecretString;
use serde::{Deserialize, Serialize};

/// Top-level resolved configuration. All Lua config values are deserialized into this.
/// Fields are grouped by the default Lua file that sets them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    // ui.lua
    pub font: FontConfig,
    pub colors: ColorScheme,
    pub window: WindowConfig,
    /// Colorize the command being typed based on token type.
    /// Set to `false` if you use zsh-syntax-highlighting or similar.
    pub input_syntax_highlight: bool,
    /// Show history-based ghost text after the cursor while typing.
    /// Set to `false` if you use zsh-autosuggestions or fish shell -- they
    /// already provide this feature and the two will conflict visually.
    pub input_ghost_text: bool,
    pub status_bar: StatusBarConfig,
    // perf.lua
    pub scrollback_lines: u32,
    pub enable_scroll_bar: bool,
    pub max_fps: u32,
    /// GPU power preference used when selecting the wgpu adapter at startup.
    /// `"high_performance"` prefers the discrete GPU; `"low_power"` prefers the
    /// integrated GPU. Has no effect at runtime -- requires a restart to apply.
    pub gpu_preference: GpuPreference,
    pub battery_saver: BatterySaverMode,
    // keybinds.lua
    pub keybind_style: KeybindStyle,
    pub leader: LeaderConfig,
    pub keyboard: KeyboardConfig,
    pub keys: Vec<KeyBind>,
    // llm.lua
    pub llm: LlmConfig,
    // snippets.lua
    pub snippets: Vec<SnippetConfig>,
    // notifications.lua
    pub notifications: NotificationsConfig,
    pub agents: AgentsConfig,
    pub remote: RemoteConfig,
    // config.lua
    pub shell: String,
    pub shell_integration: bool,
    pub workspaces: WorkspacesConfig,
}

/// Keyboard behaviour options.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KeyboardConfig {
    /// When `true`, the Option/Alt key sends an ESC prefix (Meta key — useful for
    /// Emacs / readline Alt+letter shortcuts).
    /// When `false` (default), Option acts as a compose key and the OS-composed
    /// character is sent as-is — correct for non-US keyboards (Spanish, ISO, etc.)
    /// where characters like `{`, `}`, `@`, `#` require Option+key.
    pub option_as_meta: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusBarConfig {
    pub enabled: bool,
    pub position: StatusBarPosition,
    pub style: StatusBarStyle,
    /// Run `git status --porcelain` to show dirty indicator (`*`) next to branch name.
    /// Costs an extra subprocess every 5 s on top of `git branch`.
    pub git_dirty_check: bool,
}

impl Default for StatusBarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: StatusBarPosition::Bottom,
            style: StatusBarStyle::Powerline,
            git_dirty_check: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StatusBarPosition {
    Top,
    Bottom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StatusBarStyle {
    /// Plain text separators: ` › ` between left segments, ` │ ` between right segments.
    Plain,
    /// Nerd Font powerline arrows:  (U+E0B0) for left,  (U+E0B2) for right.
    #[default]
    Powerline,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font: FontConfig::default(),
            colors: ColorScheme::petru_dark(),
            window: WindowConfig::default(),
            input_syntax_highlight: false,
            input_ghost_text: false,
            status_bar: StatusBarConfig::default(),
            scrollback_lines: 10_000,
            enable_scroll_bar: true,
            max_fps: 60,
            gpu_preference: GpuPreference::default(),
            battery_saver: BatterySaverMode::default(),
            keybind_style: KeybindStyle::default(),
            leader: LeaderConfig::default(),
            keyboard: KeyboardConfig::default(),
            keys: vec![],
            llm: LlmConfig::default(),
            snippets: vec![],
            notifications: NotificationsConfig::default(),
            agents: AgentsConfig::default(),
            remote: RemoteConfig::default(),
            shell: std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()),
            shell_integration: true,
            workspaces: WorkspacesConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatterySaverMode {
    /// Activate restrictions automatically when running on battery power.
    #[default]
    Auto,
    /// Always apply restrictions, regardless of power source.
    Always,
    /// Never apply restrictions.
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GpuPreference {
    /// Prefer the integrated / low-power GPU (better battery life).
    /// On Apple Silicon this still uses the single unified GPU but requests the
    /// low-power power-state from Metal.
    #[default]
    LowPower,
    /// Prefer the discrete / high-performance GPU (best rendering speed).
    HighPerformance,
    /// Let wgpu choose without any preference hint.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStyle {
    /// Render a GPU overlay toast inside the terminal window.
    Toast,
    /// Deliver via macOS Notification Center (requires notification permission) (default).
    #[default]
    Native,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationsConfig {
    pub style: NotificationStyle,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            style: NotificationStyle::Native,
        }
    }
}

/// Agent attention layer: how a pane that needs the user (OSC 9/99/777 notification,
/// optionally BEL) is surfaced. See `docs/superpowers/specs/2026-10-15-agent-attention-design.md`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentsConfig {
    /// Deliver a notification when a pane the user is not looking at asks for attention.
    pub notifications: bool,
    /// Show the tab dot / pane ring for panes that need attention.
    pub ring: bool,
    /// Treat BEL as "needs attention" (off by default: vim and tab completion ring it too).
    pub bell_attention: bool,
    /// Extra agents for the sidebar "Agents" list, merged over the built-in defaults.
    #[serde(default)]
    pub recognized: Vec<crate::term::agents::RecognizedAgent>,
    /// How much of an agent's current action the Agents list shows: "full", "tool" or "off".
    #[serde(default)]
    pub activity: crate::term::agents::ActivityDetail,
    /// Infer working/idle from terminal output for agents with no hook-reported state.
    #[serde(default = "default_true")]
    pub output_state: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AgentsConfig {
    fn default() -> Self {
        Self {
            notifications: true,
            ring: true,
            bell_attention: false,
            recognized: Vec::new(),
            activity: crate::term::agents::ActivityDetail::Full,
            output_state: true,
        }
    }
}

/// Remote access from a phone. Never starts by itself; see `remote`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    /// Relay this desktop dials, e.g. `wss://relay.example.com`. `"builtin"` (the default)
    /// runs a relay inside the app while remote access is on, for phones on the same network.
    pub relay: String,
    /// Port of the built-in relay.
    pub port: u16,
    /// Relay URL written into pairing codes for phones. Defaults to this computer's LAN
    /// address with the built-in relay, or to `relay` otherwise.
    pub relay_public: Option<String>,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            relay: "builtin".into(),
            port: 8787,
            relay_public: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspacesConfig {
    pub auto_save_on_exit: bool,
}

impl Default for WorkspacesConfig {
    fn default() -> Self {
        Self {
            auto_save_on_exit: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontConfig {
    /// Primary font family name (the terminal grid's font).
    pub family: String,
    /// Font for the app's own UI text (tabs, palette, sidebar, ...). `None` = same as `family`.
    pub ui_family: Option<String>,
    /// UI font used instead of `ui_family` while the UI language is Japanese.
    pub ui_family_ja: String,
    /// Font size in points.
    pub size: f32,
    /// Line height multiplier (1.0 = no extra leading, 1.2 = 20% extra).
    pub line_height: f32,
    /// HarfBuzz OpenType feature tags, e.g. ["calt=1", "liga=1", "dlig=1"].
    pub features: Vec<String>,
    /// Enable LCD subpixel antialiasing (FreeType LCD mode, 3× horizontal resolution).
    pub lcd_antialiasing: bool,
    /// Font file path for LCD AA. None means LCD AA is disabled or font couldn't be located.
    pub font_path: Option<std::path::PathBuf>,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "MonolisaCode Nerd Font".into(),
            ui_family: None,
            ui_family_ja: "Kusunoki Mono".into(),
            size: 16.0,
            line_height: 1.4,
            features: vec!["calt=1".into(), "liga=1".into(), "dlig=1".into()],
            lcd_antialiasing: true,
            font_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowConfig {
    pub initial_width: Option<u32>,
    pub initial_height: Option<u32>,
    pub start_maximized: bool,
    pub title_bar_style: TitleBarStyle,
    pub padding: Padding,
    pub opacity: f32,
    /// macOS window vibrancy/blur behind the content.
    #[serde(default)]
    pub blur: WindowBlur,
}

/// macOS vibrancy material drawn behind the (transparent) window content.
/// `None` disables blur; `Dark`/`Light` pick the NSVisualEffectView material.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowBlur {
    #[default]
    None,
    Dark,
    Light,
}

impl WindowConfig {
    /// Alpha of the window background: `opacity` when below 1.0, a fixed 0.82
    /// when blur is on (so the vibrancy stays visible), otherwise fully opaque.
    pub fn background_alpha(&self) -> f32 {
        if self.opacity < 1.0 {
            self.opacity
        } else if self.blur != WindowBlur::None {
            0.82
        } else {
            1.0
        }
    }

    // Read by gpui_shell::render, which only exists in lib.rs's module tree --
    // main.rs's separate `mod config` compiles this impl too, where it's unread.
    #[allow(dead_code)]
    pub fn is_translucent(&self) -> bool {
        self.opacity < 1.0 || self.blur != WindowBlur::None
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            initial_width: None,
            initial_height: None,
            start_maximized: true,
            title_bar_style: TitleBarStyle::Custom,
            padding: Padding {
                left: 10,
                right: 10,
                top: 5, // gap below the titlebar; the titlebar height itself is added internally
                bottom: 5,
            },
            opacity: 1.0,
            blur: WindowBlur::None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TitleBarStyle {
    #[default]
    Custom,
    Native,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Padding {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

/// RGBA color scheme for a terminal theme. All values are linear [0.0, 1.0].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorScheme {
    pub foreground: [f32; 4],
    pub background: [f32; 4],
    pub cursor_bg: [f32; 4],
    pub cursor_fg: [f32; 4],
    pub cursor_border: [f32; 4],
    pub selection_bg: [f32; 4],
    pub selection_fg: [f32; 4],
    /// Normal ANSI colors 0-7.
    pub ansi: [[f32; 4]; 8],
    /// Bright ANSI colors 8-15.
    pub brights: [[f32; 4]; 8],

    // ── Semantic UI tokens ────────────────────────────────────────────────
    // All default to [0,0,0,0] as sentinel; derive_ui_colors() fills them
    // from base colors when not explicitly set by a theme.
    /// Focus border, toast border, sidebar accent. Default: cursor_bg.
    #[serde(default)]
    pub ui_accent: [f32; 4],
    /// Background for panels, sidebar, palette, chat header. Default: background +15% brightness.
    #[serde(default)]
    pub ui_surface: [f32; 4],
    /// Selected item in palette / sidebar. Default: selection_bg.
    #[serde(default)]
    pub ui_surface_active: [f32; 4],
    /// Hover item in palette / sidebar / context menu. Default: background +8% brightness.
    #[serde(default)]
    pub ui_surface_hover: [f32; 4],
    /// Separators and secondary text. Default: foreground at 35% alpha.
    #[serde(default)]
    pub ui_muted: [f32; 4],
    /// Positive indicators ("yes" confirm, success). Default: ansi[2] (green, 0-indexed).
    #[serde(default)]
    pub ui_success: [f32; 4],
    /// Semi-transparent background for toasts and modals. Default: background at 0.95 alpha.
    #[serde(default)]
    pub ui_overlay: [f32; 4],
    /// Pane separator lines. Default: background +17% brightness (opaque).
    #[serde(default)]
    pub ui_border: [f32; 4],
}

impl ColorScheme {
    /// Fill any UI token that is still the zero sentinel from base colors.
    /// Call this after deserialization when tokens may not have been specified.
    pub fn derive_ui_colors(&mut self) {
        let zero = [0.0f32; 4];
        if self.ui_accent == zero {
            self.ui_accent = self.cursor_bg;
        }
        if self.ui_surface == zero {
            let [r, g, b, _] = self.background;
            self.ui_surface = [
                (r + 0.15).min(1.0),
                (g + 0.15).min(1.0),
                (b + 0.15).min(1.0),
                1.0,
            ];
        }
        if self.ui_surface_active == zero {
            self.ui_surface_active = self.selection_bg;
        }
        if self.ui_surface_hover == zero {
            let [r, g, b, _] = self.background;
            self.ui_surface_hover = [
                (r + 0.08).min(1.0),
                (g + 0.08).min(1.0),
                (b + 0.08).min(1.0),
                1.0,
            ];
        }
        if self.ui_muted == zero {
            let [r, g, b, _] = self.foreground;
            self.ui_muted = [r, g, b, 0.35];
        }
        if self.ui_success == zero {
            self.ui_success = self.ansi[2];
        }
        if self.ui_overlay == zero {
            let [r, g, b, _] = self.background;
            self.ui_overlay = [r, g, b, 0.95];
        }
        if self.ui_border == zero {
            let [r, g, b, _] = self.background;
            self.ui_border = [
                (r + 0.17).min(1.0),
                (g + 0.17).min(1.0),
                (b + 0.17).min(1.0),
                1.0,
            ];
        }
    }

    /// PetruTheme Dark -- the shipped default (mirrors config/default/ui.lua).
    /// `ui_border` is left to `derive_ui_colors`, like the Lua default does.
    pub fn petru_dark() -> Self {
        fn hex(s: &str) -> [f32; 4] {
            let s = s.trim_start_matches('#');
            let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0) as f32 / 255.0;
            let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0) as f32 / 255.0;
            let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0) as f32 / 255.0;
            [r, g, b, 1.0]
        }
        let [r, g, b, _] = hex("#0c0e11");
        let mut scheme = Self {
            foreground: hex("#eef0f2"),
            background: hex("#13171b"),
            cursor_bg: hex("#fc9783"),
            cursor_fg: hex("#eef0f2"),
            cursor_border: hex("#fc9783"),
            selection_bg: hex("#3b4754"),
            selection_fg: hex("#ccd1d7"),
            ansi: [
                hex("#3b4754"),
                hex("#fc83a5"),
                hex("#8dfc83"),
                hex("#fcd583"),
                hex("#83b1fc"),
                hex("#fc83dc"),
                hex("#83fce8"),
                hex("#ccd1d7"),
            ],
            brights: [
                hex("#4c5b6c"),
                hex("#fdabc2"),
                hex("#b2fdab"),
                hex("#fde2ab"),
                hex("#abcafd"),
                hex("#fdabe7"),
                hex("#abfdef"),
                hex("#e3e6e9"),
            ],
            ui_accent: hex("#b983fc"),
            ui_surface: hex("#0c0e11"),
            ui_surface_active: hex("#3b4754"),
            ui_surface_hover: hex("#1f262d"),
            ui_muted: hex("#a4adb7"),
            ui_success: hex("#8dfc83"),
            ui_overlay: [r, g, b, 0xf2 as f32 / 255.0],
            ui_border: [0.0; 4],
        };
        scheme.derive_ui_colors();
        scheme
    }

    #[cfg(test)]
    pub fn dracula_pro() -> Self {
        fn hex(s: &str) -> [f32; 4] {
            let s = s.trim_start_matches('#');
            let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0) as f32 / 255.0;
            let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0) as f32 / 255.0;
            let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0) as f32 / 255.0;
            [r, g, b, 1.0]
        }
        fn hexa(s: &str, a: f32) -> [f32; 4] {
            let [r, g, b, _] = hex(s);
            [r, g, b, a]
        }
        Self {
            foreground: hex("#e0e0e8"),
            background: hex("#0e0e10"),
            cursor_bg: hex("#9580ff"),
            cursor_fg: hex("#f8f8f2"),
            cursor_border: hex("#9580ff"),
            selection_bg: hex("#454158"),
            selection_fg: hex("#c6c6c2"),
            ansi: [
                hex("#22212c"),
                hex("#ff9580"),
                hex("#8aff80"),
                hex("#ffff80"),
                hex("#9580ff"),
                hex("#ff80bf"),
                hex("#80ffea"),
                hex("#f8f8f2"),
            ],
            brights: [
                hex("#504c67"),
                hex("#ffaa99"),
                hex("#a2ff99"),
                hex("#ffff99"),
                hex("#aa99ff"),
                hex("#ff99cc"),
                hex("#99ffee"),
                hex("#ffffff"),
            ],
            ui_accent: hex("#9580ff"),         // purple — matches cursor_bg
            ui_surface: hex("#1a1a22"),        // panel bg — elevated, slight cool tint
            ui_surface_active: hex("#454158"), // selection_bg
            ui_surface_hover: hex("#232330"),  // one step above the surface
            ui_muted: hexa("#e0e0e8", 0.35),   // foreground at 35% alpha
            ui_success: hex("#8aff80"),        // ansi green
            ui_overlay: hexa("#1a1a22", 0.95), // panel bg near-opaque
            ui_border: hex("#33333f"),         // subtle outline on surfaces
        }
    }

    /// Returns the background as a wgpu-compatible Color (linear sRGB).
    pub fn background_wgpu(&self) -> wgpu::Color {
        let [r, g, b, a] = self.background;
        wgpu::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        }
    }

    /// Surface clear color honoring window translucency.
    /// Alpha comes from `window.opacity`; if opacity is 1.0 but blur is enabled,
    /// falls back to 0.82 so the vibrancy behind the surface stays visible.
    pub fn clear_color(&self, window: &WindowConfig) -> wgpu::Color {
        let mut c = self.background_wgpu();
        c.a = window.background_alpha() as f64;
        c
    }

    /// When the window is translucent (blur enabled or `opacity < 1`), drop
    /// the alpha of the chrome card surfaces so the vibrancy / wallpaper filters
    /// subtly through panels, sidebar, palette and menus. Terminal translucency
    /// is handled separately by [`clear_color`]. Borders, selection/active fills
    /// and the status bar stay opaque for legibility and crisp edges.
    ///
    /// Safe to call once per (re)load: it starts from freshly-derived opaque
    /// tokens, so it is not cumulative across theme reloads.
    pub fn apply_blur_translucency(&mut self, window: &WindowConfig) {
        let a = if window.opacity < 1.0 {
            window.opacity.clamp(0.5, 1.0)
        } else if window.blur != WindowBlur::None {
            0.85
        } else {
            return;
        };
        self.ui_surface[3] = a;
        self.ui_surface_hover[3] = a;
    }

    /// Map a terminal color index (0-15) to RGBA.
    pub fn index_color(&self, idx: u8) -> [f32; 4] {
        match idx {
            0..=7 => self.ansi[idx as usize],
            8..=15 => self.brights[(idx - 8) as usize],
            _ => self.foreground,
        }
    }

    /// Derive status bar colors from the active theme so the status bar follows
    /// theme changes automatically (AUDIT-THEME-01).
    pub fn status_bar_colors(&self) -> StatusBarColors {
        fn darken(c: [f32; 4], factor: f32) -> [f32; 4] {
            [c[0] * factor, c[1] * factor, c[2] * factor, 1.0]
        }
        let [mr, mg, mb, _] = self.ui_muted;
        StatusBarColors {
            bar_bg: self.background,
            fg_default: self.foreground,
            fg_dim: [mr, mg, mb, 1.0],
            leader_active: self.ui_accent,
            leader_resize: self.ansi[3], // yellow
            leader_inactive: self.ui_surface,
            zoom_bg: darken(self.ansi[6], 0.3), // cyan, very dark
            cwd_bg: darken(self.ansi[6], 0.15),
            cwd_fg: self.ansi[6],
            git_bg: darken(self.ansi[3], 0.15), // yellow, very dark
            git_fg: self.ansi[3],
            error_bg: darken(self.ansi[1], 0.5), // red, darkened
            bat_ok_fg: self.ansi[2],             // green
            bat_ok_bg: darken(self.ansi[2], 0.15),
            bat_low_fg: self.ansi[1], // red
            bat_low_bg: darken(self.ansi[1], 0.2),
        }
    }
}

/// Status bar colors derived from the active `ColorScheme` (AUDIT-THEME-01).
/// All fields are RGBA `[f32; 4]` in linear sRGB.
#[derive(Debug, Clone)]
pub struct StatusBarColors {
    pub bar_bg: [f32; 4],
    pub fg_default: [f32; 4],
    // Read by gpui_shell::status_bar::render (status-bar border color), which
    // only exists in lib.rs's module tree -- main.rs's separate `mod config`
    // compiles this struct too, where it's otherwise unread.
    #[allow(dead_code)]
    pub fg_dim: [f32; 4],
    pub leader_active: [f32; 4],
    pub leader_resize: [f32; 4],
    pub leader_inactive: [f32; 4],
    pub zoom_bg: [f32; 4],
    pub cwd_bg: [f32; 4],
    pub cwd_fg: [f32; 4],
    pub git_bg: [f32; 4],
    pub git_fg: [f32; 4],
    pub error_bg: [f32; 4],
    pub bat_ok_fg: [f32; 4],
    pub bat_ok_bg: [f32; 4],
    pub bat_low_fg: [f32; 4],
    pub bat_low_bg: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderConfig {
    pub key: String,
    pub mods: String,
    pub timeout_ms: u64,
}

impl Default for LeaderConfig {
    fn default() -> Self {
        Self {
            key: "f".into(),
            mods: "CTRL".into(),
            timeout_ms: 1000,
        }
    }
}

/// Which keybinding scheme is active: the default tmux-style leader-key
/// scheme, or direct macOS Cmd-combos for users unfamiliar with tmux
/// conventions. Set via `config.keybind_style` in `keybinds.lua`, which
/// owns both `config.keys` tables and switches between them on this same
/// property -- see `config/default/keybinds.lua`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeybindStyle {
    #[default]
    Tmux,
    Normal,
}

/// A single snippet entry, parsed from `config.snippets` in Lua.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnippetConfig {
    /// Display name shown in the command palette.
    pub name: String,
    /// Text written to the PTY when the snippet is expanded.
    pub body: String,
    /// Optional short keyword; typing it then pressing Tab expands the snippet directly.
    pub trigger: Option<String>,
}

/// A single key binding entry, parsed from `config.keys` in Lua.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyBind {
    /// Modifier string: "LEADER", "CMD", "CMD|SHIFT", "CTRL|SHIFT", …
    pub mods: String,
    /// The key character or name, e.g. "a", "%", '"'.
    pub key: String,
    /// Action name string, matched against `Action::from_str`.
    pub action: String,
}

/// Which backend drives the AI panel: a direct LLM provider or an ACP agent process.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LlmBackend {
    #[default]
    Provider,
    Agent,
}

/// Configuration for an ACP agent process.
/// `command` is the executable (e.g. `"claude"`, `"codex"`, absolute path).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpAgentConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Extra environment variables passed to the agent process as (KEY, VALUE) pairs.
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// Override label shown in the chat panel header. Defaults to the command basename.
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub enabled: bool,
    /// Which backend to use: `"provider"` (direct LLM) or `"agent"` (ACP process).
    #[serde(default)]
    pub backend: LlmBackend,
    /// ACP agent config — used when `backend = "agent"`.
    #[serde(default)]
    pub agent: Option<AcpAgentConfig>,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing)]
    pub api_key: Option<SecretString>,
    pub base_url: Option<String>,
    pub ui: ChatUiConfig,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: LlmBackend::Provider,
            agent: None,
            provider: "openrouter".into(),
            model: "meta-llama/llama-3.1-8b-instruct:free".into(),
            api_key: None,
            base_url: None,
            ui: ChatUiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatUiConfig {
    pub width_cols: u16,
}

impl Default for ChatUiConfig {
    fn default() -> Self {
        Self { width_cols: 55 }
    }
}

#[cfg(test)]
mod v4_tests {
    use super::*;

    #[test]
    fn blur_translucency_only_when_translucent() {
        // Opaque, no blur → surfaces stay solid.
        let mut c = ColorScheme::dracula_pro();
        let mut w = WindowConfig::default();
        c.apply_blur_translucency(&w);
        assert_eq!(c.ui_surface[3], 1.0);
        assert_eq!(c.ui_surface_hover[3], 1.0);

        // Blur enabled → surfaces softened to 0.85.
        let mut c = ColorScheme::dracula_pro();
        w.blur = WindowBlur::Dark;
        c.apply_blur_translucency(&w);
        assert_eq!(c.ui_surface[3], 0.85);
        assert_eq!(c.ui_surface_hover[3], 0.85);

        // Explicit opacity wins and is clamped to [0.5, 1.0].
        let mut c = ColorScheme::dracula_pro();
        w.blur = WindowBlur::None;
        w.opacity = 0.7;
        c.apply_blur_translucency(&w);
        assert_eq!(c.ui_surface[3], 0.7);

        let mut c = ColorScheme::dracula_pro();
        w.opacity = 0.2;
        c.apply_blur_translucency(&w);
        assert_eq!(c.ui_surface[3], 0.5);
    }

    #[test]
    fn window_background_alpha() {
        let mut w = WindowConfig::default();
        assert_eq!(w.background_alpha(), 1.0);
        assert!(!w.is_translucent());
        w.blur = WindowBlur::Dark;
        assert_eq!(w.background_alpha(), 0.82);
        assert!(w.is_translucent());
        w.opacity = 0.6;
        assert_eq!(w.background_alpha(), 0.6);
    }

    #[test]
    fn keybind_style_defaults_to_tmux() {
        assert_eq!(Config::default().keybind_style, KeybindStyle::Tmux);
    }
}
