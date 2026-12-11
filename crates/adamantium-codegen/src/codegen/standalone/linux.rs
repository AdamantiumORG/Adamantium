use super::Plan;

pub(super) fn assembly(plan: &Plan) -> String {
    let exit_code = plan.exit_code;
    let mut text = String::from("bits 64\ndefault rel\nsection .text\nglobal _start\n_start:\n");
    if plan.messages.iter().any(|bytes| !bytes.is_empty()) {
        // Rust startup ignores SIGPIPE. Keep write failures on the exit(2) path.
        text.push_str("    mov eax, 13\n    mov edi, 13\n    lea rsi, [rel ad_sigpipe]\n    xor edx, edx\n    mov r10d, 8\n    syscall\n");
    }
    for (index, bytes) in plan.messages.iter().enumerate() {
        if bytes.is_empty() {
            continue;
        }
        text.push_str(&format!(
            "    lea rsi, [rel ad_message_{index}]\n    mov edx, {}\nad_write_{index}:\n    mov eax, 1\n    mov edi, 1\n    syscall\n    cmp rax, -4\n    je ad_write_{index}\n    test rax, rax\n    jle ad_write_error\n    add rsi, rax\n    sub rdx, rax\n    jnz ad_write_{index}\n",
            bytes.len()
        ));
    }
    text.push_str(&format!("    mov edi, {exit_code}\n    mov eax, 60\n    syscall\nad_write_error:\n    mov edi, 2\n    mov eax, 60\n    syscall\nsection .rodata\nad_sigpipe: dq 1, 0, 0, 0\n"));
    plan.data(&mut text);
    text.push_str("section .note.GNU-stack noalloc noexec nowrite progbits\n");
    text
}
