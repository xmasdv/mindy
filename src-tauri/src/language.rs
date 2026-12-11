//! Persisted language preference and live, synchronized locale.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use crate::error::{AppError, AppResult};

const FILE_NAME: &str = "language.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "es-419")]
    Es419,
}

impl Locale {
    pub fn as_str(self) -> &'static str {
        match self { Self::En => "en", Self::Es419 => "es-419" }
    }

    pub fn export_filter(self) -> &'static str {
        match self { Self::En => "Email message", Self::Es419 => "Mensaje de correo" }
    }
}

#[derive(Serialize, Deserialize)]
struct Settings { locale: Locale }

pub struct Language {
    path: PathBuf,
    locale: Mutex<Locale>,
}

impl Language {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let locale = match std::fs::read(&path) {
            Ok(raw) => serde_json::from_slice::<Settings>(&raw).map(|s| s.locale).unwrap_or(Locale::Es419),
            Err(_) => Locale::Es419,
        };
        Self { path, locale: Mutex::new(locale) }
    }

    pub fn read(&self) -> Locale { *crate::state::lock(&self.locale) }

    pub fn set(&self, value: &str) -> AppResult<()> {
        let locale = match value {
            "en" => Locale::En,
            "es-419" => Locale::Es419,
            _ => return Err(AppError::Invalid("Unsupported language".into())),
        };
        let mut current = crate::state::lock(&self.locale);
        let json = serde_json::to_vec_pretty(&Settings { locale })
            .map_err(|e| AppError::Storage(e.to_string()))?;
        crate::store::write_atomic(&self.path, &json)?;
        *current = locale;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("mindy-language-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn preference_defaults_validates_and_persists_only_locale() {
        let dir = TempDir::new();
        let language = Language::new(&dir.0);
        assert_eq!(language.read(), Locale::Es419);
        for (value, expected) in [("en", Locale::En), ("es-419", Locale::Es419)] {
            language.set(value).unwrap();
            assert_eq!(language.read(), expected);
            assert_eq!(Language::new(&dir.0).read(), expected);
            let raw = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&raw).unwrap(), serde_json::json!({"locale": value}));
            assert!(language.set("es").is_err());
            assert_eq!(language.read(), expected);
            assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), raw);
        }
    }

    #[test]
    fn failed_save_does_not_change_live_preference() {
        let dir = TempDir::new();
        std::fs::create_dir(dir.0.join(FILE_NAME)).unwrap();
        let language = Language::new(&dir.0);
        assert!(language.set("en").is_err());
        assert_eq!(language.read(), Locale::Es419);
    }

    #[test]
    fn export_filter_is_localized() {
        assert_eq!(Locale::En.export_filter(), "Email message");
        assert_eq!(Locale::Es419.export_filter(), "Mensaje de correo");
    }
}
