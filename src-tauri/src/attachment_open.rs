//! Opening an attachment with the system's default app.
//!
//! The bytes are written to a Mindy-owned temp folder, one fresh random
//! directory per open, so a name never collides with or overwrites anything.
//! The folder is wiped at startup and exit (best effort).

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

const RESERVED: &[&str] = &[
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "COM\u{B9}",
    "COM\u{B2}",
    "COM\u{B3}",
    "LPT\u{B9}",
    "LPT\u{B2}",
    "LPT\u{B3}",
];

/// Shown when a file is not opened because of its type.
pub const REFUSED_MESSAGE: &str =
    "Por seguridad, Mindy no abre este tipo de archivo. Guardalo y revisalo antes.";

const MAX_NAME: usize = 120;

/// The folder all opened attachments live under.
pub fn open_root() -> PathBuf {
    std::env::temp_dir().join("Mindy").join("open")
}

/// Removes everything Mindy left in its open folder. Best effort.
pub fn clean(root: &Path) {
    let _ = std::fs::remove_dir_all(root);
}

/// A file name safe to create on Windows: no path parts, no reserved
/// characters or device names, no trailing dots/spaces; the extension stays.
pub fn sanitize_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_end_matches(['.', ' '])
        .trim_start_matches('.')
        .to_string();
    if cleaned.is_empty() {
        return "attachment".into();
    }
    let (stem, ext) = match cleaned.rfind('.') {
        Some(i) => (&cleaned[..i], &cleaned[i..]),
        None => (cleaned.as_str(), ""),
    };
    let stem = stem.trim_end_matches(['.', ' ']);
    let mut stem: String = if stem.is_empty() {
        "attachment".into()
    } else {
        stem.to_string()
    };
    let ext: String = ext.chars().take(16).collect();
    if stem.chars().count() + ext.chars().count() > MAX_NAME {
        stem = stem
            .chars()
            .take(MAX_NAME.saturating_sub(ext.chars().count()).max(1))
            .collect();
    }
    // `CON.txt` is the device CON too: the part before the first dot decides.
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if RESERVED.contains(&device.as_str()) {
        stem.insert(0, '_');
    }
    format!("{stem}{ext}")
}

/// True when the shared classifier ([`crate::attachment_safety::risk`]) rates
/// either the received name or the staged (sanitized) name as risky.
pub fn is_dangerous(name: &str) -> bool {
    use crate::attachment_safety::{Risk, risk};
    risk(name) != Risk::Safe || risk(&sanitize_name(name)) != Risk::Safe
}

/// Creates a new, empty, never-before-used directory under `root` and returns
/// the path the attachment should be written to.
pub fn unique_path(root: &Path, name: &str) -> AppResult<PathBuf> {
    let dir = root.join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(root).map_err(|e| AppError::Storage(e.to_string()))?;
    // `create_dir` (not `_all`) fails if the directory already exists.
    std::fs::create_dir(&dir).map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(dir.join(sanitize_name(name)))
}

/// Refuses executables, then writes `bytes` to a fresh temp path and returns it.
pub fn stage(root: &Path, name: &str, bytes: &[u8]) -> AppResult<PathBuf> {
    if is_dangerous(name) {
        return Err(AppError::Invalid(REFUSED_MESSAGE.into()));
    }
    let path = unique_path(root, name)?;
    std::fs::write(&path, bytes).map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_paths_characters_and_keeps_the_extension() {
        assert_eq!(sanitize_name("..\\..\\evil/report.pdf"), "report.pdf");
        assert_eq!(
            sanitize_name("a<b>c:d\"e|f?g*h.docx"),
            "a_b_c_d_e_f_g_h.docx"
        );
        assert_eq!(sanitize_name("  name.txt. . "), "name.txt");
        assert_eq!(sanitize_name(""), "attachment");
        assert_eq!(sanitize_name("..."), "attachment");
        assert_eq!(sanitize_name("tab\tname.png"), "tab_name.png");
    }

    #[test]
    fn avoids_reserved_windows_names() {
        assert_eq!(sanitize_name("CON"), "_CON");
        assert_eq!(sanitize_name("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_name("Com1.pdf"), "_Com1.pdf");
        assert_eq!(sanitize_name("COM\u{B9}.txt"), "_COM\u{B9}.txt");
        assert_eq!(sanitize_name("lpt\u{B3}"), "_lpt\u{B3}");
        assert_eq!(sanitize_name("console.txt"), "console.txt");
    }

    #[test]
    fn long_names_are_cut_but_keep_the_extension() {
        let out = sanitize_name(&format!("{}.pdf", "a".repeat(300)));
        assert!(out.len() <= MAX_NAME);
        assert!(out.ends_with(".pdf"));
    }

    #[test]
    fn refuses_executable_and_script_extensions() {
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
        ] {
            assert!(is_dangerous(n), "{n}");
        }
        for n in [
            "a.pdf",
            "photo.jpg",
            "notes",
            "archive.zip",
            "x.json",
            "exe",
        ] {
            assert!(!is_dangerous(n), "{n}");
        }
    }

    #[test]
    fn stage_refuses_dangerous_files_without_writing() {
        let root = std::env::temp_dir().join(format!("mindy-open-test-{}", uuid::Uuid::new_v4()));
        let err = stage(&root, "setup.exe", b"MZ").unwrap_err();
        assert_eq!(err.to_string(), REFUSED_MESSAGE);
        assert!(!root.exists());
        for n in ["a.pdf.exe", "link.appref-ms", "invoice.exe."] {
            assert!(stage(&root, n, b"x").is_err(), "{n}");
        }
        assert!(!root.exists());
    }

    #[test]
    fn every_open_gets_its_own_directory_and_never_reuses_a_name() {
        let root = std::env::temp_dir().join(format!("mindy-open-test-{}", uuid::Uuid::new_v4()));
        let a = stage(&root, "../report.pdf", b"one").unwrap();
        let b = stage(&root, "report.pdf", b"two").unwrap();
        assert_ne!(a, b);
        assert_ne!(a.parent(), b.parent());
        assert_eq!(a.file_name().unwrap(), "report.pdf");
        assert!(a.starts_with(&root) && b.starts_with(&root));
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        clean(&root);
        assert!(!root.exists());
    }
}
