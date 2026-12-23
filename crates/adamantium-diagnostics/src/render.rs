use crate::{Diagnostic, Label, Severity, Suggestion};
use std::{collections::HashMap, fmt::Write};
use unicode_width::UnicodeWidthStr;

/// Borrows the source and indexes its lines once for a batch of diagnostics.
pub struct Renderer<'a> {
    path: &'a str,
    source: &'a str,
    line_starts: Vec<usize>,
    color: bool,
}

impl<'a> Renderer<'a> {
    pub fn new(path: &'a str, source: &'a str, color: bool) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(source.match_indices('\n').map(|(offset, _)| offset + 1));
        Self {
            path,
            source,
            line_starts,
            color,
        }
    }

    pub fn render(&self, diagnostic: &Diagnostic) -> String {
        let (level, color) = match diagnostic.severity {
            Severity::Error => ("error", 31),
            Severity::Warning => ("warning", 33),
            Severity::Note => ("note", 36),
            Severity::Help => ("help", 36),
        };
        let mut output = self.paint(
            &format!("{level}[{}]: {}", diagnostic.code, diagnostic.message),
            color,
        );
        self.label(&mut output, &diagnostic.primary, '^', color);
        for label in &diagnostic.secondary {
            self.label(&mut output, label, '-', color);
        }
        for note in &diagnostic.notes {
            write!(output, "\n   = note: {note}").unwrap();
        }
        if let Some(help) = &diagnostic.help {
            write!(
                output,
                "\n{}",
                self.paint(&format!("   = help: {help}"), 36)
            )
            .unwrap();
        }
        for suggestion in &diagnostic.suggestions {
            self.suggestion(&mut output, suggestion);
        }
        output
    }

    /// One versioned JSON record with byte spans and zero-based UTF-16 ranges.
    pub fn render_json(&self, diagnostic: &Diagnostic) -> String {
        use serde_json::json;
        let label = |label: &Label| {
            json!({
                "span": { "start": label.span.start, "end": label.span.end },
                "range": self.json_range(label.span),
                "message": label.message,
            })
        };
        json!({
            "type": "diagnostic",
            "version": 1,
            "file": self.path,
            "severity": match diagnostic.severity {
                Severity::Error => "error", Severity::Warning => "warning",
                Severity::Note => "note", Severity::Help => "help",
            },
            "code": diagnostic.code,
            "message": diagnostic.message,
            "stage": format!("{:?}", diagnostic.stage),
            "primary": label(&diagnostic.primary),
            "secondary": diagnostic.secondary.iter().map(label).collect::<Vec<_>>(),
            "notes": diagnostic.notes,
            "help": diagnostic.help,
            "suggestions": diagnostic.suggestions.iter().map(|suggestion| json!({
                "message": suggestion.message,
                "applicability": format!("{:?}", suggestion.applicability),
                "edits": suggestion.edits.iter().map(|edit| json!({
                    "span": { "start": edit.span.start, "end": edit.span.end },
                    "range": self.json_range(edit.span),
                    "replacement": edit.replacement,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
        .to_string()
    }

    fn json_range(&self, span: adamantium_ast::Span) -> serde_json::Value {
        let position = |offset: u32| {
            let mut offset = (offset as usize).min(self.source.len());
            while !self.source.is_char_boundary(offset) {
                offset -= 1;
            }
            let line = self.line_index(offset);
            serde_json::json!({"line": line, "character": self.source[self.line_starts[line]..offset].encode_utf16().count()})
        };
        serde_json::json!({"start": position(span.start), "end": position(span.end)})
    }

    fn paint(&self, text: &str, color: u8) -> String {
        if self.color {
            format!("\x1b[{color}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    fn line_index(&self, offset: usize) -> usize {
        self.line_starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1)
    }

    fn label(&self, output: &mut String, label: &Label, marker: char, color: u8) {
        let start = label.span.start as usize;
        let end = label.span.end as usize;
        if self.source.get(start..end).is_none() {
            return;
        }
        let first = self.line_index(start);
        let last = self.line_index(
            if end > start && self.source.as_bytes().get(end - 1) == Some(&b'\n') {
                end - 1
            } else {
                end
            },
        );
        let column = display(&self.source[self.line_starts[first]..start]).width();
        write!(
            output,
            "\n  --> {}:{}:{}\n   |",
            self.path,
            first + 1,
            column + 1
        )
        .unwrap();
        for index in first..=last {
            let line_start = self.line_starts[index];
            let line_end = self
                .line_starts
                .get(index + 1)
                .map_or(self.source.len(), |next| next - 1);
            let text = self.source[line_start..line_end].trim_end_matches('\r');
            let marked_start = start.max(line_start).min(line_start + text.len());
            let marked_end = end.min(line_start + text.len()).max(marked_start);
            let prefix = display(&self.source[line_start..marked_start]).width();
            let width = display(&self.source[line_start..marked_end])
                .width()
                .saturating_sub(prefix)
                .max(1);
            write!(
                output,
                "\n{:>3} | {}\n   | {}{}",
                index + 1,
                display(text),
                " ".repeat(prefix),
                self.paint(&marker.to_string().repeat(width), color)
            )
            .unwrap();
            if index == last
                && let Some(message) = &label.message
            {
                write!(output, " {message}").unwrap();
            }
        }
    }

    fn suggestion(&self, output: &mut String, suggestion: &Suggestion) {
        write!(
            output,
            "\n{}",
            self.paint(
                &format!(
                    "   = help: {} [{:?}]",
                    suggestion.message, suggestion.applicability
                ),
                36
            )
        )
        .unwrap();
        let (original, fixed) = match suggestion.preview(self.source) {
            Ok(preview) => preview,
            Err(reason) => {
                write!(
                    output,
                    "\n   = note: cannot display invalid suggestion: {reason}"
                )
                .unwrap();
                return;
            }
        };
        let old = original.lines().collect::<Vec<_>>();
        let new = fixed.lines().collect::<Vec<_>>();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        output.push_str("\n   |");
        let removed = &old[prefix..old.len() - suffix];
        let added = &new[prefix..new.len() - suffix];
        let old_positions = line_positions(removed);
        let new_positions = line_positions(added);
        let (mut old_index, mut new_index) = (0, 0);
        while old_index < removed.len() && new_index < added.len() {
            if removed[old_index] == added[new_index] {
                write!(output, "\n     {}", display(removed[old_index])).unwrap();
                old_index += 1;
                new_index += 1;
                continue;
            }
            let old_match = next_line(&old_positions, added[new_index], old_index);
            let new_match = next_line(&new_positions, removed[old_index], new_index);
            match (old_match, new_match) {
                (Some(next), other)
                    if other.is_none_or(|new| next - old_index <= new - new_index) =>
                {
                    for line in &removed[old_index..next] {
                        self.diff_line(output, line, '-', 31);
                    }
                    old_index = next;
                }
                (_, Some(next)) => {
                    for line in &added[new_index..next] {
                        self.diff_line(output, line, '+', 32);
                    }
                    new_index = next;
                }
                _ => {
                    self.diff_line(output, removed[old_index], '-', 31);
                    self.diff_line(output, added[new_index], '+', 32);
                    old_index += 1;
                    new_index += 1;
                }
            }
        }
        for line in &removed[old_index..] {
            self.diff_line(output, line, '-', 31);
        }
        for line in &added[new_index..] {
            self.diff_line(output, line, '+', 32);
        }
    }

    fn diff_line(&self, output: &mut String, line: &str, marker: char, color: u8) {
        write!(
            output,
            "\n{}",
            self.paint(&format!("   {marker} {}", display(line)), color)
        )
        .unwrap();
    }
}

fn display(text: &str) -> String {
    let mut expanded = String::new();
    let mut column = 0;
    let mut segment_start = 0;
    for character in text.chars() {
        if character == '\t' {
            column += expanded[segment_start..].width();
            let spaces = 4 - column % 4;
            expanded.push_str(&" ".repeat(spaces));
            column += spaces;
            segment_start = expanded.len();
        } else if character.is_control() {
            // Source must not be able to inject terminal escape sequences.
            expanded.push('�');
        } else {
            expanded.push(character);
        }
    }
    expanded
}

fn line_positions<'a>(lines: &[&'a str]) -> HashMap<&'a str, Vec<usize>> {
    let mut positions = HashMap::<_, Vec<_>>::new();
    for (index, line) in lines.iter().enumerate() {
        positions.entry(*line).or_default().push(index);
    }
    positions
}

fn next_line(positions: &HashMap<&str, Vec<usize>>, line: &str, start: usize) -> Option<usize> {
    let indices = positions.get(line)?;
    indices
        .get(indices.partition_point(|index| *index < start))
        .copied()
}
