use super::*;

fn cli_entry(function: &Function, optimize: bool, ownership: bool, layouts: &str) -> String {
    if !ownership && optimize && function.parameters == 0 && layouts.is_empty() {
        return format!(
            "ad_cli_main:\n    sub rsp, 40\n    call ad_fun_{}\n    add rsp, 40\n    ret\n",
            function.name
        );
    }
    let count = function.parameters;
    let output_size = count.max(1) * 16;
    let frame = (output_size + 63) / 16 * 16 + if ownership { 16 } else { 0 };
    let owned_enter = if ownership {
        format!(
            "    mov [rbp - {argc}], rcx\n    mov [rbp - {argv}], rdx\n    call ad_owned_enter\n    mov [rbp - {owner}], rax\n{layouts}    mov rcx, [rbp - {argc}]\n    mov rdx, [rbp - {argv}]\n",
            argc = output_size + 24,
            argv = output_size + 32,
            owner = output_size + 16
        )
    } else {
        format!(
            "    mov [rbp - {argc}], rcx\n    mov [rbp - {argv}], rdx\n{layouts}    mov rcx, [rbp - {argc}]\n    mov rdx, [rbp - {argv}]\n",
            argc = output_size + 24,
            argv = output_size + 32,
        )
    };
    let mut text = format!(
        "ad_cli_main:\n    push rbp\n    mov rbp, rsp\n    sub rsp, {frame}\n{owned_enter}    lea r8, [rel ad_argument_specs]\n    mov r9d, {count}\n    lea rax, [rbp - {output_size}]\n    mov [rsp + 32], rax\n    call ad_parse_arguments\n    test eax, eax\n    jnz ad_exit_error\n"
    );
    if count != 0 {
        text.push_str(&format!("    sub rsp, {}\n", count * 16));
        for index in 0..count {
            text.push_str(&format!(
                "    mov rax, [rbp - {}]\n    mov rdx, [rbp - {}]\n    mov [rsp + {}], rax\n    mov [rsp + {}], rdx\n",
                output_size - index * 16,
                output_size - index * 16 - 8,
                index * 16,
                index * 16 + 8
            ));
        }
    }
    text.push_str(&format!("    call ad_fun_{}\n", function.name));
    if count != 0 {
        text.push_str(&format!("    add rsp, {}\n", count * 16));
    }
    if ownership {
        text.push_str(&format!(
            "    mov rcx, [rbp - {}]\n    call ad_owned_leave\n",
            output_size + 16
        ));
    }
    text.push_str("    mov rsp, rbp\n    pop rbp\n    ret\n");
    text
}

pub fn assembly_entry(program: &Program, entry: &str, optimize: bool) -> String {
    assembly_entry_mode(program, entry, optimize, false)
}

/// Requires successful aom::scopes::validate on the source and typed program.
pub fn assembly_entry_owned(program: &Program, entry: &str, optimize: bool) -> String {
    assembly_entry_mode(program, entry, optimize, true)
}

fn assembly_entry_mode(program: &Program, entry: &str, optimize: bool, ownership: bool) -> String {
    if !ownership
        && optimize
        && let Some(assembly) = super::standalone_assembly(program, entry)
    {
        return assembly;
    }
    let runtime = if cfg!(target_os = "linux") {
        include_str!("../runtime-linux.asm")
    } else if cfg!(target_os = "macos") {
        include_str!("../runtime-macos.asm")
    } else {
        include_str!("../runtime-windows.asm")
    };
    let runtime_length = runtime.len();
    let mut generator = Generator {
        try_promotions: std::collections::HashMap::new(),
        branch_promotions: std::collections::HashMap::new(),
        optimize,
        ownership,
        cloning_rvalue: false,
        replaceable_lists: std::collections::HashSet::new(),
        independent_field_owners: std::collections::HashSet::new(),
        borrowed_class_roots: std::collections::HashSet::new(),
        function_owner: None,
        owned_loops: Vec::new(),
        exclusive_calls: crate::typed::aom::ExclusiveCalls::default(),
        shared_calls: crate::typed::aom::SharedCalls::infer(program),
        async_image: crate::typed::aom::scopes::worker_image(program, ownership),
        text: runtime.into(),
        data: Vec::new(),
        next_slot: 0,
        max_slot: 0,
        class_sizes: program.class_sizes.clone(),
        enum_layouts: program.enum_layouts.clone(),
        classes: program.classes.clone(),
        next_label: 0,
        loop_stack: Vec::new(),
        error_targets: Vec::new(),
        current_function_name: String::new(),
        current_function_types: Vec::new(),
        package_functions: program.package_functions.clone(),
    };
    let main = program
        .functions
        .iter()
        .find(|function| function.name == entry)
        .expect("checked entry function must exist");
    let mut layouts = String::new();
    if ownership {
        for (id, class) in program.classes.iter().enumerate() {
            if class.remove_hook.is_some() {
                layouts.push_str(&format!("    mov ecx, {id}\n    lea rdx, [rel ad_drop_{id}]\n    call ad_owned_class_hook\n"));
            }
            let data = generator.data.len();
            let mut fields = class
                .fields
                .iter()
                .flat_map(|field| field.ty.id().to_le_bytes())
                .collect::<Vec<_>>();
            if fields.is_empty() {
                fields.push(0);
            }
            generator.data.push(fields);
            layouts.push_str(&format!("    mov ecx, {id}\n    lea rdx, [rel ad_string_{data}]\n    mov r8d, {}\n    call ad_owned_layout\n", class.fields.len()));
        }
    }
    for (id, variants) in program.enum_layouts.iter().enumerate() {
        if !variants.iter().any(|fields| !fields.is_empty()) {
            continue;
        }
        for (variant, fields) in variants.iter().enumerate() {
            let data = generator.data.len();
            let mut ids = fields
                .iter()
                .flat_map(|ty| ty.id().to_le_bytes())
                .collect::<Vec<_>>();
            if ids.is_empty() {
                ids.push(0);
            }
            generator.data.push(ids);
            layouts.push_str(&format!("    mov ecx, {id}\n    mov edx, {variant}\n    lea r8, [rel ad_string_{data}]\n    mov r9d, {}\n    call ad_owned_enum_layout\n", fields.len()));
        }
    }
    generator.emit(cli_entry(main, optimize, ownership, &layouts));
    for function in &program.functions {
        generator.function(function);
    }
    if ownership {
        for (id, class) in program.classes.iter().enumerate() {
            if let Some(hook) = &class.remove_hook {
                let receiver = if cfg!(target_os = "windows") {
                    "rcx"
                } else {
                    "rdi"
                };
                generator.emit(format!("ad_drop_{id}:\n    push rbp\n    mov rbp, rsp\n    sub rsp, 48\n    mov rax, [{receiver}]\n    mov rdx, [{receiver} + 8]\n    mov [rsp], rax\n    mov [rsp + 8], rdx\n    call ad_fun_{hook}\n    mov rsp, rbp\n    pop rbp\n    ret"));
            }
        }
    }
    generator.emit(if cfg!(target_os = "macos") {
        "section .data"
    } else {
        "section .rdata"
    });
    for (i, bytes) in generator.data.iter().enumerate() {
        generator.text.push_str(&format!("ad_string_{i}:\n"));
        for chunk in bytes.chunks(32) {
            generator.text.push_str(&format!(
                "    db {}\n",
                chunk
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        generator.text.push_str("    db 0\n");
    }
    if ownership || !optimize || main.parameters != 0 || !layouts.is_empty() {
        generator.text.push_str("ad_argument_specs:\n");
        if main.parameters == 0 {
            generator.text.push_str("    dq 0\n");
        }
    }
    for (index, (name, ty)) in main
        .parameter_names
        .iter()
        .zip(&main.types[..main.parameters])
        .enumerate()
    {
        generator.text.push_str(&format!(
            "    dq ad_argument_name_{index}\n    dq {}\n    dd {}\n    dd {}\n",
            name.len(),
            ty.id(),
            u8::from(matches!(ty, Type::Optional(_)))
        ));
    }
    for (index, name) in main.parameter_names.iter().enumerate() {
        let bytes = name
            .bytes()
            .map(|byte| byte.to_string())
            .collect::<Vec<_>>();
        generator.text.push_str(&format!(
            "ad_argument_name_{index}:\n    db {}\n",
            bytes.join(", ")
        ));
    }
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        let mut generated = generator.text.split_off(runtime_length);
        for (windows_name, linux_name) in [
            ("ad_exit", "ad_linux_exit"),
            ("ad_owned_class_init", "ad_linux_owned_class_init"),
            ("ad_owned_enum_init", "ad_linux_owned_enum_init"),
            ("ad_owned_enum_layout", "ad_linux_owned_enum_layout"),
            ("ad_owned_contain", "ad_linux_owned_contain"),
            ("ad_owned_capture_value", "ad_linux_owned_capture_value"),
            ("ad_owned_capture", "ad_linux_owned_capture"),
            (
                "ad_owned_heap_field_store",
                "ad_linux_owned_heap_field_store",
            ),
            ("ad_owned_field_store", "ad_linux_owned_field_store"),
            ("ad_owned_list_store", "ad_linux_owned_list_store"),
            ("ad_owned_hook_typed", "ad_linux_owned_hook_typed"),
            ("ad_owned_hook", "ad_linux_owned_hook"),
            ("ad_owned_clone", "ad_linux_owned_clone"),
            ("ad_owned_remove", "ad_linux_owned_remove"),
            ("ad_owned_layout", "ad_linux_owned_layout"),
            ("ad_owned_class_hook", "ad_linux_owned_class_hook"),
            ("ad_owned_return_typed", "ad_linux_owned_return_typed"),
            ("ad_owned_finish", "ad_linux_owned_finish"),
            ("ad_owned_return", "ad_linux_owned_return"),
            ("ad_owned_enter", "ad_linux_owned_enter"),
            ("ad_owned_leave", "ad_linux_owned_leave"),
            ("ad_gc_enter", "ad_linux_gc_enter"),
            ("ad_gc_leave", "ad_linux_gc_leave"),
            ("ad_gc_collect", "ad_linux_gc_collect"),
            ("ad_evaluate", "ad_linux_evaluate"),
            ("ad_print", "ad_linux_print"),
            ("ad_input", "ad_linux_input"),
            ("ad_message", "ad_linux_message"),
            ("ad_object_new", "ad_linux_object_new"),
            ("ad_object_clone", "ad_linux_object_clone"),
            ("ad_list_error", "ad_linux_list_error"),
            ("ad_optional_error", "ad_linux_optional_error"),
            ("ad_enum_variant_error", "ad_linux_enum_variant_error"),
            ("ad_parse_arguments", "ad_linux_parse_arguments"),
            ("ad_try_begin", "ad_linux_try_begin"),
            ("ad_try_end", "ad_linux_try_end"),
            ("ad_has_error", "ad_linux_has_error"),
            ("ad_is_trying", "ad_linux_is_trying"),
            ("ad_package_call", "ad_linux_package_call"),
        ] {
            generated = generated.replace(
                &format!("call {windows_name}"),
                &format!("call {linux_name}"),
            );
        }
        generator.text.push_str(&generated);
    }
    if optimize {
        let generated = generator.text.split_off(runtime_length);
        generator.text = super::runtime_selection::select(runtime, &generated);
        generator.text.push_str(&generated);
    }
    let output = if optimize {
        super::assembly::optimize(generator.text)
    } else {
        generator.text
    };
    if ownership {
        output.replace("ad_exit", "ad_owned_exit")
    } else {
        output
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod ownership_abi_tests {
    use super::*;

    #[test]
    fn generated_ownership_calls_use_the_platform_adapters() {
        let source = "class C(pub data:List[int]) {} class D(pub n:int) { fun __remove__() { print.newline(self.n); } } fun main() { var c=C(data=List[1]); var d=D(n=2); var x=List[1]; for i in 0..2 { x=List[i]; } print.newline(c.data); print.newline(x); }";
        let mut program = crate::typed::check(&crate::syntax::parse(source).unwrap()).unwrap();
        let main = program
            .functions
            .iter_mut()
            .find(|f| f.name == "main")
            .unwrap();
        let class = main
            .types
            .iter()
            .position(|ty| *ty == Type::Class(0))
            .unwrap();
        let alias = main.types.len();
        main.types.push(Type::Class(0));
        main.instructions
            .insert(1, Instruction::Disconnect(alias, class));
        for optimize in [false, true] {
            let assembly = assembly_entry_owned(&program, "main", optimize);
            let generated = assembly.split_once("ad_cli_main:").unwrap().1;
            for line in generated.lines() {
                assert!(
                    !line.trim_start().starts_with("call ad_owned_"),
                    "unadapted ownership ABI call: {line}"
                );
            }
            for symbol in [
                "ad_linux_owned_contain",
                "ad_linux_owned_class_init",
                "ad_linux_owned_capture_value",
            ] {
                assert!(
                    generated.contains(&format!("call {symbol}")),
                    "missing {symbol}"
                );
            }
        }
    }
}
