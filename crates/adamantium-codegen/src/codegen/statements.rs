use super::*;

impl Generator {
    pub(super) fn instructions(&mut self, instructions: &[Instruction], function: &Function) {
        for instruction in instructions {
            let mark = self.next_slot;
            match instruction {
                Instruction::Noop => (),
                Instruction::Assign(slot, value) => {
                    self.expression(value);
                    self.clone_expression(value);
                    self.store_owned(*slot);
                }
                Instruction::Disconnect(destination, source) => {
                    self.load(*source);
                    self.store(*destination);
                    if self.ownership {
                        self.emit(format!("    lea rcx, {}\n    mov edx, {}\n    call ad_owned_capture_value", memory(*source, 0), function.types[*source].id()));
                    }
                }
                Instruction::Move(destination, source) => {
                    self.load(*source);
                    self.store_owned(*destination);
                    self.emit("    xor eax, eax\n    xor edx, edx");
                    self.store(*source);
                }
                Instruction::Release(slot) => {
                    self.emit("    xor eax, eax\n    xor edx, edx");
                    self.store_owned(*slot);
                }
                Instruction::Remove(object, hook) => {
                    if let Some(hook) = hook.as_deref().filter(|_| !(self.ownership && matches!(object.kind, Kind::Variable(slot) if self.borrowed_class_roots.contains(&slot)))) {
                        self.expression(object);
                        let receiver = self.save();
                        if self.ownership {
                            self.load(receiver);
                            self.emit("    mov rcx, rax\n    call ad_owned_remove");
                            let error = self.error_target().to_owned();
                            self.emit(format!(
                                "    call ad_has_error\n    test eax, eax\n    jnz {error}"
                            ));
                        } else {
                            self.call_saved(hook, &[receiver]);
                        }
                    }
                }
                Instruction::Clamp(slot, low, high) => {
                    self.expression(low);
                    let low = self.save();
                    self.expression(high);
                    let high = self.save();
                    self.evaluate(
                        6,
                        function.types[*slot],
                        function.types[*slot],
                        &[*slot, low, high],
                    );
                    self.store(*slot);
                }
                Instruction::Print(value, newline) => {
                    if let Type::Class(id) = value.ty {
                        self.print_class(value, id, *newline);
                    } else {
                        self.expression(value);
                        self.print_loaded(value.ty, *newline);
                    }
                }
                Instruction::Message(message, panic, line) => {
                    self.expression(message);
                    let message = self.save();
                    self.emit(format!(
                        "    lea rcx, {}\n    mov edx, {}\n    mov r8d, {}\n    call ad_message",
                        memory(message, 0),
                        line,
                        u8::from(*panic)
                    ));
                    if *panic {
                        let error = self.error_target().to_string();
                        self.emit(format!("    jmp {error}"));
                    }
                }
                Instruction::Call(expr) => self.expression(expr),
                Instruction::Exit(code) => {
                    if let Some(code) = code {
                        self.expression(code);
                        self.emit("    mov ecx, eax");
                    } else {
                        self.emit("    xor ecx, ecx");
                    }
                    self.emit("    call ad_exit");
                }
                Instruction::SetField(object, index, value, hook) => {
                    self.set_class_field(object, *index, value, hook.as_deref());
                }
                Instruction::SetIndex(list, index, value, line) => {
                    let characters = list.ty == Type::List(Type::CHAR_ID);
                    let independent = crate::typed::aom::independent_element_base(list, &self.replaceable_lists, &self.independent_field_owners);
                    self.expression(list);
                    let list = self.save();
                    self.expression(index);
                    let index = self.save();
                    let ty = value.ty;
                    self.expression(value);
                    self.clone_expression(value);
                    let value = self.save();
                    self.emit_list_bounds(list, index, *line);
                    if characters {
                        self.evaluate_at(18, Type::List(Type::CHAR_ID), Type::List(Type::CHAR_ID), &[list, index, value], *line);
                    } else if self.ownership && crate::typed::aom::scopes::heap(ty) {
                        self.load(list);
                        self.emit("    mov rcx, rax");
                        self.load(index);
                        self.emit(format!("    mov rdx, rax\n    lea r8, {}\n    mov r9d, {}\n    call {}", memory(value, 0), ty.id(), if independent { "ad_owned_field_store" } else { "ad_owned_heap_field_store" }));
                        if !independent {
                            let error = self.error_target().to_owned();
                            self.emit(format!("    test eax, eax\n    jnz {error}"));
                        }
                    } else {
                    self.load(list);
                    self.emit("    mov r11, rax");
                    self.load(index);
                    self.emit("    shl rax, 4\n    add r11, rax");
                    self.load(value);
                    self.emit("    mov [r11], rax\n    mov [r11 + 8], rdx");
                    }
                }
                Instruction::If(condition, yes, no) => {
                    self.if_statement(condition, yes, no, function)
                }
                Instruction::While(condition, body) => {
                    self.conditional_loop(condition, body, function, false)
                }
                Instruction::Until(condition, body) => {
                    self.conditional_loop(condition, body, function, true)
                }
                Instruction::Loop(body) => self.unconditional_loop(body, function),
                Instruction::For(slot, start, end, body, endpoint) => {
                    self.range_loop(*slot, start, end, body, function, *endpoint)
                }
                Instruction::ForEach(slot, collection, body) => {
                    self.collection_loop(*slot, collection, body, function)
                }
                Instruction::Match(value, arms, fallback) => {
                    self.match_statement(value, arms, fallback.as_deref(), function)
                }
                Instruction::Break => {
                    self.owned_leave_checked(self.owned_loops.last().copied().flatten());
                    self.emit(format!("    jmp {}", self.loop_stack.last().unwrap().1))
                }
                Instruction::Continue => {
                    self.owned_leave_checked(self.owned_loops.last().copied().flatten());
                    self.emit(format!("    jmp {}", self.loop_stack.last().unwrap().0))
                }
                Instruction::Return => self.emit(format!("    jmp ad_return_{}", function.name)),
            }
            if matches!(
                instruction,
                Instruction::Break | Instruction::Continue | Instruction::Return
            ) {
                break;
            }
            let count = self.max_slot - mark;
            if count != 0 {
                let clear = self.label("clear_temps");
                self.emit(format!("    lea rax, {}\n    mov r11, {count}\n{clear}:\n    mov qword [rax], 0\n    mov qword [rax + 8], 0\n    sub rax, 16\n    dec r11\n    jnz {clear}", memory(mark, 0)));
            }
            if !allocation_free(instruction) {
                self.emit("    call ad_gc_collect");
            }
            self.next_slot = mark;
        }
    }
}

// Unknown operations retain their safepoint. Scalar instructions cannot make
// collection due; their stack values remain registered across later calls.
fn allocation_free(instruction: &Instruction) -> bool {
    match instruction {
        Instruction::Noop
        | Instruction::Break
        | Instruction::Continue
        | Instruction::Return
        | Instruction::Disconnect(..)
        | Instruction::Move(..)
        | Instruction::Release(_) => true,
        Instruction::Assign(_, value) => scalar_expression(value),
        Instruction::If(condition, yes, no) => {
            scalar_expression(condition)
                && yes.iter().all(allocation_free)
                && no.iter().all(allocation_free)
        }
        Instruction::For(_, start, end, body, _) => {
            scalar_expression(start) && scalar_expression(end) && body.iter().all(allocation_free)
        }
        _ => false,
    }
}

fn scalar_expression(expression: &Expression) -> bool {
    if !(expression.ty.integer() || matches!(expression.ty, Type::Bool | Type::None)) {
        return false;
    }
    match &expression.kind {
        Kind::Constant(_) | Kind::Variable(_) => true,
        Kind::Binary(_, left, right)
        | Kind::Compare(_, left, right)
        | Kind::Logical(_, left, right) => scalar_expression(left) && scalar_expression(right),
        Kind::Not(value) => scalar_expression(value),
        _ => false,
    }
}
