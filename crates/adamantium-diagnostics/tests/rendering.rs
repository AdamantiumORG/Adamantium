use adamantium_ast::Span;
use adamantium_diagnostics::{Applicability, Diagnostic, Edit, Renderer, Suggestion};

#[test]
fn renders_exact_insertion_diff_and_location() {
    let diagnostic =
        Diagnostic::error("E111", "expected `;`", Span::empty_at(10)).with_suggestion(Suggestion {
            message: "add a semicolon".into(),
            applicability: Applicability::MachineApplicable,
            edits: vec![Edit {
                span: Span::empty_at(10),
                replacement: ";".into(),
            }],
        });
    assert_eq!(
        Renderer::new("main.ad", "var a = 10", false).render(&diagnostic),
        "error[E111]: expected `;`\n  --> main.ad:1:11\n   |\n  1 | var a = 10\n   |           ^\n   = help: add a semicolon [MachineApplicable]\n   |\n   - var a = 10\n   + var a = 10;"
    );
    let colored = Renderer::new("main.ad", "var a = 10", true).render(&diagnostic);
    assert!(colored.contains("\x1b[31m   - var a = 10\x1b[0m"));
    assert!(colored.contains("\x1b[32m   + var a = 10;\x1b[0m"));
}

#[test]
fn renders_each_line_of_a_multiline_label_with_expanded_tabs() {
    let diagnostic = Diagnostic::error("E100", "bad expression", Span { start: 1, end: 9 });
    let rendered = Renderer::new("main.ad", "\téx\nnext", false).render(&diagnostic);
    assert!(rendered.contains("1 |     éx\n   |     ^^"), "{rendered}");
    assert!(rendered.contains("2 | next\n   | ^^^^"), "{rendered}");
}

#[test]
fn renders_secondary_labels_notes_warning_and_help() {
    let mut diagnostic = Diagnostic::error("W001", "unreachable code", Span { start: 3, end: 4 })
        .with_secondary(Span { start: 0, end: 1 }, "terminates here")
        .with_note("execution has already returned")
        .with_help("remove this code");
    diagnostic.severity = adamantium_diagnostics::Severity::Warning;
    let rendered = Renderer::new("a.ad", "x; y;", true).render(&diagnostic);
    assert!(rendered.contains("\x1b[33mwarning[W001]"));
    assert!(
        Renderer::new("a.ad", "x; y;", false)
            .render(&diagnostic)
            .contains("- terminates here")
    );
    assert!(rendered.contains("note: execution has already returned"));
    assert!(rendered.contains("\x1b[36m   = help: remove this code"));
}

#[test]
fn aligns_wide_and_combining_unicode_by_terminal_cells() {
    let source = "界界e\u{301}x";
    let diagnostic = Diagnostic::error("E100", "bad", Span { start: 9, end: 10 });
    let rendered = Renderer::new("a.ad", source, false).render(&diagnostic);
    assert!(rendered.contains("a.ad:1:6"), "{rendered}");
    assert!(rendered.contains("   |      ^"), "{rendered}");
}

#[test]
fn suggestion_diffs_escape_source_terminal_controls() {
    let source = "var a = 1 //\x1b[2J";
    let diagnostic =
        Diagnostic::error("E111", "expected `;`", Span::empty_at(9)).with_suggestion(Suggestion {
            message: "add a semicolon".into(),
            applicability: Applicability::MachineApplicable,
            edits: vec![Edit {
                span: Span::empty_at(9),
                replacement: ";".into(),
            }],
        });
    assert!(
        !Renderer::new("a.ad", source, false)
            .render(&diagnostic)
            .contains('\x1b')
    );
}

#[test]
fn multiline_edit_diffs_keep_unchanged_context_uncolored() {
    let source = "old\nkeep\nold\n";
    let diagnostic = Diagnostic::error("E100", "replace expressions", Span { start: 0, end: 3 })
        .with_suggestion(Suggestion {
            message: "replace both expressions".into(),
            applicability: Applicability::MaybeIncorrect,
            edits: vec![
                Edit {
                    span: Span { start: 0, end: 3 },
                    replacement: "new".into(),
                },
                Edit {
                    span: Span { start: 9, end: 12 },
                    replacement: "new".into(),
                },
            ],
        });
    let rendered = Renderer::new("a.ad", source, true).render(&diagnostic);
    assert!(rendered.contains("\n     keep\n"), "{rendered}");
    assert_eq!(rendered.matches("\x1b[32m   + new\x1b[0m").count(), 2);
}

#[test]
fn crlf_suggestion_previews_do_not_display_carriage_returns() {
    let source = "var a=1\r\n";
    let diagnostic =
        Diagnostic::error("E111", "expected `;`", Span::empty_at(7)).with_suggestion(Suggestion {
            message: "add a semicolon".into(),
            applicability: Applicability::MachineApplicable,
            edits: vec![Edit {
                span: Span::empty_at(7),
                replacement: ";".into(),
            }],
        });
    let rendered = Renderer::new("a.ad", source, false).render(&diagnostic);
    assert!(
        rendered.ends_with("   - var a=1\n   + var a=1;"),
        "{rendered}"
    );
}

#[test]
fn multiline_insertions_preserve_unaligned_context_without_color() {
    let source = "old\nkeep\nold\n";
    let diagnostic = Diagnostic::error("E100", "replace expressions", Span { start: 0, end: 3 })
        .with_suggestion(Suggestion {
            message: "replace expressions".into(),
            applicability: Applicability::MaybeIncorrect,
            edits: vec![
                Edit {
                    span: Span { start: 0, end: 3 },
                    replacement: "new\nmore".into(),
                },
                Edit {
                    span: Span { start: 9, end: 12 },
                    replacement: "new".into(),
                },
            ],
        });
    let rendered = Renderer::new("a.ad", source, true).render(&diagnostic);
    assert!(rendered.contains("\n     keep\n"), "{rendered}");
}

#[test]
fn tabs_after_joined_emoji_use_the_cluster_display_width() {
    let source = "👩‍💻\tx";
    let diagnostic = Diagnostic::error("E100", "bad", Span { start: 12, end: 13 });
    let rendered = Renderer::new("a.ad", source, false).render(&diagnostic);
    assert!(rendered.contains("a.ad:1:5"), "{rendered}");
    assert!(rendered.contains("   |     ^"), "{rendered}");
}

#[test]
fn json_preserves_unicode_multiline_ranges_labels_notes_and_edits() {
    let source = "😀x\n\ty";
    let diagnostic = Diagnostic::error("E111", "quote \" and newline\n", Span { start: 4, end: 8 })
        .with_secondary(Span { start: 0, end: 4 }, "origin")
        .with_note("note")
        .with_help("help")
        .with_suggestion(Suggestion {
            message: "insert".into(),
            applicability: Applicability::MachineApplicable,
            edits: vec![Edit {
                span: Span::empty_at(4),
                replacement: ";".into(),
            }],
        });
    let rendered = Renderer::new("main.ad", source, true).render_json(&diagnostic);
    assert!(!rendered.contains('\n'));
    let report: serde_json::Value = serde_json::from_str(&rendered).unwrap();
    assert_eq!(report["type"], "diagnostic");
    assert_eq!(report["version"], 1);
    assert_eq!(
        report["primary"]["range"]["start"],
        serde_json::json!({"line":0,"character":2})
    );
    assert_eq!(
        report["primary"]["range"]["end"],
        serde_json::json!({"line":1,"character":2})
    );
    assert_eq!(report["secondary"][0]["message"], "origin");
    assert_eq!(report["notes"][0], "note");
    assert_eq!(report["help"], "help");
    assert_eq!(report["suggestions"][0]["edits"][0]["replacement"], ";");
    assert_eq!(
        report["suggestions"][0]["applicability"],
        "MachineApplicable"
    );
}
