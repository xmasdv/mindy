//! Versioned JSON settings files for the 2.0 stores.
//!
//! Each file holds a top-level `version` next to the store's own fields. A
//! missing file reads as the default value. A file that cannot be parsed is
//! moved aside under a new name and reported, so the next write cannot replace
//! it. A file written by a newer Mindy is refused and left exactly as it is.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::store::write_atomic;

/// The version of a file that has no `version` field.
fn first_version() -> u32 {
    1
}

/// Reads only the version, so a newer file is recognised before its fields are parsed.
#[derive(Deserialize)]
struct Header {
    #[serde(default = "first_version")]
    version: u32,
}

/// The stored document: the version, then the store's own fields.
#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    #[serde(default = "first_version")]
    version: u32,
    #[serde(flatten)]
    data: T,
}

/// One settings file of type `T`. `T` is the store's own struct; its default is
/// the value of a missing file.
pub struct JsonStore<T> {
    path: PathBuf,
    /// The newest layout this build reads and writes (starts at 1).
    version: u32,
    /// Serializes read-modify-write cycles on the file.
    lock: Mutex<()>,
    _data: PhantomData<fn() -> T>,
}

impl<T> JsonStore<T>
where
    T: Default + Serialize + DeserializeOwned,
{
    pub fn new(dir: &Path, file: &str, version: u32) -> Self {
        Self {
            path: dir.join(file),
            version,
            lock: Mutex::new(()),
            _data: PhantomData,
        }
    }

    /// The saved value; a missing file is the default.
    pub fn read(&self) -> AppResult<T> {
        let _guard = crate::state::lock(&self.lock);
        self.load()
    }

    /// Changes the saved value under the lock and writes the file atomically.
    /// When `f` fails nothing is written.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> AppResult<R>) -> AppResult<R> {
        let _guard = crate::state::lock(&self.lock);
        let mut data = self.load()?;
        let out = f(&mut data)?;
        let json = serde_json::to_vec_pretty(&Envelope {
            version: self.version,
            data: &data,
        })
        .map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)?;
        Ok(out)
    }

    fn load(&self) -> AppResult<T> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
            Err(e) => return Err(self.unreadable(&e.to_string())),
        };
        let header = match serde_json::from_slice::<Header>(&raw) {
            Ok(header) if header.version >= 1 => header,
            _ => return Err(self.set_aside()),
        };
        if header.version > self.version {
            return Err(self.unreadable("it was saved by a newer version of Mindy"));
        }
        match serde_json::from_slice::<Envelope<T>>(&raw) {
            Ok(envelope) => Ok(envelope.data),
            Err(_) => Err(self.set_aside()),
        }
    }

    /// Renames a damaged file next to itself with a timestamp, so it is kept for
    /// inspection and the next write starts from the default value.
    fn set_aside(&self) -> AppError {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        name.push(format!(".corrupt-{stamp}"));
        let aside = self.path.with_file_name(name);
        match std::fs::rename(&self.path, &aside) {
            Ok(()) => self.unreadable(&format!(
                "it could not be parsed; the damaged copy was kept as {}",
                aside.display()
            )),
            Err(e) => self.unreadable(&format!(
                "it could not be parsed and could not be moved aside ({e})"
            )),
        }
    }

    fn unreadable(&self, detail: &str) -> AppError {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        AppError::Storage(format!("{name} is unreadable: {detail}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Sample {
        #[serde(default)]
        names: Vec<String>,
    }

    fn store(dir: &TempDir) -> JsonStore<Sample> {
        JsonStore::new(&dir.0, "sample.json", 1)
    }

    fn entries(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn missing_file_reads_as_the_default_and_is_not_created() {
        let dir = TempDir::new();
        assert_eq!(store(&dir).read().unwrap(), Sample::default());
        assert!(entries(&dir).is_empty());
    }

    #[test]
    fn update_writes_the_version_and_leaves_no_temporary_file() {
        let dir = TempDir::new();
        let store = store(&dir);
        store
            .update(|data| {
                data.names.push("first".into());
                Ok(())
            })
            .unwrap();
        let raw = std::fs::read_to_string(dir.0.join("sample.json")).unwrap();
        assert!(raw.contains("\"version\": 1"));
        assert!(raw.contains("\"names\""));
        assert_eq!(entries(&dir), vec!["sample.json".to_string()]);
        assert_eq!(store.read().unwrap().names, vec!["first".to_string()]);
    }

    #[test]
    fn failing_update_writes_nothing() {
        let dir = TempDir::new();
        let store = store(&dir);
        store
            .update(|data| {
                data.names.push("kept".into());
                Ok(())
            })
            .unwrap();
        let before = std::fs::read(dir.0.join("sample.json")).unwrap();
        let result: AppResult<()> = store.update(|data| {
            data.names.push("rejected".into());
            Err(AppError::Storage("refused".into()))
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(dir.0.join("sample.json")).unwrap(), before);
        assert_eq!(store.read().unwrap().names, vec!["kept".to_string()]);
    }

    #[test]
    fn a_file_without_a_version_reads_as_the_first_version() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("sample.json"), r#"{"names":["old"]}"#).unwrap();
        assert_eq!(store(&dir).read().unwrap().names, vec!["old".to_string()]);
    }

    #[test]
    fn corrupt_file_is_moved_aside_and_never_overwritten() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("sample.json"), b"{not json").unwrap();
        let store = store(&dir);
        let err = store.read().unwrap_err();
        assert!(err.to_string().contains("sample.json is unreadable"));
        assert!(!dir.0.join("sample.json").exists());
        let kept: Vec<String> = entries(&dir);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with("sample.json.corrupt-"));
        assert_eq!(std::fs::read(dir.0.join(&kept[0])).unwrap(), b"{not json");
        // A later write starts from the default and does not touch the kept copy.
        store
            .update(|data| {
                data.names.push("new".into());
                Ok(())
            })
            .unwrap();
        assert_eq!(std::fs::read(dir.0.join(&kept[0])).unwrap(), b"{not json");
    }

    #[test]
    fn newer_version_is_refused_and_left_exactly_as_it_was() {
        let dir = TempDir::new();
        let raw = r#"{"version":2,"names":["future"],"extra":true}"#;
        std::fs::write(dir.0.join("sample.json"), raw).unwrap();
        let store = store(&dir);
        let err = store.read().unwrap_err();
        assert!(err.to_string().contains("newer version of Mindy"));
        assert!(
            store
                .update(|data| {
                    data.names.clear();
                    Ok(())
                })
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(dir.0.join("sample.json")).unwrap(),
            raw
        );
        assert_eq!(entries(&dir), vec!["sample.json".to_string()]);
    }
}
