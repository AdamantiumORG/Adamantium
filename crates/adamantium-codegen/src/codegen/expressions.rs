use super::*;

impl Generator {
    pub(super) fn expression(&mut self, expr: &Expression) {
        match &expr.kind {
            Kind::Constant(value) => self.emit(format!(
                "    mov rax, {}\n    mov rdx, {}",
                value.lo, value.hi
            )),
            Kind::String(bytes) => {
                let index = self.data.len();
                self.data.push(bytes.clone());
                self.emit(format!(
                    "    lea rax, [rel ad_string_{index}]\n    mov rdx, {}",
                    bytes.len()
                ));
                let mark = self.next_slot;
                let raw = self.save();
                self.evaluate(19, expr.ty, expr.ty, &[raw]);
                self.next_slot = mark;
            }
            Kind::Variable(slot) => self.load(*slot),
            Kind::Block(statements, value, locals) => {
                let mark = self.next_slot;
                let owner = self.owned_enter();
                let context = Function {
                    name: self.current_function_name.clone(),
                    parameters: 0,
                    result: None,
                    types: self.current_function_types.clone(),
                    instructions: Vec::new(),
                    parameter_names: Vec::new(),
                };
                self.instructions(statements, &context);
                self.expression(value);
                let moved = match value.kind {
                    Kind::Variable(slot) if locals.contains(&slot) => Some(slot),
                    _ => None,
                };
                if moved.is_none() {
                    self.clone_expression(value);
                }
                let result = self.save();
                if let Some(slot) = moved {
                    self.emit(format!(
                        "    mov qword {}, 0\n    mov qword {}, 0",
                        memory(slot, 0),
                        memory(slot, 8)
                    ));
                }
                if let Some(owner) = owner {
                    self.load(owner);
                    self.emit(format!(
                        "    mov rcx, rax\n    lea rdx, {}\n    mov r8d, {}\n    call ad_owned_return_typed",
                        memory(result, 0),
                        value.ty.id()
                    ));
                }
                self.owned_leave(owner);
                self.load(result);
                self.next_slot = mark;
            }
            Kind::Switch(subject, slot, arms, fallback) => {
                let mark = self.next_slot;
                self.expression(subject);
                self.store(*slot);
                let result = self.reserve(1);
                let done = self.label("switch_done");
                let context = Function {
                    name: self.current_function_name.clone(),
                    parameters: 0,
                    result: None,
                    types: self.current_function_types.clone(),
                    instructions: Vec::new(),
                    parameter_names: Vec::new(),
                };
                for (condition, bindings, guard, branch) in arms {
                    let next = self.label("switch_next");
                    self.expression(condition);
                    self.emit(format!("    test rax, rax\n    jz {next}"));
                    self.instructions(bindings, &context);
                    if let Some(guard) = guard {
                        self.expression(guard);
                        self.emit(format!("    test rax, rax\n    jz {next}"));
                    }
                    self.expression(branch);
                    self.clone_expression(branch);
                    self.store(result);
                    self.emit(format!("    jmp {done}\n{next}:"));
                }
                if let Some(fallback) = fallback {
                    self.expression(fallback);
                    self.clone_expression(fallback);
                    self.store(result);
                }
                self.emit(format!("{done}:"));
                self.load(result);
                self.next_slot = mark;
            }
            Kind::Test(test, value) => self.value_test(*test, value),
            Kind::Call(name, arguments) => self.call(name, arguments),
            Kind::Collection(op, key, value, arguments, line) => {
                let mut slots = Vec::new();
                for argument in arguments {
                    self.expression(argument);
                    slots.push(self.save());
                }
                self.evaluate_at(*op as u32, *key, *value, &slots, *line);
            }
            Kind::Try(instructions) => {
                let owner = self.owned_enter();
                let result = self.reserve(1);
                let cleanup_start = self.next_slot;
                let failed = self.label("try_failed");
                let done = self.label("try_done");
                self.emit("    call ad_try_begin");
                self.error_targets.push(failed.clone());
                let context = Function {
                    name: self.current_function_name.clone(),
                    parameters: 0,
                    result: None,
                    types: self.current_function_types.clone(),
                    instructions: Vec::new(),
                    parameter_names: Vec::new(),
                };
                self.instructions(instructions, &context);
                self.error_targets.pop();
                self.emit(format!("    jmp {done}\n{failed}:\n{done}:"));
                // Error jumps bypass statement cleanup. Release only this try's
                // temporaries; enclosing expression roots precede cleanup_start.
                let count = self.max_slot - cleanup_start;
                if count != 0 {
                    let clear = self.label("try_clear_temps");
                    self.emit(format!("    lea rax, {}\n    mov r11, {count}\n{clear}:\n    mov qword [rax], 0\n    mov qword [rax + 8], 0\n    sub rax, 16\n    dec r11\n    jnz {clear}", memory(cleanup_start, 0)));
                }
                if let Some(owner) = owner {
                    for slot in self
                        .try_promotions
                        .get(&(expr as *const Expression as usize))
                        .cloned()
                        .unwrap_or_default()
                    {
                        self.load(owner);
                        self.emit(format!(
                            "    mov rcx, rax\n    lea rdx, {}\n    mov r8d, {}\n    call ad_owned_return_typed",
                            memory(slot, 0), self.current_function_types[slot].id()
                        ));
                    }
                }
                self.owned_leave(owner);
                self.emit(format!(
                    "    lea rcx, {}\n    call ad_try_end\n    mov rax, {}\n    mov rdx, {}",
                    memory(result, 0),
                    memory(result, 0),
                    memory(result, 8)
                ));
            }
            Kind::Address(slot) => {
                self.emit(format!(
                    "    lea rax, {}\n    xor edx, edx",
                    memory(*slot, 0)
                ));
            }
            Kind::Dereference(value) => {
                self.expression(value);
                self.emit("    mov r11, rax\n    mov rax, [r11]\n    mov rdx, [r11 + 8]");
            }
            Kind::Construct(id, fields, constructor) => {
                self.construct_class(*id, fields, constructor)
            }
            Kind::EnumConstruct(id, variant, fields) => self.construct_enum(*id, *variant, fields),
            Kind::List(values) => {
                let mark = self.next_slot;
                let mut elements = Vec::new();
                for value in values {
                    self.expression(value);
                    self.clone_expression(value);
                    elements.push(self.save());
                }
                if expr.ty == Type::List(Type::CHAR_ID) {
                    self.emit(format!("    mov rax, {}\n    xor edx, edx", values.len()));
                    let capacity = self.save();
                    self.evaluate(20, expr.ty, expr.ty, &[capacity]);
                    let list = self.save();
                    for element in elements {
                        self.evaluate(21, expr.ty, expr.ty, &[list, element]);
                        self.store(list);
                    }
                    self.load(list);
                    self.next_slot = mark;
                    return;
                }
                self.emit(format!(
                    "    mov ecx, {}\n    call ad_object_new",
                    values.len()
                ));
                let list = self.save();
                for (index, element) in elements.iter().enumerate() {
                    self.load(list);
                    self.emit("    mov r11, rax");
                    self.load(*element);
                    self.emit(format!(
                        "    mov [r11 + {}], rax\n    mov [r11 + {}], rdx",
                        index * 16,
                        index * 16 + 8
                    ));
                }
                self.load(list);
                self.emit(format!("    mov rdx, {}", values.len()));
                self.contain_loaded(expr.ty);
                self.next_slot = mark;
            }
            Kind::ListLength(value, op, line) => {
                let mark = self.next_slot;
                let expr_length_type = value.ty;
                self.expression(value);
                let value = self.save();
                self.evaluate_at(*op, Type::U64, expr_length_type, &[value], *line);
                self.next_slot = mark;
            }
            Kind::Index(list, index, line) => {
                let mark = self.next_slot;
                let characters = list.ty == Type::List(Type::CHAR_ID);
                self.expression(list);
                let list = self.save();
                self.expression(index);
                let index = self.save();
                self.emit_list_bounds(list, index, *line);
                if characters {
                    self.evaluate_at(
                        15,
                        Type::Char,
                        Type::List(Type::CHAR_ID),
                        &[list, index],
                        *line,
                    );
                } else {
                    self.load(list);
                    self.emit("    mov r11, rax");
                    self.load(index);
                    self.emit(
                    "    shl rax, 4\n    add r11, rax\n    mov rax, [r11]\n    mov rdx, [r11 + 8]",
                );
                }
                self.next_slot = mark;
            }
            Kind::Field(object, index) => self.class_field(object, *index),
            Kind::EnumField(object, variant, field) => {
                self.expression(object);
                let valid = self.label("enum_field_valid");
                let error = self.error_target().to_owned();
                self.emit(format!("    cmp rdx, {variant}\n    je {valid}\n    mov ecx, {variant}\n    call ad_enum_variant_error\n    jmp {error}\n{valid}:\n    mov r11, rax\n    mov rax, [r11 + {}]\n    mov rdx, [r11 + {}]", field * 16, field * 16 + 8));
            }
            Kind::EnumTag(object) => {
                self.expression(object);
                self.emit("    mov rax, rdx\n    xor edx, edx");
            }
            Kind::MethodCall(name, object, arguments) => self.class_method(name, object, arguments),
            Kind::Negate(value) | Kind::Convert(value) => self.unary_operation(expr, value),
            Kind::Unwrap(value, line) => {
                let compact = self.label("optional_compact");
                let done = self.label("optional_unwrapped");
                self.expression(value);
                let error = self.error_target().to_string();
                self.emit(format!("    test rdx, rdx\n    jnz {compact}\n    mov ecx, {line}\n    call ad_optional_error\n    jmp {error}\n{compact}:\n    cmp rdx, 2\n    jne {done}\n    mov r11, rax\n    mov rax, [r11]\n    mov rdx, [r11 + 8]\n{done}:"));
            }
            Kind::Not(value) => self.logical_not(value),
            Kind::Logical(operator, a, b) => self.logical_operation(*operator, a, b),
            Kind::Binary(operator, a, b) => self.binary_operation(*operator, expr.ty, a, b),
            Kind::Compare(comparison, a, b) => self.comparison(*comparison, a, b),
        }
    }
}
