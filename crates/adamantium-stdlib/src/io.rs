//! UTF-8 console input and flushed output.
use crate::{Error, Result};
use std::io::{BufRead, Write};

/// Read one line from standard input. EOF returns an empty string.
pub fn read_line() -> Result<String> {
    read_line_from(&mut std::io::stdin().lock())
}

/// Read a UTF-8 line, removing LF or CRLF and preserving other whitespace.
pub fn read_line_from(reader: &mut impl BufRead) -> Result<String> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| Error::new("io.read_line", e))?;
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Ok(line)
}

/// Write text to standard output and flush it.
pub fn write(text: &str) -> Result<()> {
    write_to(&mut std::io::stdout().lock(), text, false)
}

/// Write text followed by CRLF, matching the language's print.newline.
pub fn writeln(text: &str) -> Result<()> {
    write_to(&mut std::io::stdout().lock(), text, true)
}

/// Write text to a stream, optionally adding CRLF, then flush.
pub fn write_to(writer: &mut impl Write, text: &str, newline: bool) -> Result<()> {
    writer
        .write_all(text.as_bytes())
        .and_then(|_| {
            if newline {
                writer.write_all(b"\r\n")
            } else {
                Ok(())
            }
        })
        .and_then(|_| writer.flush())
        .map_err(|e| Error::new("io.write", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_lines_unicode_whitespace_and_eof() {
        let mut reader = &"  Żółw  \r\n\nlast\r".as_bytes()[..];
        for expected in ["  Żółw  ", "", "last\r", ""] {
            assert_eq!(read_line_from(&mut reader).unwrap(), expected);
        }
    }
    #[test]
    fn rejects_invalid_utf8_and_reports_io_errors() {
        assert_eq!(
            read_line_from(&mut &b"\xff\n"[..]).unwrap_err().operation,
            "io.read_line"
        );
        assert_eq!(write_to(&mut std::io::sink(), "hello", true), Ok(()));
        assert_eq!(
            write_to(&mut &mut [0u8; 0][..], "x", false)
                .unwrap_err()
                .operation,
            "io.write"
        );
        let mut bytes = Vec::new();
        write_to(&mut bytes, "Żółw", true).unwrap();
        assert_eq!(bytes, "Żółw\r\n".as_bytes());
    }
}
