use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::{Language, tr};
use crate::network::normalize_guid;

/// User-selected roles for the three adapters managed by NetSwitch.
///
/// All values are adapter GUIDs (without braces, uppercase). `None` means the
/// role has not been configured yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub vpn_guid: Option<String>,
    pub home_guid: Option<String>,
    pub target_guid: Option<String>,
    pub language: Language,
}

impl Config {
    /// `%APPDATA%\NetSwitch\config.json`.
    pub fn path() -> Result<PathBuf, String> {
        let app_data = std::env::var_os("APPDATA").ok_or_else(|| {
            "Could not read the APPDATA environment variable / \
             Не удалось определить переменную окружения APPDATA"
                .to_owned()
        })?;

        Ok(PathBuf::from(app_data)
            .join("NetSwitch")
            .join("config.json"))
    }

    /// Loads the configuration. A missing file is not an error and produces an
    /// empty configuration.
    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;

        if !path.exists() {
            return Ok(Self::default());
        }

        let contents = std::fs::read_to_string(&path).map_err(|error| {
            format!(
                "{} {}: {error}",
                tr(
                    Language::default(),
                    "Failed to read",
                    "Не удалось прочитать"
                ),
                path.display()
            )
        })?;

        // Некоторые редакторы сохраняют JSON с BOM, который serde_json не
        // принимает.
        let contents = contents.strip_prefix('\u{feff}').unwrap_or(&contents);

        let mut config: Self = serde_json::from_str(contents).map_err(|error| {
            format!(
                "{} {}: {error}",
                tr(
                    Language::default(),
                    "Invalid file",
                    "Некорректный файл"
                ),
                path.display()
            )
        })?;

        config.sanitize();

        Ok(config)
    }

    /// Saves the configuration, creating `%APPDATA%\NetSwitch` if needed.
    pub fn save(&self) -> Result<(), String> {
        let lang = self.language;
        let path = Self::path()?;
        let parent = path.parent().ok_or_else(|| {
            format!(
                "{} {}",
                tr(lang, "Invalid configuration path:", "Некорректный путь конфигурации:"),
                path.display()
            )
        })?;

        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "{} {}: {error}",
                tr(lang, "Failed to create", "Не удалось создать"),
                parent.display()
            )
        })?;

        let mut config = self.clone();
        config.sanitize();

        let contents = serde_json::to_string_pretty(&config).map_err(|error| {
            tr(
                lang,
                "Failed to serialize the configuration",
                "Не удалось сериализовать конфигурацию",
            )
            .to_owned()
                + &format!(": {error}")
        })?;

        std::fs::write(&path, contents).map_err(|error| {
            format!(
                "{} {}: {error}",
                tr(lang, "Failed to write", "Не удалось записать"),
                path.display()
            )
        })?;

        Ok(())
    }

    /// Brings GUIDs to the same representation that `list_adapters()` returns
    /// and treats empty values as "not configured".
    fn sanitize(&mut self) {
        for guid in [
            &mut self.vpn_guid,
            &mut self.home_guid,
            &mut self.target_guid,
        ] {
            *guid = guid
                .as_deref()
                .map(normalize_guid)
                .filter(|value| !value.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn sanitizes_guids() {
        let mut config = Config {
            vpn_guid: Some("{abc}".to_owned()),
            home_guid: Some(String::new()),
            target_guid: None,
            ..Config::default()
        };

        config.sanitize();

        assert_eq!(config.vpn_guid.as_deref(), Some("ABC"));
        assert_eq!(config.home_guid, None);
        assert_eq!(config.target_guid, None);
    }
}
