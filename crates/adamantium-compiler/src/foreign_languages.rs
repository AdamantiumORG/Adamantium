//! Conservative token rules for foreign declarations. These are learning hints,
//! never automatic migrations: signatures and bodies may need further changes.
use adamantium_diagnostics::{Applicability, Diagnostic, Edit, Severity, Stage, Suggestion};
use adamantium_lexer::{Keyword, Span, Token, TokenKind};

#[derive(Clone, Copy)]
enum Context {
    Binding,
    Function,
    Visibility,
}

struct Rule {
    spelling: &'static str,
    replacement: &'static str,
    context: Context,
}

struct Language {
    name: &'static str,
    rules: &'static [Rule],
}

macro_rules! rule {
    ($spelling:literal, $replacement:literal, $context:ident) => {
        Rule {
            spelling: $spelling,
            replacement: $replacement,
            context: Context::$context,
        }
    };
}

// Keep language inventories separate; overlapping spellings produce one hint
// listing every applicable origin rather than competing edits at one span.
const LANGUAGES: &[Language] = &[
    Language {
        name: "Rust",
        rules: &[rule!("let", "var", Binding), rule!("fn", "fun", Function)],
    },
    Language {
        name: "Python",
        rules: &[rule!("def", "fun", Function)],
    },
    Language {
        name: "Java",
        rules: &[
            rule!("public", "pub", Visibility),
            rule!("private", "priv", Visibility),
        ],
    },
    Language {
        name: "JavaScript",
        rules: &[
            rule!("let", "var", Binding),
            rule!("const", "var static", Binding),
            rule!("function", "fun", Function),
        ],
    },
    Language {
        name: "TypeScript",
        rules: &[
            rule!("let", "var", Binding),
            rule!("const", "var static", Binding),
            rule!("function", "fun", Function),
        ],
    },
    Language {
        name: "Go",
        rules: &[rule!("func", "fun", Function)],
    },
    Language {
        name: "C++",
        rules: &[rule!("auto", "var", Binding)],
    },
    Language {
        name: "Lua",
        rules: &[
            rule!("local", "var", Binding),
            rule!("function", "fun", Function),
        ],
    },
    Language {
        name: "Zig",
        rules: &[
            rule!("const", "var static", Binding),
            rule!("fn", "fun", Function),
        ],
    },
];

pub(crate) fn enrich(source: &str, tokens: &[Token], diagnostics: &mut Vec<Diagnostic>) {
    for (index, token) in tokens.iter().enumerate() {
        // Keywords already accepted by Adamantium must never be reinterpreted.
        if !declaration_start(tokens, index) {
            continue;
        }
        let spelling = &source[token.span.start as usize..token.span.end as usize];
        if token.kind != TokenKind::Identifier {
            if spelling == "let"
                && let Some(diagnostic) = pattern_hint(source, tokens, index, spelling)
            {
                attach(diagnostics, diagnostic);
            }
            continue;
        }
        if let Some(diagnostic) = pattern_hint(source, tokens, index, spelling) {
            attach(diagnostics, diagnostic);
            continue;
        }
        let matches = LANGUAGES
            .iter()
            .filter_map(|language| {
                language
                    .rules
                    .iter()
                    .find(|rule| {
                        rule.spelling == spelling && matches_context(rule.context, tokens, index)
                    })
                    .map(|rule| (language.name, rule))
            })
            .collect::<Vec<_>>();
        let Some((_, rule)) = matches.first() else {
            continue;
        };
        let suggestion = Suggestion {
            message: format!(
                "Adamantium uses `{}` instead of `{spelling}` here; review the remaining declaration syntax",
                rule.replacement
            ),
            applicability: Applicability::MaybeIncorrect,
            edits: vec![Edit {
                span: token.span,
                replacement: rule.replacement.into(),
            }],
        };
        let note = format!(
            "possible {} declaration",
            matches
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" / ")
        );
        attach(
            diagnostics,
            Diagnostic::at_stage(
                Stage::Parsing,
                Severity::Error,
                "E114",
                format!("`{spelling}` is not an Adamantium declaration keyword"),
                token.span,
            )
            .with_note(note)
            .with_suggestion(suggestion),
        );
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span().start, diagnostic.span().end));
}

fn declaration_start(tokens: &[Token], index: usize) -> bool {
    index == 0
        || matches!(
            tokens[index - 1].kind,
            TokenKind::LeftBrace
                | TokenKind::RightBrace
                | TokenKind::Semicolon
                | TokenKind::Keyword(Keyword::Public | Keyword::Private)
        )
}

fn matches_context(context: Context, tokens: &[Token], index: usize) -> bool {
    let next = tokens.get(index + 1).map(|token| &token.kind);
    let after = tokens.get(index + 2).map(|token| &token.kind);
    match context {
        Context::Binding => {
            next == Some(&TokenKind::Identifier) && after == Some(&TokenKind::Equals)
        }
        Context::Function => {
            next == Some(&TokenKind::Identifier) && after == Some(&TokenKind::LeftParen)
        }
        Context::Visibility => matches!(
            next,
            Some(TokenKind::Keyword(
                Keyword::Class | Keyword::Fun | Keyword::Variable
            ))
        ),
    }
}

fn attach(diagnostics: &mut Vec<Diagnostic>, diagnostic: Diagnostic) {
    if let Some(existing) = diagnostics
        .iter_mut()
        .find(|d| d.span().start == diagnostic.span().start)
    {
        existing
            .suggestions
            .extend(diagnostic.suggestions.iter().cloned());
        existing.notes.extend(diagnostic.notes.iter().cloned());
    } else {
        diagnostics.push(diagnostic);
    }
}

fn pattern_hint(
    source: &str,
    tokens: &[Token],
    index: usize,
    spelling: &str,
) -> Option<Diagnostic> {
    let tail = &tokens[index..];
    let token = &tail[0];
    let second = tail.get(1)?;
    let second_text = &source[second.span.start as usize..second.span.end as usize];
    let compound = match (spelling, second_text) {
        ("let", "mut")
            if tail.get(2)?.kind == TokenKind::Identifier
                && tail.get(3)?.kind == TokenKind::Equals =>
        {
            Some((
                "Rust mutable bindings use `let mut`; Adamantium bindings are changeable by default",
                "use `var` and remove the redundant `mut` modifier",
                "var",
                "",
            ))
        }
        ("local", "function")
            if tail.get(2)?.kind == TokenKind::Identifier
                && tail.get(3)?.kind == TokenKind::LeftParen =>
        {
            Some((
                "Lua local functions use `local function`; Adamantium functions are private by default",
                "declare a private function with `fun`",
                "",
                "fun",
            ))
        }
        _ => None,
    };
    if let Some((message, explanation, first_replacement, second_replacement)) = compound {
        return Some(
            Diagnostic::at_stage(Stage::Parsing, Severity::Error, "E114", message, token.span)
                .with_suggestion(Suggestion {
                    message: explanation.into(),
                    applicability: Applicability::MaybeIncorrect,
                    edits: vec![
                        Edit {
                            span: token.span,
                            replacement: first_replacement.into(),
                        },
                        Edit {
                            span: second.span,
                            replacement: second_replacement.into(),
                        },
                    ],
                }),
        );
    }
    if tail.get(1)?.kind == TokenKind::Colon && tail.get(2)?.kind == TokenKind::Equals {
        let colon = tail[1].span;
        let equals = tail[2].span;
        if colon.end != equals.start {
            return None;
        }
        return Some(
            Diagnostic::at_stage(
                Stage::Parsing,
                Severity::Error,
                "E114",
                "Go short declarations use `:=`; Adamantium declares bindings with `var`",
                colon.cover(equals),
            )
            .with_suggestion(Suggestion {
                message: "declare the binding with `var` and assign with `=`".into(),
                applicability: Applicability::MaybeIncorrect,
                edits: vec![
                    Edit {
                        span: Span::empty_at(token.span.start),
                        replacement: "var ".into(),
                    },
                    Edit {
                        span: colon,
                        replacement: String::new(),
                    },
                ],
            }),
        );
    }
    if spelling != "println"
        || tail.get(1)?.kind != TokenKind::Bang
        || tail.get(2)?.kind != TokenKind::LeftParen
        || tail.get(4)?.kind != TokenKind::RightParen
        || tail.get(5)?.kind != TokenKind::Semicolon
    {
        return None;
    }
    let TokenKind::StringLiteral(text) = &tail.get(3)?.kind else {
        return None;
    };
    // Rust formatting/captures and escape grammars are not print.newline semantics.
    let literal = &source[tail[3].span.start as usize..tail[3].span.end as usize];
    if text.contains(['{', '}']) || literal.contains('\\') {
        return None;
    }
    let span = token.span.cover(tail[1].span);
    Some(
        Diagnostic::at_stage(
            Stage::Parsing,
            Severity::Error,
            "E114",
            "Rust printing macros are not supported in Adamantium",
            span,
        )
        .with_suggestion(Suggestion {
            message: "Adamantium prints a line with `print.newline()`".into(),
            applicability: Applicability::MaybeIncorrect,
            edits: vec![
                Edit {
                    span: token.span,
                    replacement: "print.newline".into(),
                },
                Edit {
                    span: tail[1].span,
                    replacement: String::new(),
                },
            ],
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enriches_existing_errors_at_the_same_location_without_duplicate_errors() {
        let source = "auto count = 10;";
        let tokens = adamantium_lexer::lex(source).unwrap();
        let mut diagnostics = vec![Diagnostic::at_stage(
            Stage::Parsing,
            Severity::Error,
            "E110",
            "expected declaration",
            Span::empty_at(0),
        )];
        enrich(source, &tokens, &mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "E110");
        assert_eq!(diagnostics[0].suggestions.len(), 1);
        assert_eq!(
            diagnostics[0].suggestions[0].apply(source).unwrap(),
            "var count = 10;"
        );
    }
}
