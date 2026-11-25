use crate::config::Config;
use rust_i18n::t;

/// A single command palette action.
#[derive(Debug, Clone)]
pub struct PaletteAction {
    /// Display name shown in the palette.
    pub name: String,
    /// Internal action tag for dispatch.
    pub action: Action,
    /// Formatted keybind hint shown right-aligned (e.g. "^F c", "Cmd+Q").
    pub keybind: Option<String>,
}

/// All palette/keybind actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    // Placeholder — palette item that does nothing when selected.
    Noop,
    // Config
    OpenConfigFile,
    OpenConfigFolder,
    ReloadConfig,
    // Tabs
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    SwitchToTab(usize),
    RenameTab,
    // Workspaces
    NewWorkspace,
    CloseWorkspace,
    RenameWorkspace,
    NextWorkspace,
    PrevWorkspace,
    SaveWorkspace,
    OpenSavedWorkspaces,
    RestoreWorkspace(String),
    // Panes
    SplitHorizontal,
    SplitVertical,
    ClosePane,
    ZoomPane,
    FocusPane(crate::ui::panes::FocusDir),
    // Overlays
    CommandPalette,
    // Window
    ToggleFullscreen,
    Quit,
    ToggleStatusBar,
    // UI language (English <-> Japanese)
    ToggleLanguage,
    // Remote access from a phone
    ToggleRemote,
    PairRemote,
    // AI
    ToggleAiPanel,
    FocusAiPanel,
    EnableAiFeatures,
    DisableAiFeatures,
    ExplainLastOutput,
    FixLastError,
    UndoLastWrite,
    ClearAiContext,
    TrustLocalMcp,
    GitCheckout(String),
    /// Open the palette in branch-picker mode (populated async).
    OpenBranchPicker,
    ExpandSnippet(String),
    // Themes
    OpenThemePicker,
    SwitchTheme(String),
}

impl std::str::FromStr for Action {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        match s {
            "OpenConfigFile" => Ok(Action::OpenConfigFile),
            "ReloadConfig" => Ok(Action::ReloadConfig),
            "NewTab" => Ok(Action::NewTab),
            "CloseTab" => Ok(Action::CloseTab),
            "NextTab" => Ok(Action::NextTab),
            "PrevTab" => Ok(Action::PrevTab),
            "NewWorkspace" => Ok(Action::NewWorkspace),
            "CloseWorkspace" => Ok(Action::CloseWorkspace),
            "RenameWorkspace" => Ok(Action::RenameWorkspace),
            "NextWorkspace" => Ok(Action::NextWorkspace),
            "PrevWorkspace" => Ok(Action::PrevWorkspace),
            s if s.starts_with("Tab") => s[3..]
                .parse::<usize>()
                .map(Action::SwitchToTab)
                .map_err(|_| ()),
            "SplitHorizontal" => Ok(Action::SplitHorizontal),
            "SplitVertical" => Ok(Action::SplitVertical),
            "ClosePane" => Ok(Action::ClosePane),
            "ZoomPane" => Ok(Action::ZoomPane),
            "FocusPaneLeft" => Ok(Action::FocusPane(crate::ui::panes::FocusDir::Left)),
            "FocusPaneRight" => Ok(Action::FocusPane(crate::ui::panes::FocusDir::Right)),
            "FocusPaneUp" => Ok(Action::FocusPane(crate::ui::panes::FocusDir::Up)),
            "FocusPaneDown" => Ok(Action::FocusPane(crate::ui::panes::FocusDir::Down)),
            "CommandPalette" => Ok(Action::CommandPalette),
            "ToggleFullscreen" => Ok(Action::ToggleFullscreen),
            "Quit" => Ok(Action::Quit),
            "ToggleAiPanel" => Ok(Action::ToggleAiPanel),
            "ToggleAiMode" => Ok(Action::ToggleAiPanel), // alias
            "FocusAiPanel" => Ok(Action::FocusAiPanel),
            "EnableAiFeatures" => Ok(Action::EnableAiFeatures),
            "DisableAiFeatures" => Ok(Action::DisableAiFeatures),
            "ExplainLastOutput" => Ok(Action::ExplainLastOutput),
            "FixLastError" => Ok(Action::FixLastError),
            "UndoLastWrite" => Ok(Action::UndoLastWrite),
            "ClearAiContext" => Ok(Action::ClearAiContext),
            "ToggleStatusBar" => Ok(Action::ToggleStatusBar),
            "ToggleRemote" => Ok(Action::ToggleRemote),
            "PairRemote" => Ok(Action::PairRemote),
            "RenameTab" => Ok(Action::RenameTab),
            "SaveWorkspace" => Ok(Action::SaveWorkspace),
            "OpenSavedWorkspaces" => Ok(Action::OpenSavedWorkspaces),
            _ => Err(()),
        }
    }
}

/// Alphabetical, except the language toggle, which always stays first.
pub fn sort_actions(actions: &mut [PaletteAction]) {
    actions.sort_by_cached_key(|a| (!matches!(a.action, Action::ToggleLanguage), a.name.clone()));
}

/// Build the built-in action list with keybinds resolved from `config`.
pub fn built_in_actions(config: &Config) -> Vec<PaletteAction> {
    // Build a lookup: Action string → formatted keybind label.
    let leader_view = crate::config::keybind_view::leader_bindings_view(config);
    let leader_label = format!("^{}", leader_view.leader_key.to_uppercase());
    let mut keybind_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for kb in &leader_view.bindings {
        keybind_map.insert(kb.action.clone(), format!("{} {}", leader_label, kb.key));
    }

    let kb = |action: &str| -> Option<String> { keybind_map.get(action).cloned() };

    let mut actions = vec![
        PaletteAction {
            name: t!("palette.language").to_string(),
            action: Action::ToggleLanguage,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.open_config").to_string(),
            action: Action::OpenConfigFile,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.open_config_folder").to_string(),
            action: Action::OpenConfigFolder,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.reload_config").to_string(),
            action: Action::ReloadConfig,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.new_tab").to_string(),
            action: Action::NewTab,
            keybind: kb("NewTab"),
        },
        PaletteAction {
            name: t!("palette.close_tab").to_string(),
            action: Action::CloseTab,
            keybind: kb("CloseTab"),
        },
        PaletteAction {
            name: t!("palette.next_tab").to_string(),
            action: Action::NextTab,
            keybind: kb("NextTab"),
        },
        PaletteAction {
            name: t!("palette.prev_tab").to_string(),
            action: Action::PrevTab,
            keybind: kb("PrevTab"),
        },
        PaletteAction {
            name: t!("palette.split_h").to_string(),
            action: Action::SplitHorizontal,
            keybind: kb("SplitHorizontal"),
        },
        PaletteAction {
            name: t!("palette.split_v").to_string(),
            action: Action::SplitVertical,
            keybind: kb("SplitVertical"),
        },
        PaletteAction {
            name: t!("palette.close_pane").to_string(),
            action: Action::ClosePane,
            keybind: kb("ClosePane"),
        },
        PaletteAction {
            name: t!("palette.zoom_pane").to_string(),
            action: Action::ZoomPane,
            keybind: Some(format!("{leader_label} z")),
        },
        PaletteAction {
            name: t!("palette.focus_left").to_string(),
            action: Action::FocusPane(crate::ui::panes::FocusDir::Left),
            keybind: kb("FocusPaneLeft"),
        },
        PaletteAction {
            name: t!("palette.focus_right").to_string(),
            action: Action::FocusPane(crate::ui::panes::FocusDir::Right),
            keybind: kb("FocusPaneRight"),
        },
        PaletteAction {
            name: t!("palette.focus_up").to_string(),
            action: Action::FocusPane(crate::ui::panes::FocusDir::Up),
            keybind: kb("FocusPaneUp"),
        },
        PaletteAction {
            name: t!("palette.focus_down").to_string(),
            action: Action::FocusPane(crate::ui::panes::FocusDir::Down),
            keybind: kb("FocusPaneDown"),
        },
        PaletteAction {
            name: t!("palette.command_palette").to_string(),
            action: Action::CommandPalette,
            keybind: kb("CommandPalette"),
        },
        PaletteAction {
            name: t!("palette.toggle_fullscreen").to_string(),
            action: Action::ToggleFullscreen,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.quit").to_string(),
            action: Action::Quit,
            keybind: Some("Cmd+Q".into()),
        },
        PaletteAction {
            name: t!("palette.toggle_ai").to_string(),
            action: Action::ToggleAiPanel,
            keybind: kb("ToggleAiPanel"),
        },
        PaletteAction {
            name: t!("palette.enable_ai").to_string(),
            action: Action::EnableAiFeatures,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.disable_ai").to_string(),
            action: Action::DisableAiFeatures,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.explain").to_string(),
            action: Action::ExplainLastOutput,
            keybind: kb("ExplainLastOutput"),
        },
        PaletteAction {
            name: t!("palette.fix_error").to_string(),
            action: Action::FixLastError,
            keybind: kb("FixLastError"),
        },
        PaletteAction {
            name: t!("palette.undo_write").to_string(),
            action: Action::UndoLastWrite,
            keybind: kb("UndoLastWrite"),
        },
        PaletteAction {
            name: t!("palette.clear_ai_context").to_string(),
            action: Action::ClearAiContext,
            keybind: None,
        },
        PaletteAction {
            name: "Trust local MCP config".to_string(),
            action: Action::TrustLocalMcp,
            keybind: None,
        },
        PaletteAction {
            name: "Remote: Start / Stop phone access".to_string(),
            action: Action::ToggleRemote,
            keybind: None,
        },
        PaletteAction {
            name: "Remote: Pair a phone (show QR)".to_string(),
            action: Action::PairRemote,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.toggle_status").to_string(),
            action: Action::ToggleStatusBar,
            keybind: None,
        },
        PaletteAction {
            name: t!("palette.rename_tab").to_string(),
            action: Action::RenameTab,
            keybind: kb("RenameTab"),
        },
        PaletteAction {
            name: "New Workspace".to_string(),
            action: Action::NewWorkspace,
            keybind: Some(format!("{leader_label} W n")),
        },
        PaletteAction {
            name: "Close Workspace".to_string(),
            action: Action::CloseWorkspace,
            keybind: Some(format!("{leader_label} W &")),
        },
        PaletteAction {
            name: "Rename Workspace".to_string(),
            action: Action::RenameWorkspace,
            keybind: Some(format!("{leader_label} W ,")),
        },
        PaletteAction {
            name: "Next Workspace".to_string(),
            action: Action::NextWorkspace,
            keybind: Some(format!("{leader_label} W j")),
        },
        PaletteAction {
            name: "Previous Workspace".to_string(),
            action: Action::PrevWorkspace,
            keybind: Some(format!("{leader_label} W k")),
        },
        PaletteAction {
            name: t!("palette.switch_theme").to_string(),
            action: Action::OpenThemePicker,
            keybind: None,
        },
        PaletteAction {
            name: "Save Workspace".to_string(),
            action: Action::SaveWorkspace,
            keybind: Some(format!("{leader_label} W s")),
        },
        PaletteAction {
            name: "Saved Workspaces...".to_string(),
            action: Action::OpenSavedWorkspaces,
            keybind: Some(format!("{leader_label} W L")),
        },
        PaletteAction {
            name: "Git: Switch Branch".to_string(),
            action: Action::OpenBranchPicker,
            keybind: None,
        },
    ];
    sort_actions(&mut actions);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression check for AUDIT-BUG-09: every palette hint must reflect a
    /// non-default leader key, not the literal `^F` the default happens to
    /// produce.
    #[test]
    fn language_toggle_is_the_first_item() {
        let actions = built_in_actions(&Config::default());
        assert!(matches!(actions[0].action, Action::ToggleLanguage));
    }

    #[test]
    fn keybind_hints_follow_a_non_default_leader_key() {
        let mut config = Config::default();
        config.leader.key = "g".into();

        let actions = built_in_actions(&config);
        for action in &actions {
            if let Some(hint) = &action.keybind {
                assert!(
                    !hint.contains("^F"),
                    "hint {:?} for {:?} still hardcodes the default leader key",
                    hint,
                    action.action
                );
            }
        }
    }
}
