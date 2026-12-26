use super::*;

impl Generator {
    pub(super) fn if_statement(
        &mut self,
        condition: &Expression,
        yes: &[Instruction],
        no: &[Instruction],
        function: &Function,
    ) {
        let else_label = self.label("else");
        let end = self.label("if_end");
        self.expression(condition);
        self.emit(format!("    test rax, rax\n    jz {else_label}"));
        self.owned_block(yes, function);
        self.emit(format!("    jmp {end}\n{else_label}:"));
        self.owned_block(no, function);
        self.emit(format!("{end}:"));
    }

    pub(super) fn conditional_loop(
        &mut self,
        condition: &Expression,
        body: &[Instruction],
        function: &Function,
        until: bool,
    ) {
        let start = self.label("condition");
        let end = self.label("loop_end");
        self.loop_stack.push((start.clone(), end.clone()));
        self.emit(format!("{start}:\n    call ad_gc_collect"));
        let condition_owner = self.owned_enter();
        self.expression(condition);
        if condition_owner.is_some() {
            let condition_value = self.save();
            self.owned_leave_checked(condition_owner);
            self.load(condition_value);
        }
        let jump = if until { "jnz" } else { "jz" };
        self.emit(format!("    test rax, rax\n    {jump} {end}"));
        let owner = self.owned_enter();
        self.owned_loops.push(owner);
        self.instructions(body, function);
        self.owned_leave_checked(owner);
        self.owned_loops.pop();
        self.emit(format!("    jmp {start}\n{end}:"));
        self.loop_stack.pop();
    }

    pub(super) fn unconditional_loop(&mut self, body: &[Instruction], function: &Function) {
        let start = self.label("loop");
        let end = self.label("loop_end");
        self.loop_stack.push((start.clone(), end.clone()));
        self.emit(format!("{start}:\n    call ad_gc_collect"));
        let owner = self.owned_enter();
        self.owned_loops.push(owner);
        self.instructions(body, function);
        self.owned_leave_checked(owner);
        self.owned_loops.pop();
        self.emit(format!("    jmp {start}\n{end}:"));
        self.loop_stack.pop();
    }

    pub(super) fn range_loop(
        &mut self,
        slot: usize,
        start_value: &Expression,
        end_value: &Expression,
        body: &[Instruction],
        function: &Function,
        endpoint: adamantium_ir::typed::RangeEnd,
    ) {
        self.expression(start_value);
        self.store(slot);
        let end_operand = if let Kind::Constant(value) = end_value.kind
            && i32::try_from(value.lo as i64).is_ok()
        {
            // x86-64 cmp immediates are sign-extended from 32 bits.
            (value.lo as i64).to_string()
        } else {
            self.expression(end_value);
            let end_slot = self.save();
            memory(end_slot, 0)
        };
        let condition = self.label("for_condition");
        let increment = self.label("for_increment");
        let end = self.label("loop_end");
        self.loop_stack.push((increment.clone(), end.clone()));
        let inclusive = endpoint == adamantium_ir::typed::RangeEnd::Inclusive;
        let exit = match (start_value.ty.unsigned(), inclusive) {
            (true, false) => "jae",
            (true, true) => "ja",
            (false, false) => "jge",
            (false, true) => "jg",
        };
        self.emit(format!(
            "{condition}:\n    mov rax, {}\n    cmp rax, {}\n    {exit} {end}",
            memory(slot, 0),
            end_operand
        ));
        let owner = self.owned_enter();
        self.owned_loops.push(owner);
        self.instructions(body, function);
        self.owned_leave_checked(owner);
        self.owned_loops.pop();
        self.emit(format!("{increment}:"));
        if inclusive {
            // The immutable iterator is bounded by the endpoint. Stop before
            // incrementing its maximum, including u64::MAX and i64::MAX.
            self.emit(format!(
                "    mov rax, {}\n    cmp rax, {}\n    je {end}",
                memory(slot, 0),
                end_operand
            ));
        }
        self.emit(format!(
            "    inc qword {}\n    jmp {condition}\n{end}:",
            memory(slot, 0)
        ));
        self.loop_stack.pop();
    }

    pub(super) fn collection_loop(
        &mut self,
        slot: usize,
        collection: &Expression,
        body: &[Instruction],
        function: &Function,
    ) {
        let Type::List(inner) = collection.ty else {
            unreachable!("typed for-each collection must be a List")
        };
        let element_ty = Type::from_id(inner).expect("checked List element type");
        self.expression(collection);
        let list = self.save();
        self.emit("    xor eax, eax\n    xor edx, edx");
        let index = self.save();
        let condition = self.label("for_each_condition");
        let increment = self.label("for_each_increment");
        let end = self.label("loop_end");
        self.loop_stack.push((increment.clone(), end.clone()));
        self.emit(format!("{condition}:\n    call ad_gc_collect"));
        self.load(index);
        self.emit(format!("    cmp rax, {}\n    jae {end}", memory(list, 8)));
        let owner = self.owned_enter();
        self.owned_loops.push(owner);
        if element_ty == Type::Char {
            self.evaluate(15, Type::Char, collection.ty, &[list, index]);
        } else {
            self.load(list);
            self.emit("    mov r11, rax");
            self.load(index);
            self.emit(
                "    shl rax, 4\n    add r11, rax\n    mov rax, [r11]\n    mov rdx, [r11 + 8]",
            );
        }
        self.clone_class(element_ty);
        self.store(slot);
        self.instructions(body, function);
        self.owned_leave_checked(owner);
        self.owned_loops.pop();
        self.emit(format!(
            "{increment}:\n    mov rax, {}\n    inc rax\n    xor edx, edx",
            memory(index, 0)
        ));
        self.store(index);
        self.emit(format!("    jmp {condition}\n{end}:"));
        self.loop_stack.pop();
    }

    pub(super) fn match_statement(
        &mut self,
        value: &Expression,
        arms: &[adamantium_ir::typed::MatchBranch<Type, crate::types::Value>],
        fallback: Option<&[Instruction]>,
        function: &Function,
    ) {
        self.expression(value);
        let matched_value = self.save();
        let end = self.label("match_end");
        for (pattern, body) in arms {
            let next = self.label("match_next");
            self.expression(pattern);
            let pattern = self.save();
            self.evaluate(7, value.ty, value.ty, &[matched_value, pattern]);
            self.emit(format!("    test rax, rax\n    jz {next}"));
            self.owned_block(body, function);
            self.emit(format!("    jmp {end}\n{next}:"));
        }
        if let Some(body) = fallback {
            self.owned_block(body, function);
        }
        self.emit(format!("{end}:"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continue_only_benchmark_has_no_runtime_work_inside_the_loop() {
        let source = r#"fun main() { print.newline("Counting"); for _ in 0..1_000_000 { continue; } print.newline("Done"); }"#;
        let program = crate::typed::check(&crate::syntax::parse(source).unwrap()).unwrap();
        let assembly = assembly_entry(&program, "main", false);
        let loop_lines = assembly
            .lines()
            .skip_while(|line| !line.starts_with("ad_for_condition_"))
            .take_while(|line| !line.starts_with("ad_loop_end_"));
        for line in loop_lines {
            assert!(
                !line.contains("call ") && !line.contains("ad_clear_temps_"),
                "{line}"
            );
        }
    }

    #[test]
    fn scalar_range_branches_need_no_collection() {
        let source = "fun main() { for i in 0..4 { if i==1 { continue; } for j in 0..4 { if j==2 { break; } } } }";
        let program = crate::typed::check(&crate::syntax::parse(source).unwrap()).unwrap();
        let assembly = assembly_entry(&program, "main", false);
        assert!(
            !assembly.contains("call ad_linux_gc_collect")
                && !assembly.contains("call ad_gc_collect")
        );
    }

    #[test]
    fn integer_ranges_need_no_evaluator_or_collection_safepoints() {
        for ty in ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"] {
            for endpoint in ["..", "..="] {
                let source =
                    format!("fun main() {{ for i in 0:{ty}{endpoint}3:{ty} {{ continue; }} }}");
                let program = crate::typed::check(&crate::syntax::parse(&source).unwrap()).unwrap();
                for optimize in [false, true] {
                    let assembly = assembly_entry(&program, "main", optimize);
                    let body = assembly.split("ad_fun_main:").nth(1).unwrap();
                    assert!(
                        body.contains("cmp rax, 3"),
                        "constant endpoint needs no temporary: {body}"
                    );
                    assert!(
                        !body.contains("call ad_linux_evaluate")
                            && !body.contains("call ad_evaluate"),
                        "{ty} {endpoint}: {body}"
                    );
                    assert!(
                        !body.contains("call ad_linux_gc_collect")
                            && !body.contains("call ad_gc_collect"),
                        "{body}"
                    );
                }
            }
        }
    }
}
