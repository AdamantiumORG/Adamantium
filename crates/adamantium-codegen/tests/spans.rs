use adamantium_ir::{Instruction, Program, Span, SpannedInstruction};

#[test]
fn keeps_instruction_spans_next_to_emitted_assembly() {
    let source_span = Span { start: 8, end: 14 };
    let program = Program {
        span: Span { start: 0, end: 14 },
        instructions: vec![SpannedInstruction {
            instruction: Instruction::Return,
            span: source_span,
        }],
    };

    let emitted = adamantium_codegen::emit_program_with_spans(&program);
    assert_eq!(emitted.assembly, "ret\n");
    assert_eq!(emitted.instruction_spans, vec![source_span]);
}

#[test]
fn spanned_and_unspanned_emitters_preserve_instruction_order() {
    let instructions = vec![
        adamantium_ir::integer(-7),
        Instruction::Return,
        adamantium_ir::integer(42),
        Instruction::Return,
    ];
    let spans = (0..4)
        .map(|start| Span {
            start,
            end: start + 1,
        })
        .collect::<Vec<_>>();
    let program = Program {
        span: Span { start: 0, end: 4 },
        instructions: instructions
            .iter()
            .cloned()
            .zip(spans.iter().copied())
            .map(|(instruction, span)| SpannedInstruction { instruction, span })
            .collect(),
    };
    let expected = "mov rax, -7\nret\nmov rax, 42\nret\n";
    assert_eq!(adamantium_codegen::emit(&instructions), expected);
    assert_eq!(adamantium_codegen::emit_program(&program), expected);
    let emitted = adamantium_codegen::emit_program_with_spans(&program);
    assert_eq!(emitted.assembly, expected);
    assert_eq!(emitted.instruction_spans, spans);
    assert_eq!(adamantium_codegen::emit(&[]), "");
    assert_eq!(adamantium_codegen::emit_program(&Program::default()), "");
}
