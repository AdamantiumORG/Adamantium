use adamantium_ast::Span;
use adamantium_diagnostics::{Applicability, Edit, Suggestion};

fn suggestion(edits: Vec<Edit>) -> Suggestion {
    Suggestion {
        message: "repair source".into(),
        applicability: Applicability::MachineApplicable,
        edits,
    }
}

#[test]
fn applies_multiple_edits_against_original_byte_offsets() {
    let fix = suggestion(vec![
        Edit {
            span: Span { start: 0, end: 3 },
            replacement: "variable".into(),
        },
        Edit {
            span: Span::empty_at(10),
            replacement: ";".into(),
        },
    ]);
    assert_eq!(fix.apply("var a = 10").unwrap(), "variable a = 10;");
}

#[test]
fn rejects_conflicting_invalid_and_non_utf8_edits() {
    for edits in [
        vec![
            Edit {
                span: Span { start: 0, end: 2 },
                replacement: "".into(),
            },
            Edit {
                span: Span { start: 1, end: 3 },
                replacement: "".into(),
            },
        ],
        vec![Edit {
            span: Span::empty_at(1),
            replacement: "".into(),
        }],
        vec![Edit {
            span: Span { start: 4, end: 0 },
            replacement: "".into(),
        }],
        vec![Edit {
            span: Span::empty_at(99),
            replacement: "".into(),
        }],
        vec![
            Edit {
                span: Span::empty_at(0),
                replacement: "a".into(),
            },
            Edit {
                span: Span::empty_at(0),
                replacement: "b".into(),
            },
        ],
    ] {
        assert!(suggestion(edits).apply("éabc").is_err());
    }
}

#[test]
fn automatic_application_excludes_uncertain_suggestions() {
    let mut fix = suggestion(vec![Edit {
        span: Span::empty_at(1),
        replacement: ";".into(),
    }]);
    fix.applicability = Applicability::MaybeIncorrect;
    assert_eq!(
        adamantium_diagnostics::apply_machine_applicable("x", &[fix]).unwrap(),
        "x"
    );
}
