//! Attachment safety helpers (S16 item 3).
//!
//! On Windows this module uses the shell and COM APIs directly; on other
//! platforms it enforces Mindy's built-in extension rules with portable
//! fallbacks for OS scanning and Mark-of-the-Web.
//! - [`safe_attachment_name`] turns an untrusted attachment file name into one
//!   that is safe to show and to create on disk: bidi/format characters (used
//!   for spoofing like `invoice\u{202E}fdp.exe`), control characters and
//!   Windows-forbidden characters are removed, trailing dots/spaces are
//!   trimmed, reserved Windows device names are prefixed with `_`, and the
//!   length is capped while preserving the extension.
//! - [`assess`] is the one risk assessment, used by saving (the confirmation)
//!   and by opening (the refusal): Mindy's own list (safe, dangerous
//!   executable/script-like extension, or a deceptive double extension like
//!   `factura.pdf.exe`, on the received and on the sanitized name) **or**
//!   Windows' opinion (`AssocIsDangerous` on the effective extension); on
//!   non-Windows targets it also enforces Linux/Unix executable and script
//!   extensions, and [`assess_path`] flags existing files that carry Unix
//!   execute permission bits.
//! - [`write_mark_of_the_web`] tags a saved file with the Windows
//!   `Zone.Identifier` stream (ZoneId=3, Internet) so SmartScreen/Office
//!   treat it as downloaded.
//! - [`scan_and_mark`] hands a saved file to the Windows Attachment Manager
//!   (`IAttachmentExecute::Save`: zone policy, Mark-of-the-Web, antivirus).
//!   A block yields [`ScanOutcome::Blocked`]; the caller decides whether to
//!   delete the file. If the service is unavailable it falls back to
//!   [`write_mark_of_the_web`].

use std::path::Path;

/// Maximum length (in chars) of a sanitized attachment name.
const MAX_NAME_CHARS: usize = 200;

/// Extensions that can execute code or change system state when opened.
const DANGEROUS_EXTENSIONS: &[&str] = &[
    "exe",
    "scr",
    "com",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "msi",
    "msp",
    "mst",
    "reg",
    "cpl",
    "jar",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "scf",
    "inf",
    "chm",
    "appref-ms",
    // Also refused by "Abrir" before the shared classifier existed.
    "dll",
    "msc",
    "gadget",
    "application",
    "appx",
    "msix",
    "ws",
    "ps1xml",
    "psc1",
    "sh",
    "app",
    "apk",
    "docm",
    "xlsm",
    "pptm",
    // Remote desktop files, Office add-ins and macro templates, Windows search/library
    // and settings shortcuts, web shortcuts, cabinet/update packages, ActiveX, archived
    // web pages, ClickOnce, Access runtimes and Python scripts.
    "rdp",
    "xll",
    "xlam",
    "ppam",
    "dotm",
    "xltm",
    "ppsm",
    "wsc",
    "sct",
    "library-ms",
    "settingcontent-ms",
    "search-ms",
    "searchconnector-ms",
    "website",
    "diagcab",
    "msu",
    "cab",
    "ocx",
    "mht",
    "mhtml",
    "xbap",
    "mde",
    "ade",
    "adp",
    "accde",
    "py",
    "pyw",
];

/// Linux/Unix extensions that can execute code or launch commands when opened.
/// Enforced alongside [`DANGEROUS_EXTENSIONS`] on non-Windows targets.
#[cfg(not(windows))]
const UNIX_DANGEROUS_EXTENSIONS: &[&str] = &[
    "sh", "bash", "desktop", "run", "appimage", "bin", "jar", "py", "pl",
];

fn is_dangerous_extension(ext: &str) -> bool {
    #[cfg(not(windows))]
    {
        DANGEROUS_EXTENSIONS.contains(&ext) || UNIX_DANGEROUS_EXTENSIONS.contains(&ext)
    }
    #[cfg(windows)]
    {
        DANGEROUS_EXTENSIONS.contains(&ext)
    }
}

/// Extensions users expect to be harmless documents/media; when one of these
/// precedes a dangerous extension the name is deceptive.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "docm", "xls", "xlsx", "xlsm", "ppt", "pptx", "pptm", "odt", "ods",
    "odp", "rtf", "txt", "csv", "jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff", "svg",
    "mp3", "mp4", "wav", "avi", "mov", "mkv", "zip", "rar", "7z", "htm", "html", "xml", "eml",
    "msg",
];

/// Risk classification of an attachment name or on-disk file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Risk {
    Safe,
    /// Dangerous final extension (lowercase, without the dot).
    Dangerous {
        ext: String,
    },
    /// Document-like extension (`shown`) followed by a dangerous one (`real`),
    /// both lowercase without the dot.
    DoubleExtension {
        shown: String,
        real: String,
    },
    /// Existing regular file on Unix carries execute permission bits (`0o111`).
    Executable,
}

/// True for Unicode format (Cf) characters and bidi controls.
fn is_format_char(c: char) -> bool {
    matches!(c as u32,
        0x00AD
        | 0x0600..=0x0605
        | 0x061C
        | 0x06DD
        | 0x070F
        | 0x0890..=0x0891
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
            // COM1-9 / LPT1-9, also with superscript digits (COM¹ COM² COM³, LPT¹ LPT² LPT³).
            let chars: Vec<char> = up.chars().collect();
            chars.len() == 4
                && (up.starts_with("COM") || up.starts_with("LPT"))
                && matches!(chars[3], '1'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}')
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
        .trim_end_matches(['.', ' '])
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
        name = if trimmed.is_empty() {
            "attachment".into()
        } else {
            trimmed
        };
    }
    name
}

/// Mindy's own classification of an attachment name (its dangerous list).
fn risk(name: &str) -> Risk {
    let cleaned: String = name.chars().filter(|c| !is_format_char(*c)).collect();
    // Windows ignores trailing dots and spaces: "invoice.exe." is "invoice.exe".
    let parts: Vec<String> = cleaned
        .trim_end_matches(['.', ' '])
        .trim()
        .split('.')
        .map(|p| p.trim().to_ascii_lowercase())
        .collect();
    if parts.len() < 2 {
        return Risk::Safe;
    }
    let real = &parts[parts.len() - 1];
    if !is_dangerous_extension(real.as_str()) {
        return Risk::Safe;
    }
    if parts.len() >= 3 {
        let shown = &parts[parts.len() - 2];
        if DOCUMENT_EXTENSIONS.contains(&shown.as_str()) {
            return Risk::DoubleExtension {
                shown: shown.clone(),
                real: real.clone(),
            };
        }
    }
    Risk::Dangerous { ext: real.clone() }
}

/// The extension Windows will act on, with its dot and lowercase (`.exe`): the
/// last one of the sanitized name (so bidi/format characters, forbidden characters
/// and trailing dots or spaces cannot hide it). `None` when there is none.
fn effective_extension(name: &str) -> Option<String> {
    let clean = safe_attachment_name(name);
    let (_, ext) = clean.rsplit_once('.')?;
    (!ext.is_empty()).then(|| format!(".{}", ext.to_ascii_lowercase()))
}

/// Asks Windows whether files with this extension (`.ext`) are dangerous
/// (`AssocIsDangerous`: the shell's own risk list).
#[cfg(windows)]
fn windows_says_dangerous(extension: &str) -> bool {
    use windows::Win32::UI::Shell::AssocIsDangerous;
    use windows::core::HSTRING;
    // SAFETY: the argument is a valid, NUL-terminated wide string that outlives the call.
    unsafe { AssocIsDangerous(&HSTRING::from(extension)).as_bool() }
}

/// The risk of saving or opening an attachment called `name`: Mindy's list
/// first, then Windows' opinion of the effective extension. `Safe` means both
/// say so.
#[cfg(windows)]
pub fn assess(name: &str) -> Risk {
    assess_with(name, windows_says_dangerous)
}

/// The risk of saving or opening an attachment called `name` using Mindy's
/// built-in risky-extension, Linux/Unix-extension, and double-extension rules.
#[cfg(not(windows))]
pub fn assess(name: &str) -> Risk {
    assess_with(name, |_| false)
}

/// True when `path` is an existing regular file on Unix with any execute
/// permission bit set (`0o111`). Always `false` on Windows, for directories,
/// or when the file does not exist.
#[cfg(unix)]
pub fn has_exec_bit(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

/// Non-Unix targets have no POSIX execute permission bit.
#[cfg(not(unix))]
pub fn has_exec_bit(_path: &Path) -> bool {
    false
}

/// Assesses an attachment at `path`: checks its file name via [`assess`] first,
/// then (on Unix) flags an existing regular file carrying any execute bit as
/// [`Risk::Executable`].
pub fn assess_path(path: &Path) -> Risk {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let by_name = assess(&name);
    if by_name != Risk::Safe {
        return by_name;
    }
    if has_exec_bit(path) {
        return Risk::Executable;
    }
    Risk::Safe
}

/// [`assess`] with the operating system's answer injected (`ask` receives the
/// effective extension with its dot, only when the name has one).
pub fn assess_with(name: &str, ask: impl Fn(&str) -> bool) -> Risk {
    let own = risk(name);
    if own != Risk::Safe {
        return own;
    }
    let sanitized = risk(&safe_attachment_name(name));
    if sanitized != Risk::Safe {
        return sanitized;
    }
    match effective_extension(name) {
        Some(ext) if ask(&ext) => Risk::Dangerous {
            ext: ext.trim_start_matches('.').to_string(),
        },
        _ => Risk::Safe,
    }
}

/// Why a file was blocked; the interface words each `code`.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    /// The antivirus found a threat or removed the file.
    Antivirus,
    /// Windows' security policy refused it.
    Policy,
    /// Windows refused it for another reason.
    Windows,
    /// The scan could not run and the file could not be marked as downloaded.
    Unverified,
}

impl BlockReason {
    /// The stable code sent to the interface as the error detail.
    pub const fn code(self) -> &'static str {
        match self {
            BlockReason::Antivirus => "antivirus",
            BlockReason::Policy => "policy",
            BlockReason::Windows => "windows",
            BlockReason::Unverified => "unverified",
        }
    }
}

/// Result of [`scan_and_mark`].
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanOutcome {
    Clean,
    /// Windows policy or the antivirus rejected the file.
    Blocked(BlockReason),
}

/// Client GUID identifying Mindy to the Attachment Manager.
#[cfg(windows)]
const MINDY_CLIENT_GUID: windows::core::GUID =
    windows::core::GUID::from_u128(0x6f1d2b4e_3a5c_4c7e_9b8d_4d1e2f3a5b6c);

/// `HRESULT_FROM_WIN32(ERROR_VIRUS_INFECTED)`.
#[cfg(any(windows, test))]
const HR_VIRUS_INFECTED: i32 = 0x800700E1u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_VIRUS_DELETED)`.
#[cfg(any(windows, test))]
const HR_VIRUS_DELETED: i32 = 0x800700E2u32 as i32;
/// `INET_E_SECURITY_PROBLEM`.
#[cfg(any(windows, test))]
const HR_SECURITY_PROBLEM: i32 = 0x800C000Eu32 as i32;

/// Pure mapping from the outcome of `IAttachmentExecute::Save` (`Ok` or a
/// failure HRESULT code) and whether the file still exists afterwards.
#[cfg(any(windows, test))]
fn outcome_from_save(save: Result<(), i32>, file_exists: bool) -> ScanOutcome {
    match save {
        Err(hr) => ScanOutcome::Blocked(match hr {
            HR_VIRUS_INFECTED | HR_VIRUS_DELETED => BlockReason::Antivirus,
            HR_SECURITY_PROBLEM => BlockReason::Policy,
            _ => BlockReason::Windows,
        }),
        Ok(()) if !file_exists => ScanOutcome::Blocked(BlockReason::Antivirus),
        Ok(()) => ScanOutcome::Clean,
    }
}

/// Outcome of the COM step.
#[cfg(windows)]
enum ComResult {
    Saved(Result<(), i32>),
    Unavailable,
}

#[cfg(windows)]
fn com_save(path: &Path, source: &str) -> ComResult {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::UI::Shell::IAttachmentExecute;
    use windows::core::{GUID, HSTRING};

    // CLSID_AttachmentServices {4125DD96-E03A-4103-8F70-E0597D803B9C}
    const CLSID_ATTACHMENT_SERVICES: GUID = GUID::from_u128(0x4125dd96_e03a_4103_8f70_e0597d803b9c);

    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return ComResult::Unavailable;
        }
        let result = (|| {
            let exec: IAttachmentExecute =
                match CoCreateInstance(&CLSID_ATTACHMENT_SERVICES, None, CLSCTX_INPROC_SERVER) {
                    Ok(e) => e,
                    Err(_) => return ComResult::Unavailable,
                };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let r = exec
                .SetClientGuid(&MINDY_CLIENT_GUID)
                .and_then(|_| exec.SetLocalPath(&HSTRING::from(path.as_os_str())))
                .and_then(|_| exec.SetFileName(&HSTRING::from(file_name.as_str())))
                .and_then(|_| exec.SetSource(&HSTRING::from(source)))
                .and_then(|_| exec.Save());
            // `exec` is dropped (released) when this closure returns,
            // before CoUninitialize below.
            ComResult::Saved(r.map_err(|e| e.code().0))
        })();
        CoUninitialize();
        result
    }
}

/// Fallback URL for `IAttachmentExecute::SetSource` when no web download URL
/// applies (email attachments and `.eml` exports). Maps cleanly to the Windows
/// Internet zone (`ZoneId=3`) instead of failing `MapUrlToZone` with
/// `INET_E_SECURITY_PROBLEM` on bare strings like `"mail"`.
#[cfg(any(windows, test))]
const DEFAULT_SOURCE_URL: &str = "about:internet";

/// Upper bound matching Windows `INTERNET_MAX_URL_LENGTH` for `SetSource`.
#[cfg(any(windows, test))]
const MAX_SOURCE_URL_LEN: usize = 2048;

/// Normalizes an optional source hint into a URL accepted by Windows
/// `IAttachmentExecute::SetSource`. Only `http://`, `https://`, and
/// `about:internet` pass through; everything else (including `"mail"`,
/// `file://`, empty, whitespace/control, or oversized values) falls back to
/// `"about:internet"` so Windows applies standard Internet-zone Mark-of-the-Web.
#[cfg(any(windows, test))]
fn normalize_source_url(source_hint: Option<&str>) -> &str {
    let Some(raw) = source_hint.map(str::trim) else {
        return DEFAULT_SOURCE_URL;
    };
    if raw.is_empty()
        || raw.len() > MAX_SOURCE_URL_LEN
        || raw.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return DEFAULT_SOURCE_URL;
    }
    if raw.eq_ignore_ascii_case(DEFAULT_SOURCE_URL) {
        return DEFAULT_SOURCE_URL;
    }
    let bytes = raw.as_bytes();
    let is_http = bytes.len() > 7 && bytes[..7].eq_ignore_ascii_case(b"http://");
    let is_https = bytes.len() > 8 && bytes[..8].eq_ignore_ascii_case(b"https://");
    if is_http || is_https {
        raw
    } else {
        DEFAULT_SOURCE_URL
    }
}

/// Hand a saved file to the Windows Attachment Manager (zone policy,
/// Mark-of-the-Web, antivirus). `source_hint` is normalized to a valid URL
/// (defaulting to `"about:internet"` so Windows maps it to the Internet zone).
/// Falls back to [`write_mark_of_the_web`] when the service is unavailable.
/// Does not delete a blocked file; the caller decides.
#[cfg(windows)]
pub fn scan_and_mark(path: &Path, source_hint: Option<&str>) -> Result<ScanOutcome, String> {
    let source = normalize_source_url(source_hint).to_string();
    let owned = path.to_path_buf();
    // Dedicated thread: COM apartment state never leaks into the caller's thread.
    let handle = std::thread::Builder::new()
        .name("mindy-attachment-scan".into())
        .spawn(move || com_save(&owned, &source))
        .map_err(|e| format!("cannot start scan thread: {e}"))?;
    match handle.join() {
        Err(_) => Err("attachment scan thread panicked".to_string()),
        Ok(ComResult::Unavailable) => {
            write_mark_of_the_web(path).map_err(|e| e.to_string())?;
            Ok(ScanOutcome::Clean)
        }
        Ok(ComResult::Saved(r)) => Ok(outcome_from_save(r, path.exists())),
    }
}

/// Portable fallback: no OS-level attachment scan is available on this platform.
#[cfg(not(windows))]
pub fn scan_and_mark(_path: &Path, _source_hint: Option<&str>) -> Result<ScanOutcome, String> {
    Ok(ScanOutcome::Clean)
}

/// Content of the `Zone.Identifier` stream (ZoneId=3 = Internet).
#[cfg(any(windows, test))]
fn mark_of_the_web_content() -> &'static str {
    "[ZoneTransfer]\r\nZoneId=3\r\n"
}

/// Write the Mark-of-the-Web alternate data stream for `path`.
#[cfg(windows)]
pub fn write_mark_of_the_web(path: &Path) -> std::io::Result<()> {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    std::fs::write(std::path::PathBuf::from(stream), mark_of_the_web_content())
}

/// Portable no-op: NTFS alternate data streams do not exist on non-Windows targets.
#[cfg(not(windows))]
pub fn write_mark_of_the_web(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// `AMSI_RESULT_BLOCKED_BY_ADMIN_START` (Windows `amsi.h`).
#[cfg(any(windows, test))]
const AMSI_BLOCKED_BY_ADMIN_START: i32 = 16_384;
/// `AMSI_RESULT_BLOCKED_BY_ADMIN_END` (Windows `amsi.h`).
#[cfg(any(windows, test))]
const AMSI_BLOCKED_BY_ADMIN_END: i32 = 20_479;
/// `AMSI_RESULT_DETECTED` (Windows `amsi.h`): any value at or above this is malware.
#[cfg(any(windows, test))]
const AMSI_DETECTED: i32 = 32_768;

/// Pure classification of a raw Windows `AMSI_RESULT` value into [`ScanOutcome`].
#[cfg(any(windows, test))]
pub fn amsi_outcome(result: i32) -> ScanOutcome {
    if result >= AMSI_DETECTED {
        ScanOutcome::Blocked(BlockReason::Antivirus)
    } else if (AMSI_BLOCKED_BY_ADMIN_START..=AMSI_BLOCKED_BY_ADMIN_END).contains(&result) {
        ScanOutcome::Blocked(BlockReason::Policy)
    } else {
        ScanOutcome::Clean
    }
}

/// Scans in-memory attachment bytes through Windows AMSI before the file is
/// written to disk or opened, so malware is caught even without an active
/// on-access file scanner. Returns `Err` when AMSI itself is unavailable so
/// the caller can fall back to the Attachment Manager scan.
#[cfg(windows)]
pub fn scan_bytes_amsi(name: &str, bytes: &[u8]) -> Result<ScanOutcome, String> {
    use windows::Win32::System::Antimalware::{
        AmsiCloseSession, AmsiInitialize, AmsiOpenSession, AmsiScanBuffer, AmsiUninitialize,
        HAMSICONTEXT, HAMSISESSION,
    };
    use windows::core::HSTRING;

    if bytes.is_empty() {
        return Ok(ScanOutcome::Clean);
    }
    let len = u32::try_from(bytes.len())
        .map_err(|_| "attachment exceeds AMSI buffer size limit".to_string())?;

    struct ContextGuard(HAMSICONTEXT);
    impl Drop for ContextGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` was returned by `AmsiInitialize` and is closed once here.
            unsafe { AmsiUninitialize(self.0) };
        }
    }
    struct SessionGuard(HAMSICONTEXT, HAMSISESSION);
    impl Drop for SessionGuard {
        fn drop(&mut self) {
            // SAFETY: `self.1` was opened on `self.0` and is closed before `ContextGuard` drops.
            unsafe { AmsiCloseSession(self.0, self.1) };
        }
    }

    let app = HSTRING::from("Mindy");
    let content_name = HSTRING::from(safe_attachment_name(name));
    // SAFETY: `app` and `content_name` are NUL-terminated wide strings outliving each call,
    // `bytes` is valid for `len` bytes, and drop guards close session before context.
    unsafe {
        let ctx = ContextGuard(AmsiInitialize(&app).map_err(|e| e.to_string())?);
        let session = SessionGuard(ctx.0, AmsiOpenSession(ctx.0).map_err(|e| e.to_string())?);
        let result = AmsiScanBuffer(
            ctx.0,
            bytes.as_ptr().cast(),
            len,
            &content_name,
            Some(session.1),
        )
        .map_err(|e| e.to_string())?;
        Ok(amsi_outcome(result.0))
    }
}

/// Portable fallback: AMSI is Windows-specific.
#[cfg(not(windows))]
pub fn scan_bytes_amsi(_name: &str, _bytes: &[u8]) -> Result<ScanOutcome, String> {
    Ok(ScanOutcome::Clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether [`assess_with`] refuses `name` given Windows' answer.
    fn refuses_with(name: &str, ask: impl Fn(&str) -> bool) -> bool {
        assess_with(name, ask) != Risk::Safe
    }

    #[test]
    fn bidi_spoof_is_neutralized() {
        let n = safe_attachment_name("invoice\u{202E}fdp.exe");
        assert_eq!(n, "invoicefdp.exe");
        assert!(!n.contains('\u{202E}'));
    }

    #[test]
    fn strips_all_listed_bidi_and_format_chars() {
        for c in [
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}', '\u{200E}', '\u{200F}', '\u{061C}', '\u{200B}', '\u{FEFF}',
            '\u{00AD}',
        ] {
            assert_eq!(
                safe_attachment_name(&format!("a{c}b.txt")),
                "ab.txt",
                "{:?}",
                c
            );
        }
    }

    #[test]
    fn strips_control_and_forbidden_chars() {
        assert_eq!(safe_attachment_name("a\u{0}b\nc\td.txt"), "abcd.txt");
        assert_eq!(
            safe_attachment_name("a<b>c:d\"e/f\\g|h?i*j.txt"),
            "abcdefghij.txt"
        );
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
        for n in [
            "CON",
            "con",
            "Prn",
            "AUX",
            "nul",
            "COM1",
            "com9",
            "LPT1",
            "lpt9",
            "CON.txt",
            "nul.tar.gz",
            "Aux.pdf",
            "COM3.txt",
            "CON .txt",
        ] {
            let out = safe_attachment_name(n);
            assert_eq!(out, format!("_{n}").replace("CON .txt", "CON .txt"), "{n}");
            assert!(out.starts_with('_'));
        }
    }

    #[test]
    fn non_reserved_lookalikes_unchanged() {
        for n in [
            "COM0",
            "COM10",
            "LPT0",
            "CONSOLE.txt",
            "console",
            "com.txt",
            "xCON.txt",
            "COM1x.txt",
        ] {
            assert_eq!(safe_attachment_name(n), n);
        }
    }

    #[test]
    fn reserved_name_hidden_by_bidi_is_still_caught() {
        assert_eq!(safe_attachment_name("C\u{200B}ON.txt"), "_CON.txt");
    }

    #[test]
    fn normal_names_unchanged() {
        assert_eq!(
            safe_attachment_name("factura enero.pdf"),
            "factura enero.pdf"
        );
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
            assert_eq!(
                risk(&format!("file.{e}")),
                Risk::Dangerous { ext: e.to_string() }
            );
            assert_eq!(
                risk(&format!("file.{}", e.to_uppercase())),
                Risk::Dangerous { ext: e.to_string() }
            );
        }
        assert_eq!(DANGEROUS_EXTENSIONS.len(), 73);
        let mut sorted = DANGEROUS_EXTENSIONS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), DANGEROUS_EXTENSIONS.len(), "no duplicates");
    }

    #[test]
    fn the_extended_dangerous_list_is_refused_with_every_spelling() {
        let added = [
            "rdp",
            "xll",
            "xlam",
            "ppam",
            "dotm",
            "xltm",
            "ppsm",
            "wsc",
            "sct",
            "library-ms",
            "settingcontent-ms",
            "search-ms",
            "searchconnector-ms",
            "website",
            "diagcab",
            "msu",
            "cab",
            "ocx",
            "mht",
            "mhtml",
            "xbap",
            "mde",
            "ade",
            "adp",
            "accde",
            "py",
            "pyw",
        ];
        for ext in added {
            for name in [
                format!("file.{ext}"),
                format!("FILE.{}", ext.to_uppercase()),
                format!("file.{ext}. ."),
                format!("file.{ext}\u{202E}"),
            ] {
                assert!(refuses_with(&name, |_| false), "{name}");
                assert_ne!(risk(&name), Risk::Safe, "{name}");
            }
            assert_eq!(
                risk(&format!("report.pdf.{ext}")),
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: ext.into()
                }
            );
        }
    }

    #[test]
    fn windows_gets_a_say_on_the_effective_extension() {
        let asked = std::cell::RefCell::new(Vec::<String>::new());
        let ask = |ext: &str, danger: &'static str| {
            asked.borrow_mut().push(ext.to_string());
            ext == danger
        };
        // Safe by Mindy's list, dangerous by Windows' opinion: refused.
        assert!(refuses_with("notes.foo", |e| ask(e, ".foo")));
        assert_eq!(
            assess_with("notes.foo", |e| ask(e, ".foo")),
            Risk::Dangerous { ext: "foo".into() }
        );
        assert!(!refuses_with("notes.txt", |e| ask(e, ".foo")));
        // Mindy's list alone refuses without asking Windows anything.
        assert!(refuses_with("x.rdp", |_| false));
        // The extension is asked the way Windows sees it: sanitized, lowercase, with the dot.
        asked.borrow_mut().clear();
        assert!(refuses_with("Report.FOO. .", |e| ask(e, ".foo")));
        assert!(refuses_with("invoice\u{202E}fdp.foo", |e| ask(e, ".foo")));
        assert!(refuses_with("a<b>:c.foo", |e| ask(e, ".foo")));
        assert_eq!(*asked.borrow(), vec![".foo", ".foo", ".foo"]);
        // Names without an extension are never asked about; Mindy's own list needs no oracle.
        asked.borrow_mut().clear();
        assert!(!refuses_with("README", |e| ask(e, ".foo")));
        assert!(!refuses_with("file.", |e| ask(e, ".foo")));
        assert!(asked.borrow().is_empty());
        assert!(refuses_with("setup.exe", |_| false));
        assert!(refuses_with("factura.pdf.exe", |_| false));
        // Either one is enough, both safe opens.
        assert!(!refuses_with("photo.jpg", |_| false));
        assert_eq!(effective_extension("a.tar.GZ").as_deref(), Some(".gz"));
        assert_eq!(effective_extension(".exe").as_deref(), Some(".exe"));
        assert_eq!(effective_extension("noext"), None);
    }

    #[test]
    fn trailing_dots_and_spaces_do_not_hide_the_extension() {
        assert_eq!(risk("invoice.exe."), Risk::Dangerous { ext: "exe".into() });
        assert_eq!(
            risk("invoice.exe. ."),
            Risk::Dangerous { ext: "exe".into() }
        );
        assert_eq!(
            risk("a.pdf.exe. "),
            Risk::DoubleExtension {
                shown: "pdf".into(),
                real: "exe".into()
            }
        );
        assert_eq!(
            risk("x.appref-ms"),
            Risk::Dangerous {
                ext: "appref-ms".into()
            }
        );
    }

    #[test]
    fn every_unicode_cf_range_is_stripped() {
        for c in [
            '\u{0600}',
            '\u{0605}',
            '\u{06DD}',
            '\u{070F}',
            '\u{0890}',
            '\u{0891}',
            '\u{08E2}',
            '\u{180E}',
            '\u{2060}',
            '\u{2064}',
            '\u{206F}',
            '\u{FFF9}',
            '\u{FFFB}',
            '\u{110BD}',
            '\u{110CD}',
            '\u{13430}',
            '\u{1343F}',
            '\u{1BCA0}',
            '\u{1BCA3}',
            '\u{1D173}',
            '\u{1D17A}',
            '\u{E0001}',
            '\u{E0020}',
            '\u{E007F}',
        ] {
            assert_eq!(
                safe_attachment_name(&format!("a{c}b.txt")),
                "ab.txt",
                "{:?}",
                c
            );
            assert_eq!(
                risk(&format!("a.p{c}df.e{c}xe")),
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "exe".into()
                }
            );
        }
    }

    #[test]
    fn superscript_device_aliases_are_prefixed() {
        for n in [
            "COM\u{B9}",
            "COM\u{B2}.txt",
            "com\u{B3}",
            "LPT\u{B9}",
            "LPT\u{B2}.pdf",
            "lpt\u{B3}",
        ] {
            assert_eq!(safe_attachment_name(n), format!("_{n}"), "{n}");
        }
    }

    #[test]
    fn safe_names() {
        for n in [
            "photo.jpg",
            "doc.pdf",
            "notes.txt",
            "noext",
            "",
            ".gitignore",
            "exe",
            "archive.exe.txt",
            "file.",
            "a.pdf.zip",
        ] {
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
            Risk::DoubleExtension {
                shown: "pdf".into(),
                real: "exe".into()
            }
        );
        assert_eq!(
            risk("foto.jpg .scr"),
            Risk::DoubleExtension {
                shown: "jpg".into(),
                real: "scr".into()
            }
        );
        assert_eq!(
            risk("Foto.JPG   .SCR"),
            Risk::DoubleExtension {
                shown: "jpg".into(),
                real: "scr".into()
            }
        );
        assert_eq!(
            risk("a.docx.js"),
            Risk::DoubleExtension {
                shown: "docx".into(),
                real: "js".into()
            }
        );
    }

    #[test]
    fn two_dangerous_extensions_is_plain_dangerous() {
        assert_eq!(risk("setup.bat.exe"), Risk::Dangerous { ext: "exe".into() });
    }

    #[test]
    fn risk_sees_through_bidi_spoof() {
        assert_eq!(
            risk("invoice\u{202E}fdp.exe"),
            Risk::Dangerous { ext: "exe".into() }
        );
    }

    #[test]
    fn outcome_mapping() {
        assert_eq!(outcome_from_save(Ok(()), true), ScanOutcome::Clean);
        assert_eq!(
            outcome_from_save(Ok(()), false),
            ScanOutcome::Blocked(BlockReason::Antivirus)
        );
        assert_eq!(
            outcome_from_save(Err(HR_SECURITY_PROBLEM), true),
            ScanOutcome::Blocked(BlockReason::Policy)
        );
        assert_eq!(
            outcome_from_save(Err(HR_VIRUS_INFECTED), false),
            ScanOutcome::Blocked(BlockReason::Antivirus)
        );
        assert_eq!(
            outcome_from_save(Err(0x80004005u32 as i32), true),
            ScanOutcome::Blocked(BlockReason::Windows)
        );
        for (reason, code) in [
            (BlockReason::Antivirus, "antivirus"),
            (BlockReason::Policy, "policy"),
            (BlockReason::Windows, "windows"),
            (BlockReason::Unverified, "unverified"),
        ] {
            assert_eq!(reason.code(), code);
        }
    }

    #[cfg(windows)]
    #[test]
    fn client_guid_is_the_published_constant() {
        assert_eq!(
            format!("{:?}", MINDY_CLIENT_GUID).to_ascii_lowercase(),
            "6f1d2b4e-3a5c-4c7e-9b8d-4d1e2f3a5b6c"
        );
    }

    #[test]
    fn motw_content_format() {
        assert_eq!(mark_of_the_web_content(), "[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[test]
    fn normalize_source_url_falls_back_to_about_internet_for_non_web_hints() {
        assert_eq!(normalize_source_url(None), "about:internet");
        assert_eq!(normalize_source_url(Some("")), "about:internet");
        assert_eq!(normalize_source_url(Some("   ")), "about:internet");
        assert_eq!(normalize_source_url(Some("mail")), "about:internet");
        assert_eq!(
            normalize_source_url(Some("ABOUT:INTERNET")),
            "about:internet"
        );
        assert_eq!(
            normalize_source_url(Some("file:///C:/Users/a/test.eml")),
            "about:internet"
        );
        assert_eq!(
            normalize_source_url(Some("https://example.com/file.pdf")),
            "https://example.com/file.pdf"
        );
        assert_eq!(
            normalize_source_url(Some("  http://example.com/a  ")),
            "http://example.com/a"
        );
        assert_eq!(
            normalize_source_url(Some("https://example.com/has space")),
            "about:internet"
        );
        let huge = format!("https://example.com/{}", "a".repeat(MAX_SOURCE_URL_LEN));
        assert_eq!(normalize_source_url(Some(&huge)), "about:internet");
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

    #[cfg(windows)]
    #[test]
    fn scan_and_mark_accepts_eml_and_pdf_with_internet_zone() {
        let dir =
            std::env::temp_dir().join(format!("mindy-scan-and-mark-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cases: &[(&str, &[u8])] = &[
            (
                "message.eml",
                b"From: sender@example.com\r\nTo: user@example.com\r\nSubject: Hello\r\n\r\nPlain text body.\r\n",
            ),
            ("report.pdf", b"%PDF-1.4\n1 0 obj<<>>endobj\n%%EOF\n"),
        ];
        for (name, payload) in cases {
            let path = dir.join(name);
            std::fs::write(&path, payload).unwrap();
            let outcome = scan_and_mark(&path, Some("mail")).unwrap();
            assert_eq!(
                outcome,
                ScanOutcome::Clean,
                "{name} must not be blocked by Windows Attachment Manager policy"
            );
            assert_eq!(
                std::fs::read(&path).unwrap(),
                *payload,
                "{name} bytes must stay intact"
            );
            let mut stream = path.as_os_str().to_os_string();
            stream.push(":Zone.Identifier");
            let zone = std::fs::read_to_string(std::path::PathBuf::from(stream))
                .expect("Zone.Identifier stream must be written");
            assert!(
                zone.contains("ZoneId=3"),
                "{name} must be marked as Internet zone (ZoneId=3), got: {zone:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    #[test]
    fn portable_fallbacks_enforce_builtin_risk_and_avoid_zone_files() {
        assert_eq!(assess(""), Risk::Safe);
        assert_eq!(assess("."), Risk::Safe);
        assert_eq!(assess("report.pdf"), Risk::Safe);
        assert_eq!(
            assess("installer.exe"),
            Risk::Dangerous { ext: "exe".into() }
        );
        assert_eq!(
            assess("invoice\u{202E}fdp.exe"),
            Risk::Dangerous { ext: "exe".into() }
        );
        assert_eq!(
            assess("invoice.pdf.exe"),
            Risk::DoubleExtension {
                shown: "pdf".into(),
                real: "exe".into(),
            }
        );

        let dir = std::env::temp_dir().join(format!("mindy-motw-portable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["plain.pdf", "with spaces.docx", "año-ñandú.txt"] {
            let p = dir.join(name);
            let payload = b"immutable-payload-\x00\xff-end";
            std::fs::write(&p, payload).unwrap();
            assert_eq!(scan_and_mark(&p, Some("mail")).unwrap(), ScanOutcome::Clean);
            assert_eq!(scan_and_mark(&p, None).unwrap(), ScanOutcome::Clean);
            write_mark_of_the_web(&p).unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), payload);
            let mut stream = p.as_os_str().to_os_string();
            stream.push(":Zone.Identifier");
            assert!(!std::path::PathBuf::from(stream).exists());
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn amsi_outcome_classifies_clean_policy_and_malware() {
        for clean in [i32::MIN, -32_768, -1, 0, 1, 16_383, 20_480, 32_767] {
            assert_eq!(amsi_outcome(clean), ScanOutcome::Clean, "{clean}");
        }
        for policy in [16_384, 16_385, 18_000, 20_478, 20_479] {
            assert_eq!(
                amsi_outcome(policy),
                ScanOutcome::Blocked(BlockReason::Policy),
                "{policy}"
            );
        }
        for detected in [32_768, 32_769, 65_535, i32::MAX] {
            assert_eq!(
                amsi_outcome(detected),
                ScanOutcome::Blocked(BlockReason::Antivirus),
                "{detected}"
            );
        }
    }

    #[test]
    fn amsi_scan_of_empty_buffer_is_clean() {
        assert_eq!(
            scan_bytes_amsi("empty.txt", &[]).unwrap(),
            ScanOutcome::Clean
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn portable_amsi_scan_is_clean() {
        assert_eq!(
            scan_bytes_amsi("report.pdf", b"%PDF-1.7").unwrap(),
            ScanOutcome::Clean
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_risk_table_covers_linux_extensions_case_and_double_extensions() {
        let cases: &[(&str, Risk)] = &[
            ("deploy.sh", Risk::Dangerous { ext: "sh".into() }),
            ("DEPLOY.SH", Risk::Dangerous { ext: "sh".into() }),
            ("setup.bash", Risk::Dangerous { ext: "bash".into() }),
            ("Setup.Bash", Risk::Dangerous { ext: "bash".into() }),
            (
                "launcher.desktop",
                Risk::Dangerous {
                    ext: "desktop".into(),
                },
            ),
            (
                "Launcher.DESKTOP",
                Risk::Dangerous {
                    ext: "desktop".into(),
                },
            ),
            ("installer.run", Risk::Dangerous { ext: "run".into() }),
            ("INSTALLER.RUN", Risk::Dangerous { ext: "run".into() }),
            (
                "Mindy.AppImage",
                Risk::Dangerous {
                    ext: "appimage".into(),
                },
            ),
            (
                "mindy.appimage",
                Risk::Dangerous {
                    ext: "appimage".into(),
                },
            ),
            (
                "MINDY.APPIMAGE",
                Risk::Dangerous {
                    ext: "appimage".into(),
                },
            ),
            ("payload.bin", Risk::Dangerous { ext: "bin".into() }),
            ("PAYLOAD.BIN", Risk::Dangerous { ext: "bin".into() }),
            ("tool.jar", Risk::Dangerous { ext: "jar".into() }),
            ("Tool.JAR", Risk::Dangerous { ext: "jar".into() }),
            ("script.py", Risk::Dangerous { ext: "py".into() }),
            ("SCRIPT.PY", Risk::Dangerous { ext: "py".into() }),
            ("script.pl", Risk::Dangerous { ext: "pl".into() }),
            ("Script.PL", Risk::Dangerous { ext: "pl".into() }),
            (
                "invoice.pdf.sh",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "sh".into(),
                },
            ),
            (
                "invoice.pdf.bash",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "bash".into(),
                },
            ),
            (
                "invoice.pdf.desktop",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "desktop".into(),
                },
            ),
            (
                "invoice.pdf.run",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "run".into(),
                },
            ),
            (
                "invoice.pdf.AppImage",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "appimage".into(),
                },
            ),
            (
                "invoice.pdf.bin",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "bin".into(),
                },
            ),
            (
                "invoice.pdf.jar",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "jar".into(),
                },
            ),
            (
                "invoice.pdf.py",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "py".into(),
                },
            ),
            (
                "invoice.pdf.pl",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "pl".into(),
                },
            ),
            (
                "invoice\u{202E}fdp.AppImage",
                Risk::Dangerous {
                    ext: "appimage".into(),
                },
            ),
            ("report.pdf", Risk::Safe),
            ("notes.txt", Risk::Safe),
            ("photo.png", Risk::Safe),
            ("archive.tar.gz", Risk::Safe),
        ];

        for (name, expected) in cases {
            assert_eq!(assess(name), *expected, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_exec_bit_flags_executable_files_but_not_plain_files_or_dirs() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("mindy-exec-bit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // A directory has +x for traversal and must not be flagged as an executable file.
        assert!(!has_exec_bit(&dir));

        // Non-existent file with a safe name is Safe.
        let missing = dir.join("missing.txt");
        assert!(!has_exec_bit(&missing));
        assert_eq!(assess_path(&missing), Risk::Safe);

        // Plain regular file without exec bits is Safe.
        let plain = dir.join("notes.txt");
        std::fs::write(&plain, b"hello").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!has_exec_bit(&plain));
        assert_eq!(assess_path(&plain), Risk::Safe);

        // Any execute bit (user, group, other) flags a regular file as Risk::Executable.
        for mode in [0o744, 0o654, 0o645, 0o755] {
            std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(has_exec_bit(&plain), "mode {mode:#o}");
            assert_eq!(assess_path(&plain), Risk::Executable, "mode {mode:#o}");
        }

        // Dangerous extension still takes precedence over Risk::Executable.
        let script = dir.join("run.sh");
        std::fs::write(&script, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(has_exec_bit(&script));
        assert_eq!(assess_path(&script), Risk::Dangerous { ext: "sh".into() });

        let _ = std::fs::remove_dir_all(&dir);
    }
}
