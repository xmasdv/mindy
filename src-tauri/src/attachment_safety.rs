//! Attachment safety helpers (S16 item 3).
//!
//! Self-contained and pure (no new dependencies):
//! - [`safe_attachment_name`] turns an untrusted attachment file name into one
//!   that is safe to show and to create on disk: bidi/format characters (used
//!   for spoofing like `invoice\u{202E}fdp.exe`), control characters and
//!   Windows-forbidden characters are removed, trailing dots/spaces are
//!   trimmed, reserved Windows device names are prefixed with `_`, and the
//!   length is capped while preserving the extension.
//! - [`risk`] classifies a name as safe, dangerous (executable/script-like
//!   extension) or a deceptive double extension (`factura.pdf.exe`).
//! - [`write_mark_of_the_web`] tags a saved file with the Windows
//!   `Zone.Identifier` stream (ZoneId=3, Internet) so SmartScreen/Office
//!   treat it as downloaded. It is a no-op on other platforms.

use std::path::Path;

/// Maximum length (in chars) of a sanitized attachment name.
const MAX_NAME_CHARS: usize = 200;

/// Extensions that can execute code or change system state when opened.
const DANGEROUS_EXTENSIONS: &[&str] = &[
    "exe", "scr", "com", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf",
    "wsh", "hta", "lnk", "url", "msi", "msp", "mst", "reg", "cpl", "jar", "iso", "img", "vhd",
    "vhdx", "scf", "inf", "chm", "appref-ms",
];

/// Extensions users expect to be harmless documents/media; when one of these
/// precedes a dangerous extension the name is deceptive.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "docm", "xls", "xlsx", "xlsm", "ppt", "pptx", "pptm", "odt", "ods",
    "odp", "rtf", "txt", "csv", "jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff", "svg",
    "mp3", "mp4", "wav", "avi", "mov", "mkv", "zip", "rar", "7z", "htm", "html", "xml", "eml",
    "msg",
];

/// Risk classification of an attachment name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Risk {
    Safe,
    /// Dangerous final extension (lowercase, without the dot).
    Dangerous { ext: String },
    /// Document-like extension (`shown`) followed by a dangerous one (`real`),
    /// both lowercase without the dot.
    DoubleExtension { shown: String, real: String },
}

/// True for Unicode format (Cf) characters and bidi controls.
fn is_format_char(c: char) -> bool {
    matches!(c as u32,
        0x00AD
        | 0x0600..=0x0605
        | 0x061C
        | 0x06DD
        | 0x070F
        | 0x08E2
        | 0x180E
        | 0x200B..=0x200F
        | 0x202A..=0x202E
        | 0x2060..=0x2064
        | 0x2066..=0x206F
        | 0xFEFF
        | 0xFFF9..=0xFFFB
        | 0x110BD
        | 0x110CD
        | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A
        | 0xE0001
        | 0xE0020..=0xE007F)
}

fn is_reserved_device(stem: &str) -> bool {
    let up = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    match up.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let b = up.as_bytes();
            b.len() == 4
                && (up.starts_with("COM") || up.starts_with("LPT"))
                && (b'1'..=b'9').contains(&b[3])
        }
    }
}

/// Sanitize an untrusted attachment file name (see module docs).
pub fn safe_attachment_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !is_format_char(*c)
                && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .collect();
    let mut name = cleaned
        .trim_end_matches(|c| c == '.' || c == ' ')
        .trim_start_matches(' ')
        .to_string();
    if name.is_empty() {
        return "attachment".to_string();
    }

    // Reserved device names: the part before the first dot decides.
    let stem = name.split('.').next().unwrap_or("");
    if is_reserved_device(stem) {
        name.insert(0, '_');
    }

    // Cap length, preserving the extension.
    if name.chars().count() > MAX_NAME_CHARS {
        let (base, ext) = match name.rfind('.') {
            // Only treat as an extension when reasonably short.
            Some(i) if i > 0 && name[i..].chars().count() <= 20 => (&name[..i], &name[i..]),
            _ => (name.as_str(), ""),
        };
        let keep = MAX_NAME_CHARS - ext.chars().count();
        let mut out: String = base.chars().take(keep).collect();
        out.push_str(ext);
        name = out;
        // Truncation may expose trailing dots/spaces or a reserved name.
        let trimmed = name.trim_end_matches(['.', ' ']).to_string();
        name = if trimmed.is_empty() { "attachment".into() } else { trimmed };
    }
    name
}

/// Classify the risk of opening/saving an attachment called `name`.
pub fn risk(name: &str) -> Risk {
    let cleaned: String = name.chars().filter(|c| !is_format_char(*c)).collect();
    let parts: Vec<String> = cleaned
        .trim()
        .split('.')
        .map(|p| p.trim().to_ascii_lowercase())
        .collect();
    if parts.len() < 2 {
        return Risk::Safe;
    }
    let real = &parts[parts.len() - 1];
    if !DANGEROUS_EXTENSIONS.contains(&real.as_str()) {
        return Risk::Safe;
    }
    if parts.len() >= 3 {
        let shown = &parts[parts.len() - 2];
        if DOCUMENT_EXTENSIONS.contains(&shown.as_str()) {
            return Risk::DoubleExtension { shown: shown.clone(), real: real.clone() };
        }
    }
    Risk::Dangerous { ext: real.clone() }
}

/// Content of the `Zone.Identifier` stream (ZoneId=3 = Internet).
fn mark_of_the_web_content() -> &'static str {
    "[ZoneTransfer]\r\nZoneId=3\r\n"
}

/// Write the Mark-of-the-Web alternate data stream for `path` (Windows only;
/// no-op elsewhere).
#[cfg(windows)]
pub fn write_mark_of_the_web(path: &Path) -> std::io::Result<()> {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    std::fs::write(std::path::PathBuf::from(stream), mark_of_the_web_content())
}

/// Write the Mark-of-the-Web alternate data stream for `path` (Windows only;
/// no-op elsewhere).
#[cfg(not(windows))]
pub fn write_mark_of_the_web(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bidi_spoof_is_neutralized() {
        let n = safe_attachment_name("invoice\u{202E}fdp.exe");
        assert_eq!(n, "invoicefdp.exe");
        assert!(!n.contains('\u{202E}'));
    }

    #[test]
    fn strips_all_listed_bidi_and_format_chars() {
        for c in ['\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}',
                  '\u{2067}', '\u{2068}', '\u{2069}', '\u{200E}', '\u{200F}', '\u{061C}',
                  '\u{200B}', '\u{FEFF}', '\u{00AD}'] {
            assert_eq!(safe_attachment_name(&format!("a{c}b.txt")), "ab.txt", "{:?}", c);
        }
    }

    #[test]
    fn strips_control_and_forbidden_chars() {
        assert_eq!(safe_attachment_name("a\u{0}b\nc\td.txt"), "abcd.txt");
        assert_eq!(safe_attachment_name("a<b>c:d\"e/f\\g|h?i*j.txt"), "abcdefghij.txt");
        assert_eq!(safe_attachment_name("../../etc/passwd"), "....etcpasswd");
    }

    #[test]
    fn trims_trailing_dots_and_spaces() {
        assert_eq!(safe_attachment_name("report.pdf. . "), "report.pdf");
        assert_eq!(safe_attachment_name("name   "), "name");
    }

    #[test]
    fn empty_becomes_attachment() {
        assert_eq!(safe_attachment_name(""), "attachment");
        assert_eq!(safe_attachment_name("..."), "attachment");
        assert_eq!(safe_attachment_name("\u{202E}<>:"), "attachment");
        assert_eq!(safe_attachment_name("  "), "attachment");
    }

    #[test]
    fn reserved_names_are_prefixed() {
        for n in ["CON", "con", "Prn", "AUX", "nul", "COM1", "com9", "LPT1", "lpt9",
                  "CON.txt", "nul.tar.gz", "Aux.pdf", "COM3.txt", "CON .txt"] {
            let out = safe_attachment_name(n);
            assert_eq!(out, format!("_{n}").replace("CON .txt", "CON .txt"), "{n}");
            assert!(out.starts_with('_'));
        }
    }

    #[test]
    fn non_reserved_lookalikes_unchanged() {
        for n in ["COM0", "COM10", "LPT0", "CONSOLE.txt", "console", "com.txt", "xCON.txt",
                  "COM1x.txt"] {
            assert_eq!(safe_attachment_name(n), n);
        }
    }

    #[test]
    fn reserved_name_hidden_by_bidi_is_still_caught() {
        assert_eq!(safe_attachment_name("C\u{200B}ON.txt"), "_CON.txt");
    }

    #[test]
    fn normal_names_unchanged() {
        assert_eq!(safe_attachment_name("factura enero.pdf"), "factura enero.pdf");
        assert_eq!(safe_attachment_name("año ñandú.docx"), "año ñandú.docx");
    }

    #[test]
    fn length_cap_preserves_extension() {
        let long = format!("{}.pdf", "a".repeat(500));
        let out = safe_attachment_name(&long);
        assert_eq!(out.chars().count(), 200);
        assert!(out.ends_with(".pdf"));
        assert!(out.starts_with("aaaa"));
    }

    #[test]
    fn length_cap_without_extension_and_multibyte() {
        let out = safe_attachment_name(&"ñ".repeat(300));
        assert_eq!(out.chars().count(), 200);
        let exact = "b".repeat(200);
        assert_eq!(safe_attachment_name(&exact), exact);
    }

    #[test]
    fn length_cap_with_absurdly_long_extension_still_caps() {
        let out = safe_attachment_name(&format!("a.{}", "x".repeat(400)));
        assert!(out.chars().count() <= 200);
    }

    #[test]
    fn dangerous_extensions_all_detected_case_insensitive() {
        for e in DANGEROUS_EXTENSIONS {
            assert_eq!(risk(&format!("file.{e}")), Risk::Dangerous { ext: e.to_string() });
            assert_eq!(
                risk(&format!("file.{}", e.to_uppercase())),
                Risk::Dangerous { ext: e.to_string() }
            );
        }
        assert_eq!(DANGEROUS_EXTENSIONS.len(), 31);
    }

    #[test]
    fn safe_names() {
        for n in ["photo.jpg", "doc.pdf", "notes.txt", "noext", "", ".gitignore", "exe",
                  "archive.exe.txt", "file.", "a.pdf.zip"] {
            assert_eq!(risk(n), Risk::Safe, "{n}");
        }
    }

    #[test]
    fn leading_dot_dangerous_is_dangerous_not_double() {
        assert_eq!(risk(".exe"), Risk::Dangerous { ext: "exe".into() });
    }

    #[test]
    fn double_extension_detected() {
        assert_eq!(
            risk("factura.pdf.exe"),
            Risk::DoubleExtension { shown: "pdf".into(), real: "exe".into() }
        );
        assert_eq!(
            risk("foto.jpg .scr"),
            Risk::DoubleExtension { shown: "jpg".into(), real: "scr".into() }
        );
        assert_eq!(
            risk("Foto.JPG   .SCR"),
            Risk::DoubleExtension { shown: "jpg".into(), real: "scr".into() }
        );
        assert_eq!(
            risk("a.docx.js"),
            Risk::DoubleExtension { shown: "docx".into(), real: "js".into() }
        );
    }

    #[test]
    fn two_dangerous_extensions_is_plain_dangerous() {
        assert_eq!(risk("setup.bat.exe"), Risk::Dangerous { ext: "exe".into() });
    }

    #[test]
    fn risk_sees_through_bidi_spoof() {
        assert_eq!(risk("invoice\u{202E}fdp.exe"), Risk::Dangerous { ext: "exe".into() });
    }

    #[test]
    fn motw_content_format() {
        assert_eq!(mark_of_the_web_content(), "[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[cfg(not(windows))]
    #[test]
    fn motw_is_noop_off_windows() {
        assert!(write_mark_of_the_web(Path::new("/nonexistent/file.bin")).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn motw_writes_zone_identifier_stream() {
        let mut p = std::env::temp_dir();
        p.push(format!("mindy-motw-test-{}.bin", std::process::id()));
        std::fs::write(&p, b"data").unwrap();
        write_mark_of_the_web(&p).unwrap();
        let mut stream = p.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let got = std::fs::read_to_string(std::path::PathBuf::from(stream)).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(got, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}
