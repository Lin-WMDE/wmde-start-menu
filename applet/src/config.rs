// SPDX-License-Identifier: GPL-3.0-only

use crate::fl;
use cosmic::{
    cosmic_config::{self, cosmic_config_derive::CosmicConfigEntry, Config, CosmicConfigEntry},
    Application,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, CosmicConfigEntry, Eq, PartialEq)]
#[version = 1]
#[id = "fun.wmde.start-menu"]
pub struct AppletConfig {
    pub app_menu_position: HorizontalPosition,
    pub applet_button_style: AppletButtonStyle,
    pub user_widget: UserWidgetStyle,
    pub button_label: String,
    pub button_icon: String,
    pub recent_applications: Vec<RecentApplication>,
}

impl Default for AppletConfig {
    fn default() -> Self {
        AppletConfig {
            app_menu_position: HorizontalPosition::default(),
            applet_button_style: AppletButtonStyle::default(),
            user_widget: UserWidgetStyle::default(),
            button_label: fl!("menu-label").to_owned(),
            button_icon: format!("/usr/share/{}/default.svg", applet_buttons_rel_dir()),
            recent_applications: vec![],
        }
    }
}

/// XDG data-dir relative directory holding the start-button icon set.
/// Single source of truth for the applet default, the settings picker and packaging.
pub fn applet_buttons_rel_dir() -> String {
    format!("wmde/{}/applet-buttons", crate::applet::Applet::APP_ID)
}

impl AppletConfig {
    pub fn config_handler() -> Option<Config> {
        Config::new(crate::applet::Applet::APP_ID, 1).ok()
    }

    pub fn config() -> AppletConfig {
        match Self::config_handler() {
            Some(config_handler) => AppletConfig::get_entry(&config_handler)
                .unwrap_or_else(|(_errs, config)| config),
            None => AppletConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]

pub enum AppletButtonStyle {
    IconOnly,
    LabelOnly,
    IconAndLabel,
    Auto,
}

impl Default for AppletButtonStyle {
    fn default() -> Self {
        // WMDE: always show the start icon. Upstream's `Auto` swaps the icon for the text
        // label on an XS/S panel - and WMDE ships a small panel by default, so the start
        // button would read "Menu". Windows keeps its start icon at every taskbar size.
        AppletButtonStyle::IconOnly
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]

pub enum UserWidgetStyle {
    UsernamePrefered,
    RealNamePrefered,
    None,
}

impl Default for UserWidgetStyle {
    fn default() -> Self {
        UserWidgetStyle::UsernamePrefered
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]

pub enum HorizontalPosition {
    Left,
    Right,
}

impl Default for HorizontalPosition {
    // WMDE: categories pane on the LEFT by default. The position is that of the app list: in
    // applet_menu.rs the `Right` arm renders `row![categories_pane, spacer, app_list]`. The
    // settings page names the side of the categories, see res/applet-settings.
    fn default() -> Self {
        HorizontalPosition::Right
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecentApplication {
    pub app_id: String,
    pub launch_count: u32,
}

#[cfg(test)]
mod tests {
    use super::{AppletButtonStyle, HorizontalPosition, UserWidgetStyle};

    const SCHEMA: &str = include_str!("../../res/applet-settings/fun.wmde.start-menu.ron");

    fn schema_default(key: &str) -> &str {
        let setting = SCHEMA.split_once(&format!("key: \"{key}\"")).unwrap().1;
        let default = setting.split_once("default: \"").unwrap().1;
        default.split_once('"').unwrap().0
    }

    /// Settings shows the default of the schema until the user picks a value, the applet runs
    /// on the default of the code.
    #[test]
    fn schema_and_code_agree_on_the_defaults() {
        let code = [
            (
                "applet_button_style",
                format!("{:?}", AppletButtonStyle::default()),
            ),
            (
                "app_menu_position",
                format!("{:?}", HorizontalPosition::default()),
            ),
            ("user_widget", format!("{:?}", UserWidgetStyle::default())),
        ];
        for (key, default) in code {
            assert_eq!(schema_default(key), default, "{key}");
        }
    }
}
