use super::Plan;

pub(super) fn assembly(plan: &Plan) -> String {
    let mut text = String::from("bits 64\ndefault rel\nglobal main\nextern ExitProcess\n");
    let prints = plan.messages.iter().any(|message| !message.is_empty());
    if prints {
        text.push_str("extern GetStdHandle\nextern SetConsoleOutputCP\nextern WriteFile\n");
    }
    text.push_str("section .text\nmain:\n");
    if prints {
        // Shadow space, the fifth argument and the DWORD written count.
        text.push_str("    sub rsp, 56\n    mov ecx, 65001\n    call SetConsoleOutputCP\n    mov ecx, -11\n    call GetStdHandle\n    mov r12, rax\n    test rax, rax\n    jz ad_success\n");
    } else {
        text.push_str("    sub rsp, 40\n");
    }
    for (index, bytes) in plan.messages.iter().enumerate() {
        if bytes.is_empty() {
            continue;
        }
        text.push_str(&format!(
            "    lea r13, [rel ad_message_{index}]\n    mov r14d, {}\nad_write_{index}:\n    mov rcx, r12\n    mov rdx, r13\n    mov r8d, r14d\n    lea r9, [rsp + 40]\n    mov qword [rsp + 32], 0\n    call WriteFile\n    test eax, eax\n    jz ad_write_error\n    mov eax, [rsp + 40]\n    test eax, eax\n    jz ad_write_error\n    add r13, rax\n    sub r14d, eax\n    jnz ad_write_{index}\n",
            bytes.len()
        ));
    }
    text.push_str(&format!(
        "ad_success:\n    mov ecx, {}\n    call ExitProcess\n",
        plan.exit_code
    ));
    if prints {
        text.push_str("ad_write_error:\n    mov ecx, 2\n    call ExitProcess\nsection .rdata\n");
        plan.data(&mut text);
    }
    text
}
