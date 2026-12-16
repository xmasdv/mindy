//! Reads an import file and decodes its text (2.0 #230).
//!
//! The size is checked from the file's metadata before anything is read, and
//! the read itself is capped, so a file that grows after the check still stops
//! at the cap. Text is decoded from a byte order mark when there is one (UTF-8,
//! UTF-16 LE or BE). Otherwise it is strict UTF-8, and when that fails it is
//! Windows-1252, which maps every byte. [`decode_text`] reports which encoding
//! it used.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::vcard::MAX_INPUT_BYTES;
use crate::error::{AppError, AppResult};

/// Largest import file read, in bytes: the cap the vCard reader enforces.
pub const MAX_IMPORT_FILE_BYTES: usize = MAX_INPUT_BYTES;

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const UTF16_LE_BOM: &[u8] = &[0xFF, 0xFE];
const UTF16_BE_BOM: &[u8] = &[0xFE, 0xFF];

/// Windows-1252 for bytes 0x80 to 0x9F. The five unassigned bytes map to the C1
/// control characters of the same value, as the WHATWG decoder does. Bytes
/// 0x00 to 0x7F and 0xA0 to 0xFF are the same in Windows-1252 and Unicode.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// The encoding [`decode_text`] used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

impl TextEncoding {
    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
        }
    }
}

/// Decoded text and the encoding it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub encoding: TextEncoding,
}

/// Reads `path` when it is at most [`MAX_IMPORT_FILE_BYTES`] long. A larger
/// file is refused from its metadata, before any of it is read.
pub fn read_bounded(path: &Path) -> AppResult<Vec<u8>> {
    let size = std::fs::metadata(path).map_err(unreadable)?.len();
    if size > MAX_IMPORT_FILE_BYTES as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(unreadable)?
        .take(MAX_IMPORT_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() > MAX_IMPORT_FILE_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Decodes the whole file. Never fails: Windows-1252 accepts every byte.
pub fn decode_text(bytes: &[u8]) -> Decoded {
    if let Some(rest) = bytes.strip_prefix(UTF8_BOM) {
        return match std::str::from_utf8(rest) {
            Ok(text) => Decoded {
                text: text.to_string(),
                encoding: TextEncoding::Utf8Bom,
            },
            Err(_) => windows_1252(rest),
        };
    }
    if let Some(rest) = bytes.strip_prefix(UTF16_LE_BOM) {
        return decode_utf16(rest, true, TextEncoding::Utf16Le);
    }
    if let Some(rest) = bytes.strip_prefix(UTF16_BE_BOM) {
        return decode_utf16(rest, false, TextEncoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Decoded {
            text: text.to_string(),
            encoding: TextEncoding::Utf8,
        },
        Err(_) => windows_1252(bytes),
    }
}

/// Decodes bytes that a vCard declares with `CHARSET`, or that declare nothing.
/// The Latin-1 and Windows-1252 names use the Windows-1252 table. Any other
/// name, and no name, means strict UTF-8 with a Windows-1252 fallback.
pub fn decode_declared(bytes: &[u8], charset: Option<&str>) -> String {
    // A real charset name is short; a huge one would be re-uppercased per run.
    let charset = charset
        .filter(|name| name.len() <= 32)
        .map(|name| name.trim().to_ascii_uppercase());
    match charset.as_deref() {
        Some("ISO-8859-1" | "ISO8859-1" | "LATIN1" | "WINDOWS-1252" | "CP1252") => {
            windows_1252_text(bytes)
        }
        _ => utf8_or_windows_1252(bytes),
    }
}

/// The OS error text is not kept in the message: it can name the user's paths.
fn unreadable(_error: std::io::Error) -> AppError {
    AppError::Invalid("the file could not be read".into())
}

fn too_large() -> AppError {
    AppError::TooLarge("the file is over 20 MB".into())
}

fn decode_utf16(bytes: &[u8], little_endian: bool, encoding: TextEncoding) -> Decoded {
    let (pairs, rest) = bytes.as_chunks::<2>();
    let odd_byte = !rest.is_empty();
    let units = pairs.iter().map(|&pair| {
        if little_endian {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    });
    let mut text: String = char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if odd_byte {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    Decoded { text, encoding }
}

fn windows_1252(bytes: &[u8]) -> Decoded {
    Decoded {
        text: windows_1252_text(bytes),
        encoding: TextEncoding::Windows1252,
    }
}

fn utf8_or_windows_1252(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => windows_1252_text(bytes),
    }
}

fn windows_1252_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| cp1252(byte)).collect()
}

fn cp1252(byte: u8) -> char {
    match byte {
        0x80..=0x9F => CP1252_HIGH[usize::from(byte - 0x80)],
        other => char::from(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::vcard;

    /// A fresh temporary directory per test (the shared test helper removes it on drop).
    struct Scratch(crate::test_support::TempDir);

    impl Scratch {
        fn new(_name: &str) -> Self {
            Self(crate::test_support::TempDir::new())
        }

        fn file(&self) -> std::path::PathBuf {
            self.0.0.join("import.vcf")
        }
    }

    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ana María\r\nUID:card-1\r\nEMAIL:ana@example.com\r\nEND:VCARD\r\n";

    fn utf16_le(text: &str) -> Vec<u8> {
        let mut bytes = UTF16_LE_BOM.to_vec();
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    fn utf16_be(text: &str) -> Vec<u8> {
        let mut bytes = UTF16_BE_BOM.to_vec();
        bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        bytes
    }

    /// Display name and email of every kept card, the part that must not
    /// depend on the encoding.
    fn summary(text: &str) -> Vec<(String, Vec<String>)> {
        vcard::parse(text)
            .unwrap()
            .candidates
            .into_iter()
            .map(|candidate| {
                let emails: Vec<String> = candidate
                    .contact
                    .emails
                    .into_iter()
                    .map(|email| email.value)
                    .collect();
                (candidate.contact.display_name, emails)
            })
            .collect()
    }

    #[test]
    fn utf16_le_bom_decodes_to_the_same_candidates_as_utf8() {
        let utf8 = decode_text(CARD.as_bytes());
        let utf16 = decode_text(&utf16_le(CARD));
        assert_eq!(utf16.encoding, TextEncoding::Utf16Le);
        assert_eq!(utf16.text, utf8.text);
        assert_eq!(summary(&utf16.text), summary(&utf8.text));
        assert_eq!(summary(&utf16.text)[0].0, "Ana María");
    }

    #[test]
    fn utf16_be_bom_decodes_to_the_same_candidates_as_utf8() {
        let decoded = decode_text(&utf16_be(CARD));
        assert_eq!(decoded.encoding, TextEncoding::Utf16Be);
        assert_eq!(summary(&decoded.text), summary(CARD));
    }

    #[test]
    fn utf16_odd_trailing_byte_is_replaced_not_fatal() {
        let decoded = decode_text(&[0xFF, 0xFE, b'A', 0x00, b'B']);
        assert_eq!(decoded.encoding, TextEncoding::Utf16Le);
        assert_eq!(decoded.text, "A\u{FFFD}");
    }

    #[test]
    fn utf8_bom_is_stripped_and_reported() {
        let mut bytes = UTF8_BOM.to_vec();
        bytes.extend_from_slice(CARD.as_bytes());
        let decoded = decode_text(&bytes);
        assert_eq!(decoded.encoding, TextEncoding::Utf8Bom);
        assert!(decoded.text.starts_with("BEGIN:VCARD"));
        assert_eq!(decoded.text, CARD);
    }

    #[test]
    fn utf8_without_bom_is_reported_as_utf8() {
        let decoded = decode_text("Ana é €".as_bytes());
        assert_eq!(decoded.encoding, TextEncoding::Utf8);
        assert_eq!(decoded.text, "Ana é €");
    }

    #[test]
    fn windows_1252_bytes_decode_to_typographic_characters() {
        // "café €" with curly quotes around x and y.
        let bytes = [
            b'c', b'a', b'f', 0xE9, b' ', 0x80, b' ', 0x93, b'x', 0x94, b' ', 0x91, b'y', 0x92,
        ];
        let decoded = decode_text(&bytes);
        assert_eq!(decoded.encoding, TextEncoding::Windows1252);
        assert_eq!(decoded.text, "café € \u{201C}x\u{201D} \u{2018}y\u{2019}");
    }

    #[test]
    fn every_high_windows_1252_byte_maps_as_the_table_says() {
        let high: Vec<u8> = (0x80..=0x9F).collect();
        let text = windows_1252_text(&high);
        assert_eq!(text.chars().count(), 32);
        assert_eq!(text.chars().next(), Some('\u{20AC}'));
        assert_eq!(text.chars().nth(0x99 - 0x80), Some('\u{2122}'));
        assert_eq!(text.chars().nth(0x9F - 0x80), Some('\u{0178}'));
        // 0xA0 to 0xFF are the same code points in Unicode.
        let latin: Vec<u8> = (0xA0..=0xFF).collect();
        let expected: String = latin.iter().map(|&b| char::from(b)).collect();
        assert_eq!(windows_1252_text(&latin), expected);
    }

    #[test]
    fn invalid_utf8_without_bom_falls_back_to_windows_1252() {
        let decoded = decode_text(b"Jos\xE9 \x80");
        assert_eq!(decoded.encoding, TextEncoding::Windows1252);
        assert_eq!(decoded.text, "José €");
    }

    #[test]
    fn utf8_bom_with_invalid_rest_falls_back_to_windows_1252() {
        let decoded = decode_text(&[0xEF, 0xBB, 0xBF, 0xE9]);
        assert_eq!(decoded.encoding, TextEncoding::Windows1252);
        assert_eq!(decoded.text, "é");
    }

    #[test]
    fn declared_charset_selects_the_table() {
        assert_eq!(decode_declared(&[0xE9], Some("ISO-8859-1")), "é");
        assert_eq!(decode_declared(&[0x80], Some("windows-1252")), "€");
        // Declared Latin-1, so the UTF-8 bytes are read as two Latin-1 characters.
        assert_eq!(decode_declared(&[0xC3, 0xA9], Some("ISO-8859-1")), "Ã©");
        assert_eq!(decode_declared(&[0xC3, 0xA9], None), "é");
        assert_eq!(decode_declared(&[0xC3, 0xA9], Some("UTF-8")), "é");
        assert_eq!(decode_declared(&[0xE9], Some("Shift_JIS")), "é");
    }

    #[test]
    fn read_bounded_reads_a_small_file() {
        let scratch = Scratch::new("small");
        std::fs::write(scratch.file(), CARD).unwrap();
        assert_eq!(read_bounded(&scratch.file()).unwrap(), CARD.as_bytes());
    }

    #[test]
    fn oversize_file_is_refused_before_it_is_read() {
        let scratch = Scratch::new("oversize");
        let file = std::fs::File::create(scratch.file()).unwrap();
        // Sparse: no data is written, only the length is set.
        file.set_len(MAX_IMPORT_FILE_BYTES as u64 + 1).unwrap();
        drop(file);
        assert!(matches!(
            read_bounded(&scratch.file()),
            Err(AppError::TooLarge(_))
        ));
    }

    #[test]
    fn missing_file_is_an_invalid_input_not_a_panic() {
        let scratch = Scratch::new("missing");
        assert!(matches!(
            read_bounded(&scratch.file()),
            Err(AppError::Invalid(_))
        ));
    }
}
