//! A small rotating diagnostics log. The release build has no console, so
//! background failures (the mail watchers) are written here, in `mindy.log`
//! under the app log directory. Only the account id, the stage and the error
//! text are logged: never message content or credentials.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const FILE_NAME: &str = "mindy.log";
const OLD_NAME: &str = "mindy.log.1";

/// When the log would grow past this, it becomes `mindy.log.1`.
pub const MAX_BYTES: u64 = 1024 * 1024;

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Chooses the directory the log is written to. Later calls are ignored.
pub fn init(dir: &Path) {
    let _ = LOG_DIR.set(dir.to_path_buf());
}

/// One log line: timestamp, account id, stage and error on a single line.
pub fn format_line(timestamp: &str, account_id: &str, stage: &str, error: &str) -> String {
    let flat = |s: &str| s.replace(['\r', '\n'], " ");
    format!(
        "{timestamp} [{}] {}: {}\n",
        flat(account_id),
        flat(stage),
        flat(error)
    )
}

/// Appends `line` to `dir/mindy.log`, rotating first when the cap would be passed.
pub fn append(dir: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(FILE_NAME);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 > max_bytes {
        std::fs::rename(&path, dir.join(OLD_NAME))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())
}

/// Records a failure. Also printed to stderr; never panics or blocks on errors.
pub fn log(account_id: &str, stage: &str, error: &str) {
    eprintln!("mindy: [{account_id}] {stage}: {error}");
    let Some(dir) = LOG_DIR.get() else { return };
    let line = format_line(&chrono::Utc::now().to_rfc3339(), account_id, stage, error);
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = append(dir, &line, MAX_BYTES);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("mindy-log-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn a_line_has_account_stage_and_error_on_one_line() {
        let line = format_line("T", "acc1", "idle", "bad\nthing\r");
        assert_eq!(line, "T [acc1] idle: bad thing \n");
    }

    #[test]
    fn the_log_rotates_instead_of_growing_past_the_cap() {
        let dir = scratch();
        let line = format_line("T", "a", "s", "e");
        let cap = (line.len() * 2) as u64;
        for _ in 0..3 {
            append(&dir, &line, cap).unwrap();
        }
        let current = std::fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        let old = std::fs::read_to_string(dir.join(OLD_NAME)).unwrap();
        assert_eq!(current, line);
        assert_eq!(old, format!("{line}{line}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
