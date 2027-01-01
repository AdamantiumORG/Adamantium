use super::*;

impl Generator {
    pub(super) fn construct_enum(&mut self, id: u32, variant: u32, fields: &[Expression]) {
        let mark = self.next_slot;
        let mut values = Vec::new();
        for field in fields {
            self.expression(field);
            self.clone_expression(field);
            values.push(self.save());
        }
        self.emit(format!(
            "    mov ecx, {}\n    call ad_object_new\n    mov edx, {variant}",
            fields.len().max(1)
        ));
        let object = self.save();
        for (index, value) in values.iter().enumerate() {
            self.load(object);
            self.emit("    mov r11, rax");
            self.load(*value);
            self.emit(format!(
                "    mov [r11 + {}], rax\n    mov [r11 + {}], rdx",
                index * 16,
                index * 16 + 8
            ));
        }
        if self.ownership {
            self.load(object);
            self.emit(format!("    mov rcx, rax\n    mov edx, {id}\n    mov r8d, {variant}\n    call ad_owned_enum_init"));
        }
        self.load(object);
        self.next_slot = mark;
    }

    pub(super) fn construct_class(
        &mut self,
        id: u32,
        fields: &[Expression],
        constructor: &Option<String>,
    ) {
        let mark = self.next_slot;
        let mut values = Vec::new();
        for field in fields {
            self.expression(field);
            self.clone_expression(field);
            values.push(self.save());
        }
        self.emit(format!(
            "    mov ecx, {}\n    call ad_object_new\n    xor edx, edx",
            if self.ownership {
                fields.len().max(1)
            } else {
                fields.len()
            }
        ));
        let object = self.save();
        for (index, value) in values.iter().enumerate() {
            self.load(object);
            self.emit("    mov r11, rax");
            self.load(*value);
            self.emit(format!(
                "    mov [r11 + {}], rax\n    mov [r11 + {}], rdx",
                index * 16,
                index * 16 + 8
            ));
        }
        if let Some(constructor) = constructor {
            self.load(object);
            let receiver = self.save();
            self.call_saved(constructor, &[receiver]);
        }
        if self.ownership && self.classes[id as usize].remove_hook.is_some() {
            self.load(object);
            self.emit(format!(
                "    mov rcx, rax\n    lea rdx, [rel ad_drop_{id}]\n    mov r8d, {id}\n    call ad_owned_hook_typed"
            ));
        }
        if self.ownership && self.classes[id as usize].remove_hook.is_none() {
            self.load(object);
            self.emit(format!(
                "    mov rcx, rax\n    mov edx, {id}\n    call ad_owned_class_init"
            ));
        }
        self.load(object);
        self.next_slot = mark;
    }

    pub(super) fn class_field(&mut self, object: &Expression, index: usize) {
        self.expression(object);
        self.emit(format!(
            "    mov r11, rax\n    mov rax, [r11 + {}]\n    mov rdx, [r11 + {}]",
            index * 16,
            index * 16 + 8
        ));
    }

    pub(super) fn class_method(
        &mut self,
        name: &str,
        object: &Expression,
        arguments: &[Expression],
    ) {
        let mark = self.next_slot;
        self.expression(object);
        if self.ownership
            && self
                .classes
                .iter()
                .any(|class| class.remove_hook.as_deref() == Some(name))
        {
            self.emit("    mov rcx, rax\n    call ad_owned_remove");
            let error = self.error_target().to_owned();
            self.emit(format!("    call ad_has_error\n    test eax, eax\n    jnz {error}\n    xor eax, eax\n    xor edx, edx"));
            self.next_slot = mark;
            return;
        }
        let mut slots = vec![self.save()];
        for argument in arguments {
            self.expression(argument);
            self.clone_expression(argument);
            slots.push(self.save());
        }
        self.call_saved(name, &slots);
        self.next_slot = mark;
    }

    pub(super) fn set_class_field(
        &mut self,
        object: &Expression,
        index: usize,
        value: &Expression,
        hook: Option<&str>,
    ) {
        self.expression(object);
        let receiver = self.save();
        self.expression(value);
        self.clone_expression(value);
        let field_value = self.save();
        if self.ownership
            && crate::typed::aom::independent_list(value.ty)
            && matches!(object.kind, Kind::Variable(slot) if self.independent_field_owners.contains(&slot))
        {
            self.load(receiver);
            self.emit(format!("    mov rcx, rax\n    mov edx, {index}\n    lea r8, {}\n    mov r9d, {}\n    call ad_owned_field_store", memory(field_value, 0), value.ty.id()));
        } else if self.ownership && crate::typed::aom::scopes::heap(value.ty) {
            self.load(receiver);
            self.emit(format!("    mov rcx, rax\n    mov edx, {index}\n    lea r8, {}\n    mov r9d, {}\n    call ad_owned_heap_field_store", memory(field_value, 0), value.ty.id()));
            let error = self.error_target().to_owned();
            self.emit(format!("    test eax, eax\n    jnz {error}"));
        } else {
            self.load(receiver);
            self.emit("    mov r11, rax");
            self.load(field_value);
            self.emit(format!(
                "    mov [r11 + {}], rax\n    mov [r11 + {}], rdx",
                index * 16,
                index * 16 + 8
            ));
        }
        if let Some(hook) = hook {
            self.call_saved(hook, &[receiver]);
        }
    }

    pub(super) fn print_class(&mut self, value: &Expression, id: u32, newline: bool) {
        self.expression(value);
        let object = self.save();
        let class = self.classes[id as usize].clone();
        self.print_text(&format!("{}(", class.name), false);
        let mut first = true;
        for (index, field) in class.fields.iter().enumerate() {
            if !field.public {
                continue;
            }
            if !first {
                self.print_text(", ", false);
            }
            first = false;
            self.print_text(&format!("{}=", field.name), false);
            self.load(object);
            self.emit("    mov r11, rax");
            self.emit(format!(
                "    mov rax, [r11 + {}]\n    mov rdx, [r11 + {}]",
                index * 16,
                index * 16 + 8
            ));
            self.print_loaded(field.ty, false);
        }
        self.print_text(")", newline);
    }

    pub(super) fn clone_expression(&mut self, value: &Expression) {
        let previous = self.cloning_rvalue;
        self.cloning_rvalue = matches!(
            value.kind,
            Kind::Construct(..)
                | Kind::EnumConstruct(..)
                | Kind::List(..)
                | Kind::String(..)
                | Kind::Binary(..)
                | Kind::Block(..)
                | Kind::Switch(..)
                | Kind::MethodCall(..)
        ) || matches!(&value.kind, Kind::Call(name, _) if !name.starts_with('$') || name == "$async.await" || name == "$async.receive");
        self.clone_class(value.ty);
        self.cloning_rvalue = previous;
    }

    pub(super) fn clone_class(&mut self, ty: Type) {
        match ty {
            Type::Enum(id)
                if self
                    .enum_layouts
                    .get(id as usize)
                    .is_some_and(|variants| variants.iter().any(|fields| !fields.is_empty())) =>
            {
                let variants = self.enum_layouts[id as usize].clone();
                let mark = self.next_slot;
                let original = self.save();
                let done = self.label("enum_clone_count_done");
                for (variant, fields) in variants.iter().enumerate() {
                    let next = self.label("enum_clone_next");
                    self.load(original);
                    self.emit(format!("    cmp rdx, {variant}\n    jne {next}\n    mov edx, {}\n    jmp {done}\n{next}:", fields.len().max(1)));
                }
                self.emit(format!("    mov edx, 1\n{done}:"));
                self.emit(format!("    mov rcx, {}\n", memory(original, 0)));
                if self.ownership {
                    self.emit(format!(
                        "    mov r8d, {}\n    call ad_owned_clone",
                        u8::from(self.cloning_rvalue)
                    ));
                } else {
                    self.emit("    call ad_object_clone");
                }
                self.emit(format!("    mov rdx, {}", memory(original, 8)));
                self.next_slot = mark;
            }
            Type::Class(id)
                if adamantium_types::collections::collection_types(
                    &self.classes[id as usize].name,
                    self.classes[id as usize].fields.iter().map(|f| f.ty),
                )
                .is_some() =>
            {
                let (key, value) = adamantium_types::collections::collection_types(
                    &self.classes[id as usize].name,
                    self.classes[id as usize].fields.iter().map(|f| f.ty),
                )
                .expect("checked collection layout");
                let source = self.save();
                self.evaluate(
                    adamantium_types::collections::CollectionOperation::Clone as u32,
                    key,
                    value,
                    &[source],
                );
            }
            Type::Class(id) => {
                let count = self.class_sizes[id as usize];
                if self.ownership {
                    self.emit(format!("    mov rcx, rax\n    mov edx, {}\n    mov r8d, {}\n    call ad_owned_clone\n    xor edx, edx", count, u8::from(self.cloning_rvalue)));
                } else {
                    self.emit(format!("    mov rcx, rax\n    mov edx, {count}\n    call ad_object_clone\n    xor edx, edx"));
                }
            }
            Type::List(_) if self.cloning_rvalue => (),
            Type::List(inner) => self.clone_list(
                Type::from_id(inner).expect("checked List element type must be available"),
            ),
            _ => (),
        }
    }
}
