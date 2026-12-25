use super::*;

impl Generator {
    pub(super) fn print_loaded(&mut self, ty: Type, newline: bool) {
        let slot = self.save();
        let error = self.error_target().to_string();
        self.emit(format!(
            "    lea rcx, {}\n    mov edx, {}\n    mov r8d, {}\n    call ad_print\n    test eax, eax\n    jnz {error}",
            memory(slot, 0),
            ty.id(),
            u8::from(newline)
        ));
    }

    pub(super) fn print_text(&mut self, text: &str, newline: bool) {
        let index = self.data.len();
        self.data.push(text.as_bytes().to_vec());
        self.emit(format!(
            "    lea rax, [rel ad_string_{index}]\n    mov rdx, {}",
            text.len()
        ));
        self.print_loaded(Type::String, newline);
    }

    pub(super) fn call(&mut self, name: &str, arguments: &[Expression]) {
        if let Some((op, ty)) = adamantium_types::random::decode(name) {
            let mut slots = Vec::new();
            for arg in arguments {
                self.expression(arg);
                slots.push(self.save());
            }
            self.evaluate(op, ty, arguments.first().map_or(ty, |a| a.ty), &slots);
            return;
        }
        if name.starts_with("$async.") {
            let mark = self.next_slot;
            let values = self.reserve(arguments.len().max(1));
            // reserve() grows towards lower addresses; publish a forward array.
            for (index, argument) in arguments.iter().enumerate() {
                self.expression(argument);
                let slot = values - index;
                self.emit(format!(
                    "    mov {}, rax\n    mov {}, rdx",
                    memory(slot, 0),
                    memory(slot, 8)
                ));
            }
            let base = values;
            self.emit(format!(
                "    lea rax, {}\n    mov edx, {}",
                memory(base, 0),
                arguments.len()
            ));
            let args = self.save();
            let image = self
                .data
                .iter()
                .position(|data| *data == self.async_image)
                .unwrap_or_else(|| {
                    let index = self.data.len();
                    self.data.push(self.async_image.clone());
                    index
                });
            self.emit(format!(
                "    lea rax, [rel ad_string_{image}]\n    mov rdx, {}",
                self.async_image.len()
            ));
            let program = self.save();
            let symbol = self.data.len();
            self.data.push(name.as_bytes().to_vec());
            self.emit(format!(
                "    lea rax, [rel ad_string_{symbol}]\n    mov rdx, {}",
                name.len()
            ));
            let operation = self.save();
            self.evaluate(1000, Type::None, Type::None, &[program, operation, args]);
            self.next_slot = mark;
            return;
        }

        if name == "$input" {
            self.expression(&arguments[0]);
            let prompt = self.save();
            let output = self.reserve(1);
            let error = self.error_target().to_string();
            self.emit(format!("    lea rcx, {}\n    lea rdx, {}\n    call ad_input\n    test eax, eax\n    jnz {error}", memory(prompt, 0), memory(output, 0)));
            self.load(output);
            return;
        }
        if let Some(function) = self.package_functions.get(name).cloned() {
            self.package_call(&function, arguments);
            return;
        }
        let mark = self.next_slot;
        let mut slots = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            self.expression(argument);
            if !self.shared_calls.borrows(name, arguments, index)
                && !self.exclusive_calls.borrows(argument)
            {
                self.clone_expression(argument);
            }
            slots.push(self.save());
            if self.ownership
                && crate::typed::aom::independent_list(argument.ty)
                && self.exclusive_calls.borrows(argument)
                && let Kind::Variable(source) = argument.kind
            {
                // The callee may reclaim/rebind this exclusive array. Retire
                // the dead caller root so its later Release cannot free it again.
                self.emit(format!(
                    "    mov qword {}, 0\n    mov qword {}, 0",
                    memory(source, 0),
                    memory(source, 8)
                ));
            }
        }
        let size = slots.len() * 16;
        for offset in (0..size).step_by(4096) {
            let step = (size - offset).min(4096);
            self.emit(format!("    sub rsp, {step}\n    test byte [rsp], 0"));
        }
        for (i, slot) in slots.iter().enumerate() {
            self.load(*slot);
            self.emit(format!(
                "    mov [rsp + {}], rax\n    mov [rsp + {}], rdx",
                i * 16,
                i * 16 + 8
            ));
        }
        self.emit(format!("    call ad_fun_{name}"));
        if size != 0 {
            self.emit(format!("    add rsp, {size}"));
        }
        let returned = self.save();
        let error = self.error_target().to_string();
        self.emit(format!(
            "    call ad_has_error\n    test eax, eax\n    jnz {error}"
        ));
        self.load(returned);
        self.next_slot = mark;
    }

    fn package_call(&mut self, function: &PackageFunction, arguments: &[Expression]) {
        let mark = self.next_slot;
        let request = self.reserve(14);
        for offset in (0..224).step_by(8) {
            self.emit(format!("    mov qword {}, 0", memory(request, offset)));
        }
        for (index, argument) in arguments.iter().enumerate() {
            self.expression(argument);
            self.emit(format!(
                "    mov {}, rax\n    mov {}, rdx\n    mov dword {}, {}",
                memory(request, 32 + index * 16),
                memory(request, 40 + index * 16),
                memory(request, 160 + index * 4),
                argument.ty.id()
            ));
        }
        for (offset, value) in [(0, &function.wasm_path), (16, &function.command)] {
            let data = self.data.len();
            self.data.push(value.as_bytes().to_vec());
            self.emit(format!(
                "    lea rax, [rel ad_string_{data}]\n    mov {}, rax\n    mov qword {}, {}",
                memory(request, offset),
                memory(request, offset + 8),
                value.len()
            ));
        }
        self.emit(format!(
            "    mov dword {}, {}\n    mov dword {}, {}\n    mov dword {}, {}",
            memory(request, 192),
            arguments.len(),
            memory(request, 196),
            function.result.id(),
            memory(request, 200),
            function.filesystem
        ));
        let error = self.error_target().to_string();
        self.emit(format!(
            "    lea rcx, {}\n    call ad_package_call\n    test eax, eax\n    jnz {error}\n    mov rax, {}\n    mov rdx, {}",
            memory(request, 0),
            memory(request, 208),
            memory(request, 216)
        ));
        self.next_slot = mark;
    }

    pub(super) fn evaluate(&mut self, operation: u32, ty: Type, from: Type, operands: &[usize]) {
        self.evaluate_at(operation, ty, from, operands, 0);
    }

    pub(super) fn evaluate_at(
        &mut self,
        operation: u32,
        ty: Type,
        from: Type,
        operands: &[usize],
        line: usize,
    ) {
        if ty.integer() && from == ty && operands.len() == 2 && (7..=12).contains(&operation) {
            let condition = match operation {
                7 => "e",
                8 => "ne",
                9 if ty.unsigned() => "b",
                10 if ty.unsigned() => "be",
                11 if ty.unsigned() => "a",
                12 if ty.unsigned() => "ae",
                9 => "l",
                10 => "le",
                11 => "g",
                12 => "ge",
                _ => unreachable!(),
            };
            self.load(operands[0]);
            self.emit(format!(
                "    cmp rax, {}\n    set{condition} al\n    movzx eax, al\n    xor edx, edx",
                memory(operands[1], 0)
            ));
            return;
        }
        let done = if operation == 0 && ty.integer() && from == ty && operands.len() == 2 {
            let slow = self.label("arithmetic_slow");
            let done = self.label("arithmetic_done");
            let (register, width, normalize) = match ty {
                Type::I8 => ("al", "byte", "movsx rax, al"),
                Type::I16 => ("ax", "word", "movsx rax, ax"),
                Type::I32 => ("eax", "dword", "movsxd rax, eax"),
                Type::I64 => ("rax", "qword", ""),
                Type::U8 => ("al", "byte", "movzx eax, al"),
                Type::U16 => ("ax", "word", "movzx eax, ax"),
                Type::U32 => ("eax", "dword", "mov eax, eax"),
                Type::U64 => ("rax", "qword", ""),
                _ => unreachable!(),
            };
            let overflow = if ty.unsigned() { "jc" } else { "jo" };
            self.load(operands[0]);
            self.emit(format!(
                "    add {register}, {width} {}\n    {overflow} {slow}",
                memory(operands[1], 0)
            ));
            if !normalize.is_empty() {
                self.emit(format!("    {normalize}"));
            }
            self.emit(format!("    xor edx, edx\n    jmp {done}\n{slow}:"));
            Some(done)
        } else if self.optimize
            && ty == Type::I32
            && from == ty
            && matches!(operation, 1 | 2)
            && operands.len() == 2
        {
            let slow = self.label("arithmetic_slow");
            let done = self.label("arithmetic_done");
            let instruction = ["add", "sub", "imul"][operation as usize];
            self.load(operands[0]);
            self.emit(format!("    {instruction} eax, dword {}\n    jo {slow}\n    movsxd rax, eax\n    xor edx, edx\n    jmp {done}\n{slow}:", memory(operands[1], 0)));
            // Overflow takes the original runtime path, preserving its error
            // value, try handling and diagnostics without duplicating semantics.
            Some(done)
        } else if self.optimize
            && ty == Type::I32
            && from == ty
            && matches!(operation, 3 | 13)
            && operands.len() == 2
        {
            let slow = self.label("arithmetic_slow");
            let divide = self.label("arithmetic_divide");
            let done = self.label("arithmetic_done");
            self.load(operands[0]);
            self.emit(format!(
                "    mov ecx, dword {}\n    test ecx, ecx\n    jz {slow}\n    cmp eax, -2147483648\n    jne {divide}\n    cmp ecx, -1\n    je {slow}\n{divide}:\n    cdq\n    idiv ecx",
                memory(operands[1], 0)
            ));
            if operation == 13 {
                self.emit("    mov eax, edx");
            }
            // The runtime uses i128 intermediates: MIN % -1 is zero, while
            // MIN / -1 and zero divisors must keep the original error path.
            self.emit(format!(
                "    movsxd rax, eax\n    xor edx, edx\n    jmp {done}\n{slow}:"
            ));
            Some(done)
        } else {
            None
        };
        let mark = self.next_slot;
        let request = self.reserve(5);
        for offset in (0..80).step_by(8) {
            self.emit(format!("    mov qword {}, 0", memory(request, offset)));
        }
        for (i, slot) in operands.iter().enumerate() {
            self.load(*slot);
            self.emit(format!(
                "    mov {}, rax\n    mov {}, rdx",
                memory(request, i * 16),
                memory(request, i * 16 + 8)
            ));
        }
        let error = self.error_target().to_string();
        self.emit(format!("    mov dword {}, {operation}\n    mov dword {}, {}\n    mov dword {}, {}\n    mov dword {}, {line}\n    lea rcx, {}\n    call ad_evaluate\n    test eax, eax\n    jnz {error}\n    mov rax, {}\n    mov rdx, {}", memory(request,64), memory(request,68),ty.id(),memory(request,72),from.id(),memory(request,76),memory(request,0),memory(request,48),memory(request,56)));
        if let Some(done) = done {
            self.emit(format!("{done}:"));
        }
        self.next_slot = mark;
    }
}
