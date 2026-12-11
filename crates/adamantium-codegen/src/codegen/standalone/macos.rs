use super::Plan;

pub(super) fn assembly(plan: &Plan) -> String {
    let mut text = String::from("bits 64\ndefault rel\nglobal _main\nextern __exit\n");
    let prints = plan.messages.iter().any(|message| !message.is_empty());
    if prints {
        text.push_str("extern _write\nextern _signal\nextern ___error\n");
    }
    // libSystem is the supported macOS boundary for kernel services.
    text.push_str("section .text\n_main:\n    sub rsp, 8\n");
    if prints {
        text.push_str("    mov edi, 13\n    mov esi, 1\n    call _signal\n");
    }
    for (index, bytes) in plan.messages.iter().enumerate() {
        if bytes.is_empty() {
            continue;
        }
        // These registers survive libSystem calls; this entry never returns.
        text.push_str(&format!(
            "    lea r12, [rel ad_message_{index}]\n    mov r13, {}\nad_write_{index}:\n    mov edi, 1\n    mov rsi, r12\n    mov rdx, r13\n    call _write\n    test rax, rax\n    jg ad_written_{index}\n    jz ad_write_error\n    call ___error\n    cmp dword [rax], 4\n    je ad_write_{index}\n    jmp ad_write_error\nad_written_{index}:\n    add r12, rax\n    sub r13, rax\n    jnz ad_write_{index}\n",
            bytes.len()
        ));
    }
    text.push_str(&format!(
        "    mov edi, {}\n    call __exit\n",
        plan.exit_code
    ));
    if prints {
        text.push_str("ad_write_error:\n    mov edi, 2\n    call __exit\nsection .data\n");
        plan.data(&mut text);
    }
    text
}
