use super::{diagnostics::Position, tokens::Token};

pub(super) fn lex(source: &str) -> Result<Vec<(Token, Position)>, String> {
    let mut chars = SourceCursor {
        chars: source.chars().peekable(),
        offset: 0,
    };
    let (mut line, mut column) = (1, 1);
    let mut tokens = Vec::new();
    while let Some(c) = chars.next() {
        let mut position = Position {
            span: adamantium_ir::Span::empty_at((chars.offset - c.len_utf8()) as u32),
            module: 0,
            line,
            column,
            syntax_context: 0,
        };
        column += 1;
        if c == '\n' {
            line += 1;
            column = 1;
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            while chars.peek().is_some_and(|c| *c != '\n') {
                chars.next();
                column += 1;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            column += 1;
            loop {
                let c = chars
                    .next()
                    .ok_or_else(|| position.error("unterminated block comment; expected '*/'"))?;
                if c == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    column += 1;
                    break;
                }
            }
            continue;
        }
        let token = if c.is_ascii_alphabetic() || c == '_' {
            let mut word = c.to_string();
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                word.push(chars.next().unwrap());
                column += 1;
            }
            Token::Word(word)
        } else if c.is_ascii_digit() {
            let mut number = c.to_string();
            number_digits(&mut chars, &mut number, &mut column, position)?;
            if chars.peek() == Some(&'.')
                && chars.clone().nth(1).is_some_and(|c| c.is_ascii_digit())
            {
                number.push(chars.next().unwrap());
                column += 1;
                number_digits(&mut chars, &mut number, &mut column, position)?;
            }
            if chars.peek().is_some_and(|c| *c == 'e' || *c == 'E') {
                number.push(chars.next().unwrap());
                column += 1;
                if chars.peek().is_some_and(|c| *c == '+' || *c == '-') {
                    number.push(chars.next().unwrap());
                    column += 1;
                }
                if !chars.peek().is_some_and(char::is_ascii_digit) {
                    return Err(position.error("expected exponent digits"));
                }
                number_digits(&mut chars, &mut number, &mut column, position)?;
            }
            if chars.type_suffix_start() {
                number.push(chars.next().unwrap());
                column += 1;
                while chars
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    number.push(chars.next().unwrap());
                    column += 1;
                }
            }
            Token::Number(number)
        } else if c == '"' || c == '\'' {
            let delimiter = c;
            let mut value = String::new();
            loop {
                let c = chars
                    .next()
                    .ok_or_else(|| position.error("unterminated string"))?;
                column += 1;
                match c {
                    c if c == delimiter => break,
                    '\n' | '\r' => return Err(position.error("raw newline in string; use \\n")),
                    '\\' => {
                        let escaped = chars
                            .next()
                            .ok_or_else(|| position.error("unterminated escape"))?;
                        column += 1;
                        value.push(match escaped {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            '0' => '\0',
                            '\\' => '\\',
                            '"' => '"',
                            '\'' => '\'',
                            'u' => {
                                column += 1;
                                if chars.next() != Some('{') {
                                    return Err(position.error("expected '{' after Unicode escape"));
                                }
                                let mut digits = String::new();
                                loop {
                                    let c = chars.next().ok_or_else(|| {
                                        position.error("unterminated Unicode escape")
                                    })?;
                                    column += 1;
                                    if c == '}' {
                                        break;
                                    }
                                    if !c.is_ascii_hexdigit() || digits.len() == 6 {
                                        return Err(position.error("invalid Unicode escape"));
                                    }
                                    digits.push(c);
                                }
                                u32::from_str_radix(&digits, 16)
                                    .ok()
                                    .and_then(char::from_u32)
                                    .ok_or_else(|| position.error("invalid Unicode Scalar Value"))?
                            }
                            _ => return Err(position.error("unsupported string escape")),
                        });
                    }
                    _ => value.push(c),
                }
            }
            if delimiter == '\'' {
                let mut scalars = value.chars();
                let scalar = scalars.next().ok_or_else(|| {
                    position
                        .error("character literal must contain exactly one Unicode Scalar Value")
                })?;
                if scalars.next().is_some() {
                    return Err(position
                        .error("character literal must contain exactly one Unicode Scalar Value"));
                }
                Token::Char(scalar)
            } else {
                Token::String(value)
            }
        } else if "(){}.;=,:+-*/%^[]!<>|&$#".contains(c) {
            Token::Symbol(c)
        } else {
            return Err(position.error(format!("unexpected character {c:?}")));
        };
        position.span.end = chars.offset as u32;
        tokens.push((token, position));
    }
    tokens.push((
        Token::End,
        Position {
            span: adamantium_ir::Span::empty_at(source.len() as u32),
            module: 0,
            line,
            column,
            syntax_context: 0,
        },
    ));
    Ok(tokens)
}

fn number_digits(
    chars: &mut SourceCursor<'_>,
    number: &mut String,
    column: &mut usize,
    position: Position,
) -> Result<(), String> {
    while chars
        .peek()
        .is_some_and(|c| c.is_ascii_digit() || *c == '_')
    {
        if chars.type_suffix_start() {
            break;
        }
        let character = chars.next().unwrap();
        *column += 1;
        if character == '_' {
            if !number.ends_with(|c: char| c.is_ascii_digit())
                || !chars.peek().is_some_and(char::is_ascii_digit)
            {
                return Err(position.error("numeric separators must occur between digits"));
            }
        } else {
            number.push(character);
        }
    }
    Ok(())
}

#[derive(Clone)]
struct SourceCursor<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    offset: usize,
}

impl SourceCursor<'_> {
    fn peek(&mut self) -> Option<&char> {
        self.chars.peek()
    }

    fn type_suffix_start(&self) -> bool {
        let mut chars = self.chars.clone();
        chars.next() == Some('_')
            && chars
                .clone()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && !(matches!(chars.peek().copied(), Some('e' | 'E'))
                && chars.clone().nth(1).is_some_and(|c| c.is_ascii_digit()))
    }
}

impl Iterator for SourceCursor<'_> {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        let character = self.chars.next()?;
        self.offset += character.len_utf8();
        Some(character)
    }
}

#[cfg(test)]
mod span_tests {
    #[test]
    fn original_byte_spans_survive_unicode_tabs_and_escapes() {
        let source = "\tvar value = \"界\\n\";";
        let tokens = super::lex(source).unwrap();
        let span = tokens[3].1.span;
        assert_eq!(&source[span.start as usize..span.end as usize], "\"界\\n\"");
        assert_eq!(tokens[0].1.span.start, 1);
        assert_eq!(tokens.last().unwrap().1.span.start as usize, source.len());
    }
}
