//! Loading, checking and saving `config.toml`.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use chrono::format::{Item, StrftimeItems};
use ratatui::style::Color;
use serde::Deserialize;

/// Set this environment variable to use a config file somewhere else.
pub const PATH_ENV: &str = "TUI_CLOCK_CONFIG";

/// Written to disk the first time the clock runs, so there is a file to edit.
/// Keep it in step with `Config::default()` (a test checks this).
const DEFAULT_FILE: &str = r###"# tui-clock settings. Edit this file, then restart the clock.
# Keys that change a setting while the clock runs (c, s, 2, d) save it here when you quit.

# Digit colour: a name (cyan, green, yellow, magenta, red, blue, white, gray,
# lightcyan, ...), a hex code like "#ff8800", or a 0-255 palette index like "208".
color = "cyan"

# true = 12-hour time with AM/PM, false = 24-hour time.
twelve_hour = false

# Show seconds in the big digits.
show_seconds = true

# Show the date under the time.
show_date = true

# How the date is written, using chrono's strftime codes:
# https://docs.rs/chrono/latest/chrono/format/strftime/index.html
date_format = "%A, %d %B %Y"

# The character(s) each filled pixel of a digit is drawn with.
# Two-wide pixels such as "██" look square in most terminals; try "▓▓", "##" or "()".
pixel = "██"

# Show the key help line at the bottom of the screen.
show_help = true

# ---- Corner clock (`tui-clock shell`) ----

# Which top corner the clock sits in: "top-right" or "top-left".
corner = "top-right"

# false = a one-line clock, true = the big digits.
corner_big = false

# Show the date next to the time in the corner, e.g. " Sun 29 Nov  14:05:32 ".
corner_show_date = true

# How the corner date is written (same codes as date_format). Keep it short:
# the corner clock covers whatever the shell shows under it.
corner_date_format = "%a %d %b"

# The shell to run, with any arguments, e.g. ["zsh"] or ["pwsh", "-NoLogo"].
# Empty = your usual shell: $SHELL on macOS and Linux, PowerShell on Windows.
shell = []
"###;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub color: String,
    pub twelve_hour: bool,
    pub show_seconds: bool,
    pub show_date: bool,
    pub date_format: String,
    pub pixel: String,
    pub show_help: bool,
    pub corner: Corner,
    pub corner_big: bool,
    pub corner_show_date: bool,
    pub corner_date_format: String,
    pub shell: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            color: "cyan".into(),
            twelve_hour: false,
            show_seconds: true,
            show_date: true,
            date_format: "%A, %d %B %Y".into(),
            pixel: "██".into(),
            show_help: true,
            corner: Corner::TopRight,
            corner_big: false,
            corner_show_date: true,
            corner_date_format: "%a %d %b".into(),
            shell: Vec::new(),
        }
    }
}

impl Config {
    /// The digit colour. Only call this on a config that passed `check`.
    pub fn color(&self) -> Color {
        self.color.parse().unwrap_or(Color::Reset)
    }

    /// Catches settings that would otherwise break drawing later.
    fn check(&self) -> Result<(), String> {
        if self.color.parse::<Color>().is_err() {
            return Err(format!("color = {:?} is not a colour I know", self.color));
        }
        for (name, format) in [
            ("date_format", &self.date_format),
            ("corner_date_format", &self.corner_date_format),
        ] {
            if StrftimeItems::new(format).any(|item| item == Item::Error) {
                return Err(format!("{name} = {format:?} has an invalid % code"));
            }
        }
        if self.pixel.is_empty() {
            return Err("pixel must not be empty".into());
        }
        Ok(())
    }
}

pub fn default_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(PATH_ENV) {
        return Some(PathBuf::from(path));
    }
    standard_dir().map(|dir| dir.join("config.toml"))
}

/// tui-clock's own settings folder, ignoring `TUI_CLOCK_CONFIG`.
pub fn standard_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("tui-clock"))
}

/// Reads the config at `path`, creating it with the defaults if it doesn't exist.
pub fn load(path: &Path) -> Result<Config, Box<dyn Error>> {
    if !path.exists() {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, DEFAULT_FILE)?;
    }
    let text = fs::read_to_string(path)?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn parse(text: &str) -> Result<Config, String> {
    let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
    config.check()?;
    Ok(config)
}

/// Writes the settings the keys can change back to `path`. Edits the existing
/// file in place, so the user's comments and layout survive.
pub fn save(path: &Path, config: &Config) -> Result<(), Box<dyn Error>> {
    let text = fs::read_to_string(path).unwrap_or_else(|_| DEFAULT_FILE.to_string());
    let mut doc: toml_edit::DocumentMut = text.parse()?;
    doc["color"] = toml_edit::value(config.color.as_str());
    doc["twelve_hour"] = toml_edit::value(config.twelve_hour);
    doc["show_seconds"] = toml_edit::value(config.show_seconds);
    doc["show_date"] = toml_edit::value(config.show_date);
    fs::write(path, doc.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_default_config() {
        assert_eq!(parse(DEFAULT_FILE).unwrap(), Config::default());
    }

    #[test]
    fn missing_settings_use_defaults() {
        let config = parse("color = \"#ff8800\"").unwrap();
        assert_eq!(config.color(), Color::Rgb(0xff, 0x88, 0x00));
        assert!(config.show_seconds);
    }

    #[test]
    fn rejects_bad_settings() {
        assert!(parse("color = \"blurple\"").is_err());
        assert!(parse("date_format = \"%Q\"").is_err());
        assert!(parse("pixel = \"\"").is_err());
        assert!(parse("colour = \"red\"").is_err()); // typo in a key name
        assert!(parse("corner = \"bottom-right\"").is_err());
        assert!(parse("corner_date_format = \"%Q\"").is_err());
    }

    #[test]
    fn reads_corner_settings() {
        let config = parse("corner = \"top-left\"\nshell = [\"zsh\", \"-l\"]").unwrap();
        assert_eq!(config.corner, Corner::TopLeft);
        assert_eq!(config.shell, ["zsh", "-l"]);
    }

    #[test]
    fn save_keeps_comments_and_other_settings() {
        let dir = std::env::temp_dir().join(format!("tui-clock-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut config = load(&path).unwrap();
        config.color = "green".into();
        config.twelve_hour = true;
        save(&path, &config).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# Digit colour"));
        assert_eq!(load(&path).unwrap(), config);
        fs::remove_dir_all(dir).unwrap();
    }
}
