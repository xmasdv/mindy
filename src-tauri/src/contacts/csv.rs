//! A bounded RFC 4180 CSV reader for the import (2.0 #230). Pure: no I/O.
//!
//! A quoted field may hold the delimiter, line breaks and doubled quotes. A
//! quote that opens a field and is never closed takes the rest of the input,
//! as most spreadsheets do. Blank lines are not records. Caps refuse the whole
//! input with `AppError::TooLarge` before anything is kept: rows, columns and
//! the size of one cell.

use crate::error::{AppError, AppResult};

/// Most data rows (the header is not counted).
pub const MAX_ROWS: usize = 20_000;
/// Most columns in one row.
pub const MAX_COLUMNS: usize = 200;
/// Largest cell, in bytes.
pub const MAX_CELL_BYTES: usize = 64 * 1024;

/// The delimiters the sniffer chooses between, in tie-break order.
const DELIMITERS: [u8; 3] = [b',', b';', b'\t'];

/// One record: its 1-based physical line and its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub line: u32,
    pub cells: Vec<String>,
}

impl Record {
    /// The cell at `column`, or `""` when the row is shorter than the header.
    pub fn cell(&self, column: Option<usize>) -> &str {
        column
            .and_then(|i| self.cells.get(i))
            .map_or("", String::as_str)
    }
}

/// The header cells and the data rows that follow them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Record>,
}

/// The delimiter that splits the header line the most, outside quotes. Comma
/// wins ties and is the default when no candidate appears.
pub fn sniff_delimiter(text: &str) -> u8 {
    let head = text.lines().next().unwrap_or("");
    let mut best = (DELIMITERS[0], 0usize);
    for delimiter in DELIMITERS {
        let count = unquoted_count(head, char::from(delimiter));
        if count > best.1 {
            best = (delimiter, count);
        }
    }
    best.0
}

fn unquoted_count(line: &str, delimiter: char) -> usize {
    let mut quoted = false;
    let mut count = 0;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c == delimiter && !quoted => count += 1,
            _ => {}
        }
    }
    count
}

/// Reads the whole text with `delimiter`. The first record is the header.
pub fn parse(text: &str, delimiter: u8) -> AppResult<Table> {
    let delimiter = char::from(delimiter);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut records: Vec<Record> = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut line = 1u32;
    let mut start = 1u32;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    push(&mut cell, '"')?;
                }
                '"' => quoted = false,
                '\r' if chars.peek() == Some(&'\n') => {}
                '\n' => {
                    line += 1;
                    push(&mut cell, c)?;
                }
                _ => push(&mut cell, c)?,
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == delimiter => finish_cell(&mut cell, &mut cells)?,
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    continue;
                }
                end_record(&mut records, &mut cells, &mut cell, start)?;
                line += 1;
                start = line;
            }
            _ => push(&mut cell, c)?,
        }
    }
    if !cells.is_empty() || !cell.is_empty() {
        end_record(&mut records, &mut cells, &mut cell, start)?;
    }
    let mut records = records.into_iter();
    let header = records.next().map(|r| r.cells).unwrap_or_default();
    Ok(Table {
        header,
        rows: records.collect(),
    })
}

fn push(cell: &mut String, c: char) -> AppResult<()> {
    if cell.len() + c.len_utf8() > MAX_CELL_BYTES {
        return Err(too_large("a cell in the file is over 64 KB"));
    }
    cell.push(c);
    Ok(())
}

fn finish_cell(cell: &mut String, cells: &mut Vec<String>) -> AppResult<()> {
    if cells.len() >= MAX_COLUMNS {
        return Err(too_large("a row in the file has more than 200 columns"));
    }
    cells.push(std::mem::take(cell));
    Ok(())
}

fn end_record(
    records: &mut Vec<Record>,
    cells: &mut Vec<String>,
    cell: &mut String,
    line: u32,
) -> AppResult<()> {
    finish_cell(cell, cells)?;
    // A blank line is not a record.
    if cells.len() == 1 && cells[0].is_empty() {
        cells.clear();
        return Ok(());
    }
    // The header is the first record, so the cap is the header plus the rows.
    if records.len() > MAX_ROWS {
        return Err(too_large("the file has more than 20,000 rows"));
    }
    records.push(Record {
        line,
        cells: std::mem::take(cells),
    });
    Ok(())
}

fn too_large(message: &str) -> AppError {
    AppError::TooLarge(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, delimiter: u8) -> Vec<Vec<String>> {
        let table = parse(text, delimiter).expect("parses");
        let mut all = vec![table.header];
        all.extend(table.rows.into_iter().map(|r| r.cells));
        all
    }

    #[test]
    fn quoted_fields_keep_delimiters_quotes_and_line_breaks() {
        let text = "a,b\r\n\"x, y\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",z\r\n";
        let all = rows(text, b',');
        assert_eq!(all[1], vec!["x, y", "say \"hi\""]);
        assert_eq!(all[2], vec!["two\nlines", "z"]);
    }

    #[test]
    fn crlf_lf_and_blank_lines_are_handled() {
        let all = rows("a,b\n1,2\n\n3,4", b',');
        assert_eq!(all.len(), 3);
        assert_eq!(all[2], vec!["3", "4"]);
    }

    #[test]
    fn the_line_number_of_each_record_is_its_first_physical_line() {
        let table = parse("h\n\"a\nb\"\nc\n", b',').expect("parses");
        let lines: Vec<u32> = table.rows.iter().map(|r| r.line).collect();
        assert_eq!(lines, vec![2, 4]);
    }

    #[test]
    fn a_bom_is_not_part_of_the_first_header_name() {
        let table = parse("\u{feff}First Name,Last Name\n", b',').expect("parses");
        assert_eq!(table.header[0], "First Name");
    }

    #[test]
    fn the_sniffer_prefers_the_delimiter_of_the_header_line() {
        assert_eq!(sniff_delimiter("Nombre;Correo;Empresa\n"), b';');
        assert_eq!(sniff_delimiter("First Name\tLast Name\n"), b'\t');
        assert_eq!(sniff_delimiter("First Name,Last Name\n"), b',');
        assert_eq!(sniff_delimiter("single\n"), b',');
    }

    #[test]
    fn delimiters_inside_quotes_do_not_count_for_the_sniffer() {
        assert_eq!(sniff_delimiter("\"a,b,c\";d\n"), b';');
    }

    #[test]
    fn a_short_row_reads_missing_cells_as_empty() {
        let table = parse("a,b,c\n1\n", b',').expect("parses");
        assert_eq!(table.rows[0].cell(Some(2)), "");
        assert_eq!(table.rows[0].cell(None), "");
    }

    #[test]
    fn an_unterminated_quote_takes_the_rest_of_the_input() {
        let all = rows("a,b\n\"open,1\n2,3\n", b',');
        assert_eq!(all[1], vec!["open,1\n2,3\n"]);
    }

    #[test]
    fn a_cell_over_the_size_cap_refuses_the_file() {
        let big = format!("a\n\"{}\"\n", "x".repeat(MAX_CELL_BYTES + 1));
        assert!(matches!(parse(&big, b','), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn a_row_over_the_column_cap_refuses_the_file() {
        let header = vec!["c"; MAX_COLUMNS + 1].join(",");
        assert!(matches!(parse(&header, b','), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn more_rows_than_the_cap_refuses_the_file() {
        let text = "a\n".repeat(MAX_ROWS + 2);
        assert!(matches!(parse(&text, b','), Err(AppError::TooLarge(_))));
        let at_cap = "a\n".repeat(MAX_ROWS + 1);
        assert!(parse(&at_cap, b',').is_ok());
    }
}
