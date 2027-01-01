use super::*;

impl Generator {
    pub(super) fn unary_operation(&mut self, expr: &Expression, value: &Expression) {
        let mark = self.next_slot;
        self.expression(value);
        let slot = self.save();
        let operation = if matches!(expr.kind, Kind::Negate(_)) {
            4
        } else {
            5
        };
        self.evaluate(operation, expr.ty, value.ty, &[slot]);
        self.next_slot = mark;
    }

    pub(super) fn logical_not(&mut self, value: &Expression) {
        self.expression(value);
        self.emit("    test rax, rax\n    sete al\n    movzx eax, al\n    xor edx, edx");
    }

    pub(super) fn value_test(&mut self, test: adamantium_ir::typed::ValueTest, value: &Expression) {
        use adamantium_ir::typed::ValueTest;
        self.expression(value);
        let absent = self.label("value_absent");
        let done = self.label("value_test_done");
        let mut ty = value.ty;
        loop {
            match ty {
                Type::None => {
                    self.emit("    xor eax, eax");
                    break;
                }
                Type::Optional(inner) => {
                    self.emit(format!("    test rdx, rdx\n    jz {absent}"));
                    if test == ValueTest::Present {
                        self.emit("    mov eax, 1");
                        break;
                    }
                    ty = Type::from_id(inner).expect("checked optional type");
                    if ty.wide_optional_value() {
                        self.emit("    mov r11, rax\n    mov rax, [r11]\n    mov rdx, [r11 + 8]");
                    }
                }
                Type::Bool if test == ValueTest::Truthy => {
                    self.emit("    test rax, rax\n    setne al\n    movzx eax, al");
                    break;
                }
                _ => {
                    self.emit("    mov eax, 1");
                    break;
                }
            }
        }
        self.emit(format!(
            "    jmp {done}\n{absent}:\n    xor eax, eax\n{done}:\n    xor edx, edx"
        ));
    }

    pub(super) fn logical_operation(
        &mut self,
        operator: LogicalOperator,
        left: &Expression,
        right: &Expression,
    ) {
        let skip = self.label("logical_skip");
        let end = self.label("logical_end");
        self.expression(left);
        self.emit("    test rax, rax");
        match operator {
            LogicalOperator::And => self.emit(format!("    jz {skip}")),
            LogicalOperator::Or => self.emit(format!("    jnz {skip}")),
        }
        self.expression(right);
        self.emit(format!(
            "    jmp {end}\n{skip}:\n    mov eax, {}\n    xor edx, edx\n{end}:",
            u8::from(matches!(operator, LogicalOperator::Or))
        ));
    }

    pub(super) fn binary_operation(
        &mut self,
        operator: Operator,
        result_type: Type,
        left: &Expression,
        right: &Expression,
    ) {
        let mark = self.next_slot;
        self.expression(left);
        let left = self.save();
        self.expression(right);
        let right = self.save();
        let operation = match operator {
            Operator::Add => 0,
            Operator::Subtract => 1,
            Operator::Multiply => 2,
            Operator::Divide => 3,
            Operator::Remainder => 13,
            Operator::Power => 23,
        };
        self.evaluate(operation, result_type, result_type, &[left, right]);
        self.next_slot = mark;
    }

    pub(super) fn comparison(
        &mut self,
        comparison: Comparison,
        left: &Expression,
        right: &Expression,
    ) {
        let mark = self.next_slot;
        self.expression(left);
        let left_slot = self.save();
        self.expression(right);
        let right_slot = self.save();
        let operation = match comparison {
            Comparison::Equal => 7,
            Comparison::NotEqual => 8,
            Comparison::Less => 9,
            Comparison::LessEqual => 10,
            Comparison::Greater => 11,
            Comparison::GreaterEqual => 12,
        };
        self.evaluate(operation, left.ty, left.ty, &[left_slot, right_slot]);
        self.next_slot = mark;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_addition_and_comparison_have_native_paths_at_every_level() {
        for ty in ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"] {
            let source =
                format!("fun main(a:{ty}, b:{ty}) {{ print.newline(a+b); print.newline(a<b); }}");
            let program = crate::typed::check(&crate::syntax::parse(&source).unwrap()).unwrap();
            for optimize in [false, true] {
                let assembly = assembly_entry(&program, "main", optimize);
                assert!(
                    assembly.contains("ad_arithmetic_slow_"),
                    "{ty}: missing checked native addition"
                );
                assert!(
                    assembly.contains(if ty.starts_with('u') {
                        "setb al"
                    } else {
                        "setl al"
                    }),
                    "{ty}: missing native comparison"
                );
            }
        }
    }

    #[test]
    fn range_induction_uses_bounded_native_increment() {
        let constant = |lo| Expression {
            ty: Type::I32,
            kind: Kind::Constant(crate::types::Value { lo, hi: 0 }),
        };
        let program = Program {
            functions: vec![Function {
                name: "main".into(),
                parameters: 0,
                result: None,
                types: vec![Type::I32],
                parameter_names: vec![],
                instructions: vec![Instruction::For(
                    0,
                    constant(0),
                    constant(3),
                    vec![],
                    adamantium_ir::typed::RangeEnd::Exclusive,
                )],
            }],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: Default::default(),
        };
        let assembly = assembly_entry(&program, "main", true);
        assert!(!assembly.contains("call ad_linux_evaluate"));
        assert!(assembly.contains("jge ad_loop_end_"));
    }

    #[test]
    fn optimized_remainder_uses_native_division_with_runtime_error_fallback() {
        let source = "fun main(value:int) { print.newline(value%3); print.newline(value/3); }";
        let parsed = crate::syntax::parse_modules(&[(String::new(), source.into())]).unwrap();
        let program = crate::typed::check(&parsed).unwrap();
        let assembly = assembly_entry(&program, "main", true);
        assert!(assembly.contains("idiv ecx"));
        assert!(assembly.contains("jz ad_arithmetic_slow_"));
        assert!(!assembly_entry(&program, "main", false).contains("idiv ecx"));
    }

    #[test]
    fn optimized_i32_arithmetic_uses_checked_native_instruction() {
        let program = Program {
            functions: vec![Function {
                name: "main".into(),
                parameters: 1,
                result: None,
                types: vec![Type::I32],
                parameter_names: vec!["value".into()],
                instructions: vec![Instruction::Print(
                    Expression {
                        ty: Type::I32,
                        kind: Kind::Binary(
                            Operator::Add,
                            Box::new(Expression {
                                ty: Type::I32,
                                kind: Kind::Variable(0),
                            }),
                            Box::new(Expression {
                                ty: Type::I32,
                                kind: Kind::Constant(crate::types::Value { lo: 1, hi: 0 }),
                            }),
                        ),
                    },
                    true,
                )],
            }],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: Default::default(),
        };
        let optimized = assembly_entry(&program, "main", true);
        assert!(optimized.contains("jo ad_arithmetic_slow_"));
        assert!(optimized.contains("movsxd rax, eax"));
        assert!(assembly_entry(&program, "main", false).contains("ad_arithmetic_slow_"));
    }
}
