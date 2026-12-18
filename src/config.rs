// SPDX-FileCopyrightText: 2022 The ReGreet Authors
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Configuration for the greeter

use std::collections::HashMap;
use std::path::Path;

use gettextrs::gettext;
use serde::Deserialize;
use serde::Deserializer;

use crate::constants::{POWEROFF_CMD, REBOOT_CMD, X11_CMD_PREFIX};
use crate::gui::widget::clock::ClockConfig;
use crate::tomlutils::load_toml;

#[derive(Deserialize)]
pub struct AppearanceSettings {
    #[serde(default = "default_greeting_msg")]
    pub greeting_msg: String,
    #[serde(default)]
    pub layout: Layout,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        AppearanceSettings {
            greeting_msg: default_greeting_msg(),
            layout: Layout::default(),
        }
    }
}

/// Composition of the clock, login form and bottom actions.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    #[default]
    Centered,
    LeftColumn,
}

fn yes() -> bool {
    true
}

/// Struct holding all supported GTK settings
#[derive(Default, Deserialize)]
pub struct GtkSettings {
    #[serde(default)]
    pub application_prefer_dark_theme: bool,
    #[serde(default)]
    pub cursor_theme_name: Option<String>,
    #[serde(default = "yes")]
    pub cursor_blink: bool,
    #[serde(default)]
    pub font_name: Option<String>,
    #[serde(default)]
    pub icon_theme_name: Option<String>,
    #[serde(default)]
    pub theme_name: Option<String>,
}

/// Analogue to `gtk4::ContentFit`
#[derive(Default)]
pub enum BgFit {
    Fill,
    #[default]
    Contain,
    Cover,
    ScaleDown,
}

impl<'de> Deserialize<'de> for BgFit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        match s.to_lowercase().as_str() {
            "fill" => Ok(BgFit::Fill),
            "contain" => Ok(BgFit::Contain),
            "cover" => Ok(BgFit::Cover),
            "scaledown" | "scale-down" => Ok(BgFit::ScaleDown),
            _ => Err(serde::de::Error::custom(format!(
                "Invalid background fit: {s}"
            ))),
        }
    }
}

/// Struct for info about the background image/video
#[derive(Default, Deserialize)]
struct Background {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    fit: BgFit,
}

/// Struct for various system commands
#[derive(Deserialize)]
pub struct SystemCommands {
    #[serde(default = "default_reboot_command")]
    pub reboot: Vec<String>,
    #[serde(default = "default_poweroff_command")]
    pub poweroff: Vec<String>,
    #[serde(default = "default_x11_command_prefix")]
    pub x11_prefix: Vec<String>,
}

impl Default for SystemCommands {
    fn default() -> Self {
        SystemCommands {
            reboot: default_reboot_command(),
            poweroff: default_poweroff_command(),
            x11_prefix: default_x11_command_prefix(),
        }
    }
}

fn default_reboot_command() -> Vec<String> {
    shlex::split(REBOOT_CMD).expect("Unable to lex reboot command")
}

fn default_poweroff_command() -> Vec<String> {
    shlex::split(POWEROFF_CMD).expect("Unable to lex poweroff command")
}

fn default_x11_command_prefix() -> Vec<String> {
    shlex::split(X11_CMD_PREFIX).expect("Unable to lex X11 command prefix")
}

fn default_greeting_msg() -> String {
    gettext("Welcome back!").to_string()
}

/// The configuration struct
#[derive(Default, Deserialize)]
pub struct Config {
    #[serde(default)]
    skip_selection: bool,

    #[serde(default)]
    appearance: AppearanceSettings,

    #[serde(default)]
    env: HashMap<String, String>,

    #[serde(default)]
    background: Background,

    #[serde(default, rename = "GTK")]
    gtk: Option<GtkSettings>,

    #[serde(default)]
    commands: SystemCommands,

    #[serde(default)]
    pub(crate) widget: WidgetConfig,
}

#[derive(Deserialize, Default)]
pub struct WidgetConfig {
    #[serde(default)]
    pub(crate) clock: ClockConfig,
}

impl Config {
    pub fn new(path: &Path) -> Self {
        load_toml(path)
    }

    pub fn get_env(&self) -> &HashMap<String, String> {
        &self.env
    }

    pub fn get_background(&self) -> Option<&str> {
        self.background.path.as_deref()
    }

    pub fn get_background_fit(&self) -> &BgFit {
        &self.background.fit
    }

    pub fn get_gtk_settings(&self) -> &Option<GtkSettings> {
        &self.gtk
    }

    pub fn get_sys_commands(&self) -> &SystemCommands {
        &self.commands
    }

    pub fn get_default_message(&self) -> &str {
        &self.appearance.greeting_msg
    }

    pub fn layout(&self) -> Layout {
        self.appearance.layout
    }

    pub fn skip_selection(&self) -> bool {
        self.skip_selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_defaults_to_centered() {
        assert_eq!(Config::default().layout(), Layout::Centered);
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.layout(), Layout::Centered);
        let config: Config = toml::from_str("[appearance]\ngreeting_msg = 'Hello'").unwrap();
        assert_eq!(config.layout(), Layout::Centered);
    }

    #[test]
    fn layout_can_be_selected_explicitly() {
        let config: Config = toml::from_str("[appearance]\nlayout = 'centered'").unwrap();
        assert_eq!(config.layout(), Layout::Centered);
        let config: Config = toml::from_str("[appearance]\nlayout = 'left-column'").unwrap();
        assert_eq!(config.layout(), Layout::LeftColumn);
    }

    #[test]
    fn invalid_layout_is_reported() {
        assert!(toml::from_str::<Config>("[appearance]\nlayout = 'unknown'").is_err());
    }
}
