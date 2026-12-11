//! Opening an attachment with the system's default app.
//!
//! The bytes are written to a Mindy-owned temp folder, one fresh random
//! directory per open, so a name never collides with or overwrites anything.
//! The folder is wiped at startup and exit (best effort).
//!
//! The file name goes through [`safe_attachment_name`] (the one sanitizer shared
//! with saving) and the file is refused when [`assess`] (the one risk
//! assessment, also used by saving) says it is not safe.

use std::path::{Path, PathBuf};

use crate::attachment_safety::{Risk, assess, safe_attachment_name};
use crate::error::{AppError, AppResult};

/// The `blocked_attachment` detail of a file refused for its type.
pub const DANGEROUS_TYPE: &str = "dangerous_type";

/// The folder all opened attachments live under.
pub fn open_root() -> PathBuf {
    std::env::temp_dir().join("Mindy").join("open")
}

/// Removes everything Mindy left in its open folder. Best effort.
pub fn clean(root: &Path) {
    let _ = std::fs::remove_dir_all(root);
}

/// Creates a new, empty, never-before-used directory under `root` and returns
/// the path the attachment should be written to.
pub fn unique_path(root: &Path, name: &str) -> AppResult<PathBuf> {
    let dir = root.join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(root).map_err(|e| AppError::Storage(e.to_string()))?;
    // `create_dir` (not `_all`) fails if the directory already exists.
    std::fs::create_dir(&dir).map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(dir.join(safe_attachment_name(name)))
}

/// Refuses files that are not safe ([`assess`]), then writes `bytes` to a fresh
/// temp path and returns it. A refusal writes nothing, not even the folder.
pub fn stage(root: &Path, name: &str, bytes: &[u8]) -> AppResult<PathBuf> {
    stage_with(root, name, bytes, assess)
}

fn stage_with(
    root: &Path,
    name: &str,
    bytes: &[u8],
    assessed: impl Fn(&str) -> Risk,
) -> AppResult<PathBuf> {
    if assessed(name) != Risk::Safe {
        return Err(AppError::BlockedAttachment(DANGEROUS_TYPE.into()));
    }
    let path = unique_path(root, name)?;
    std::fs::write(&path, bytes).map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment_safety::assess_with;
    use crate::error::ErrorKind;

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("mindy-open-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn the_staged_name_comes_from_the_one_shared_sanitizer() {
        let root = scratch();
        for raw in [
            "..\\..\\evil/report.pdf",
            "a<b>c:d\"e|f?g*h.docx",
            "  name.txt. . ",
            "tab\tname.png",
            "CON",
            "nul.txt",
            "invoice\u{202E}gnp.txt",
            "",
            "...",
        ] {
            let path = unique_path(&root, raw).unwrap();
            assert_eq!(
                path.file_name().unwrap().to_string_lossy(),
                safe_attachment_name(raw),
                "{raw:?}"
            );
            assert_eq!(
                path.parent().unwrap().parent().unwrap(),
                root.as_path(),
                "{raw:?}: no path parts survive"
            );
        }
        assert_eq!(
            safe_attachment_name("..\\..\\evil/report.pdf"),
            "....evilreport.pdf"
        );
        let long = unique_path(&root, &format!("{}.pdf", "a".repeat(500))).unwrap();
        assert_eq!(
            long.file_name().unwrap().to_string_lossy().chars().count(),
            200
        );
        clean(&root);
    }

    #[test]
    fn refuses_executable_script_and_newly_listed_types() {
        for n in [
            "a.exe",
            "A.EXE",
            "x.msi",
            "x.bat",
            "x.cmd",
            "x.com",
            "x.scr",
            "x.ps1",
            "x.vbs",
            "x.js",
            "x.jar",
            "x.lnk",
            "x.hta",
            "doc.pdf.exe",
            "x.exe. ",
            "dir\\x.exe",
            "invoice.exe.",
            "a.pdf.scr",
            "x.appref-ms",
            "x.dll",
            "m.docm",
            "x.rdp",
            "x.py",
            "x.cab",
            "x.mhtml",
            "x.library-ms",
        ] {
            assert_ne!(assess_with(n, |_| false), Risk::Safe, "{n}");
        }
        for n in [
            "a.pdf",
            "photo.jpg",
            "notes",
            "archive.zip",
            "x.json",
            "exe",
        ] {
            assert_eq!(assess_with(n, |_| false), Risk::Safe, "{n}");
        }
    }

    #[test]
    fn stage_refuses_dangerous_files_without_writing() {
        let root = scratch();
        let err = stage(&root, "setup.exe", b"MZ").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some(DANGEROUS_TYPE));
        assert!(!root.exists());
        for n in [
            "a.pdf.exe",
            "link.appref-ms",
            "invoice.exe.",
            "remote.rdp",
            "script.py",
        ] {
            assert!(stage(&root, n, b"x").is_err(), "{n}");
        }
        assert!(!root.exists());
    }

    #[test]
    fn stage_also_refuses_what_windows_calls_dangerous() {
        let root = scratch();
        let windows_says = |ext: &str| ext == ".weird";
        let err =
            stage_with(&root, "notes.weird", b"x", |n| assess_with(n, windows_says)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::BlockedAttachment);
        assert!(!root.exists(), "nothing written");
        let path = stage_with(&root, "notes.txt", b"hello", |n| {
            assess_with(n, windows_says)
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        clean(&root);
    }

    #[test]
    fn every_open_gets_its_own_directory_and_never_reuses_a_name() {
        let root = scratch();
        let a = stage(&root, "../report.pdf", b"one").unwrap();
        let b = stage(&root, "report.pdf", b"two").unwrap();
        assert_ne!(a, b);
        assert_ne!(a.parent(), b.parent());
        assert_eq!(a.file_name().unwrap(), "..report.pdf");
        assert_eq!(b.file_name().unwrap(), "report.pdf");
        assert!(a.starts_with(&root) && b.starts_with(&root));
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        clean(&root);
        assert!(!root.exists());
    }
}
