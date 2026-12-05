; Adamantium Linux x86-64 entry point and Windows-register compatibility wrappers.
bits 64
default rel
global main
extern ad_exit
extern ad_evaluate
extern ad_input
extern ad_print
extern ad_message
extern ad_object_new
extern ad_object_clone
extern ad_list_error
extern ad_optional_error
extern ad_parse_arguments
extern ad_try_begin
extern ad_try_end
extern ad_has_error
extern ad_is_trying
extern ad_package_call

extern ad_gc_enter
extern ad_gc_leave
extern ad_gc_collect

section .text
main:
    sub rsp, 8
    mov rcx, rdi
    mov rdx, rsi
    call ad_cli_main
    xor edi, edi
    call ad_exit

ad_exit_error:
    mov edi, eax
    call ad_exit

ad_linux_exit:
    mov edi, ecx
    jmp ad_exit

ad_linux_evaluate:
    mov rdi, rcx
    sub rsp, 8
    call ad_evaluate
    add rsp, 8
    ret

ad_linux_print:
    mov rdi, rcx
    mov esi, edx
    mov edx, r8d
    sub rsp, 8
    call ad_print
    add rsp, 8
    ret

ad_linux_message:
    mov rdi, rcx
    mov esi, edx
    mov edx, r8d
    sub rsp, 8
    call ad_message
    add rsp, 8
    ret

ad_linux_object_new:
    mov edi, ecx
    sub rsp, 8
    call ad_object_new
    add rsp, 8
    ret

ad_linux_object_clone:
    mov rdi, rcx
    mov esi, edx
    sub rsp, 8
    call ad_object_clone
    add rsp, 8
    ret

ad_linux_list_error:
    mov rdi, rcx
    mov rsi, rdx
    mov edx, r8d
    sub rsp, 8
    call ad_list_error
    add rsp, 8
    ret

ad_linux_optional_error:
    mov edi, ecx
    sub rsp, 8
    call ad_optional_error
    add rsp, 8
    ret

ad_linux_parse_arguments:
    mov rdi, rcx
    mov rsi, rdx
    mov rdx, r8
    mov rcx, r9
    mov r8, [rsp + 40]
    sub rsp, 8
    call ad_parse_arguments
    add rsp, 8
    ret

ad_linux_try_begin:
    sub rsp, 8
    call ad_try_begin
    add rsp, 8
    ret

ad_linux_try_end:
    mov rdi, rcx
    sub rsp, 8
    call ad_try_end
    add rsp, 8
    ret

ad_linux_has_error:
    sub rsp, 8
    call ad_has_error
    add rsp, 8
    ret

ad_linux_is_trying:
    sub rsp, 8
    call ad_is_trying
    add rsp, 8
    ret

ad_linux_package_call:
    mov rdi, rcx
    sub rsp, 8
    call ad_package_call
    add rsp, 8
    ret

ad_linux_gc_enter:
    mov rdi, rcx
    mov rsi, rdx
    jmp ad_gc_enter

ad_linux_gc_leave:
    jmp ad_gc_leave

ad_linux_gc_collect:
    jmp ad_gc_collect

ad_linux_input:
    sub rsp, 8
    mov rdi, rcx
    mov rsi, rdx
    call ad_input
    add rsp, 8
    ret
ad_cli_main:
    push rbp
    mov rbp, rsp
    sub rsp, 64
    lea r8, [rel ad_argument_specs]
    mov r9d, 0
    lea rax, [rbp - 16]
    mov [rsp + 32], rax
    call ad_linux_parse_arguments
    test eax, eax
    jnz ad_exit_error
    call ad_fun_main
    mov rsp, rbp
    pop rbp
    ret

ad_fun_admod__std__collections__HashMap__generic__string__int____new__:
    push rbp
    mov rbp, rsp
    mov r11, 144
ad_probe_admod__std__collections__HashMap__generic__string__int____new__:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int____new__
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int____new__
ad_tail_admod__std__collections__HashMap__generic__string__int____new__:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 7
ad_zero_admod__std__collections__HashMap__generic__string__int____new__:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int____new__
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int____new__
ad_roots_admod__std__collections__HashMap__generic__string__int____new__:
    lea rcx, [rbp - 112]
    mov rdx, 7
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov qword [rbp - 48], 0
    mov qword [rbp - 40], 0
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov dword [rbp - 48], 100
    mov dword [rbp - 44], 96
    mov dword [rbp - 40], 16
    mov dword [rbp - 36], 3
    lea rcx, [rbp - 112]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int____new__
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    lea rax, [rbp - 32]
    mov r11, 6
ad_clear_temps_0:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_0
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int____new__
ad_error_admod__std__collections__HashMap__generic__string__int____new__:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int____new__
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int____new__:
    call ad_linux_gc_leave
    xor eax, eax
    xor edx, edx
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__insert:
    push rbp
    mov rbp, rsp
    mov r11, 224
ad_probe_admod__std__collections__HashMap__generic__string__int__insert:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__insert
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__insert
ad_tail_admod__std__collections__HashMap__generic__string__int__insert:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 12
ad_zero_admod__std__collections__HashMap__generic__string__int__insert:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__insert
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__insert
ad_roots_admod__std__collections__HashMap__generic__string__int__insert:
    lea rcx, [rbp - 192]
    mov rdx, 12
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp + 48]
    mov rdx, [rbp + 56]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov qword [rbp - 192], 0
    mov qword [rbp - 184], 0
    mov qword [rbp - 176], 0
    mov qword [rbp - 168], 0
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 192], rax
    mov [rbp - 184], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 176], rax
    mov [rbp - 168], rdx
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov dword [rbp - 128], 101
    mov dword [rbp - 124], 96
    mov dword [rbp - 120], 16
    mov dword [rbp - 116], 4
    lea rcx, [rbp - 192]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__insert
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rbp - 80]
    mov r11, 8
ad_clear_temps_1:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_1
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__insert
ad_error_admod__std__collections__HashMap__generic__string__int__insert:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__insert
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__insert:
    call ad_linux_gc_leave
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__get:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashMap__generic__string__int__get:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__get
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__get
ad_tail_admod__std__collections__HashMap__generic__string__int__get:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashMap__generic__string__int__get:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__get
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__get
ad_roots_admod__std__collections__HashMap__generic__string__int__get:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 102
    mov dword [rbp - 92], 96
    mov dword [rbp - 88], 16
    mov dword [rbp - 84], 5
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__get
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 7
ad_clear_temps_2:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_2
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__get
ad_error_admod__std__collections__HashMap__generic__string__int__get:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__get
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__get:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__get_or:
    push rbp
    mov rbp, rsp
    mov r11, 224
ad_probe_admod__std__collections__HashMap__generic__string__int__get_or:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__get_or
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__get_or
ad_tail_admod__std__collections__HashMap__generic__string__int__get_or:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 12
ad_zero_admod__std__collections__HashMap__generic__string__int__get_or:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__get_or
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__get_or
ad_roots_admod__std__collections__HashMap__generic__string__int__get_or:
    lea rcx, [rbp - 192]
    mov rdx, 12
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp + 48]
    mov rdx, [rbp + 56]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov qword [rbp - 192], 0
    mov qword [rbp - 184], 0
    mov qword [rbp - 176], 0
    mov qword [rbp - 168], 0
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 192], rax
    mov [rbp - 184], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 176], rax
    mov [rbp - 168], rdx
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov dword [rbp - 128], 103
    mov dword [rbp - 124], 96
    mov dword [rbp - 120], 16
    mov dword [rbp - 116], 6
    lea rcx, [rbp - 192]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__get_or
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rbp - 80]
    mov r11, 8
ad_clear_temps_3:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_3
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__get_or
ad_error_admod__std__collections__HashMap__generic__string__int__get_or:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__get_or
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__get_or:
    call ad_linux_gc_leave
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__contains_key:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashMap__generic__string__int__contains_key:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__contains_key
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__contains_key
ad_tail_admod__std__collections__HashMap__generic__string__int__contains_key:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashMap__generic__string__int__contains_key:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__contains_key
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__contains_key
ad_roots_admod__std__collections__HashMap__generic__string__int__contains_key:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 104
    mov dword [rbp - 92], 96
    mov dword [rbp - 88], 16
    mov dword [rbp - 84], 7
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__contains_key
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 7
ad_clear_temps_4:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_4
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__contains_key
ad_error_admod__std__collections__HashMap__generic__string__int__contains_key:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__contains_key
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__contains_key:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__remove:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashMap__generic__string__int__remove:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__remove
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__remove
ad_tail_admod__std__collections__HashMap__generic__string__int__remove:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashMap__generic__string__int__remove:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__remove
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__remove
ad_roots_admod__std__collections__HashMap__generic__string__int__remove:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 105
    mov dword [rbp - 92], 96
    mov dword [rbp - 88], 16
    mov dword [rbp - 84], 8
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__remove
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 7
ad_clear_temps_5:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_5
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__remove
ad_error_admod__std__collections__HashMap__generic__string__int__remove:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__remove
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__remove:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__len:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashMap__generic__string__int__len:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__len
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__len
ad_tail_admod__std__collections__HashMap__generic__string__int__len:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashMap__generic__string__int__len:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__len
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__len
ad_roots_admod__std__collections__HashMap__generic__string__int__len:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 9
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__len
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_6:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_6
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__len
ad_error_admod__std__collections__HashMap__generic__string__int__len:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__len
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__len:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__length:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashMap__generic__string__int__length:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__length
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__length
ad_tail_admod__std__collections__HashMap__generic__string__int__length:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashMap__generic__string__int__length:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__length
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__length
ad_roots_admod__std__collections__HashMap__generic__string__int__length:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 10
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__length
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_7:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_7
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__length
ad_error_admod__std__collections__HashMap__generic__string__int__length:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__length
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__length:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__is_empty:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashMap__generic__string__int__is_empty:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__is_empty
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__is_empty
ad_tail_admod__std__collections__HashMap__generic__string__int__is_empty:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashMap__generic__string__int__is_empty:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__is_empty
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__is_empty
ad_roots_admod__std__collections__HashMap__generic__string__int__is_empty:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 11
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__is_empty
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 7
    mov dword [rbp - 92], 64
    mov dword [rbp - 88], 64
    mov dword [rbp - 84], 0
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__is_empty
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 8
ad_clear_temps_8:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_8
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__is_empty
ad_error_admod__std__collections__HashMap__generic__string__int__is_empty:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__is_empty
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__is_empty:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__clear:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashMap__generic__string__int__clear:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__clear
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__clear
ad_tail_admod__std__collections__HashMap__generic__string__int__clear:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashMap__generic__string__int__clear:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__clear
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__clear
ad_roots_admod__std__collections__HashMap__generic__string__int__clear:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 107
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 12
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__clear
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_9:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_9
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__clear
ad_error_admod__std__collections__HashMap__generic__string__int__clear:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__clear
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__clear:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__keys:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashMap__generic__string__int__keys:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__keys
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__keys
ad_tail_admod__std__collections__HashMap__generic__string__int__keys:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashMap__generic__string__int__keys:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__keys
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__keys
ad_roots_admod__std__collections__HashMap__generic__string__int__keys:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 108
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 13
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__keys
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 56]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_10:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_10
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__keys
ad_error_admod__std__collections__HashMap__generic__string__int__keys:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__keys
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__keys:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashMap__generic__string__int__values:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashMap__generic__string__int__values:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashMap__generic__string__int__values
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashMap__generic__string__int__values
ad_tail_admod__std__collections__HashMap__generic__string__int__values:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashMap__generic__string__int__values:
    test r11, r11
    jz ad_roots_admod__std__collections__HashMap__generic__string__int__values
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashMap__generic__string__int__values
ad_roots_admod__std__collections__HashMap__generic__string__int__values:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 109
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 16
    mov dword [rbp - 52], 14
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashMap__generic__string__int__values
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 56]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_11:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_11
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashMap__generic__string__int__values
ad_error_admod__std__collections__HashMap__generic__string__int__values:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashMap__generic__string__int__values
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashMap__generic__string__int__values:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string____new__:
    push rbp
    mov rbp, rsp
    mov r11, 144
ad_probe_admod__std__collections__HashSet__generic__string____new__:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string____new__
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string____new__
ad_tail_admod__std__collections__HashSet__generic__string____new__:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 7
ad_zero_admod__std__collections__HashSet__generic__string____new__:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string____new__
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string____new__
ad_roots_admod__std__collections__HashSet__generic__string____new__:
    lea rcx, [rbp - 112]
    mov rdx, 7
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov qword [rbp - 48], 0
    mov qword [rbp - 40], 0
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov dword [rbp - 48], 100
    mov dword [rbp - 44], 96
    mov dword [rbp - 40], 104
    mov dword [rbp - 36], 18
    lea rcx, [rbp - 112]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string____new__
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    lea rax, [rbp - 32]
    mov r11, 6
ad_clear_temps_12:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_12
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string____new__
ad_error_admod__std__collections__HashSet__generic__string____new__:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string____new__
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string____new__:
    call ad_linux_gc_leave
    xor eax, eax
    xor edx, edx
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__insert:
    push rbp
    mov rbp, rsp
    mov r11, 208
ad_probe_admod__std__collections__HashSet__generic__string__insert:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__insert
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__insert
ad_tail_admod__std__collections__HashSet__generic__string__insert:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 11
ad_zero_admod__std__collections__HashSet__generic__string__insert:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__insert
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__insert
ad_roots_admod__std__collections__HashSet__generic__string__insert:
    lea rcx, [rbp - 176]
    mov rdx, 11
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 1
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov qword [rbp - 176], 0
    mov qword [rbp - 168], 0
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 176], rax
    mov [rbp - 168], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 112], 101
    mov dword [rbp - 108], 96
    mov dword [rbp - 104], 104
    mov dword [rbp - 100], 19
    lea rcx, [rbp - 176]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__insert
    mov rax, [rbp - 128]
    mov rdx, [rbp - 120]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_13:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_13
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__insert
ad_error_admod__std__collections__HashSet__generic__string__insert:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__insert
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__insert:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__contains:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashSet__generic__string__contains:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__contains
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__contains
ad_tail_admod__std__collections__HashSet__generic__string__contains:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashSet__generic__string__contains:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__contains
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__contains
ad_roots_admod__std__collections__HashSet__generic__string__contains:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 104
    mov dword [rbp - 92], 96
    mov dword [rbp - 88], 104
    mov dword [rbp - 84], 20
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__contains
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 7
ad_clear_temps_14:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_14
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__contains
ad_error_admod__std__collections__HashSet__generic__string__contains:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__contains
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__contains:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__remove:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashSet__generic__string__remove:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__remove
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__remove
ad_tail_admod__std__collections__HashSet__generic__string__remove:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashSet__generic__string__remove:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__remove
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__remove
ad_roots_admod__std__collections__HashSet__generic__string__remove:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp + 32]
    mov rdx, [rbp + 40]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 105
    mov dword [rbp - 92], 96
    mov dword [rbp - 88], 104
    mov dword [rbp - 84], 21
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__remove
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    lea rax, [rbp - 64]
    mov r11, 7
ad_clear_temps_15:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_15
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__remove
ad_error_admod__std__collections__HashSet__generic__string__remove:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__remove
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__remove:
    call ad_linux_gc_leave
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__len:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashSet__generic__string__len:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__len
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__len
ad_tail_admod__std__collections__HashSet__generic__string__len:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashSet__generic__string__len:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__len
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__len
ad_roots_admod__std__collections__HashSet__generic__string__len:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 104
    mov dword [rbp - 52], 22
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__len
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_16:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_16
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__len
ad_error_admod__std__collections__HashSet__generic__string__len:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__len
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__len:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__length:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashSet__generic__string__length:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__length
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__length
ad_tail_admod__std__collections__HashSet__generic__string__length:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashSet__generic__string__length:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__length
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__length
ad_roots_admod__std__collections__HashSet__generic__string__length:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 104
    mov dword [rbp - 52], 23
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__length
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_17:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_17
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__length
ad_error_admod__std__collections__HashSet__generic__string__length:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__length
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__length:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__is_empty:
    push rbp
    mov rbp, rsp
    mov r11, 192
ad_probe_admod__std__collections__HashSet__generic__string__is_empty:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__is_empty
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__is_empty
ad_tail_admod__std__collections__HashSet__generic__string__is_empty:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 10
ad_zero_admod__std__collections__HashSet__generic__string__is_empty:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__is_empty
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__is_empty
ad_roots_admod__std__collections__HashSet__generic__string__is_empty:
    lea rcx, [rbp - 160]
    mov rdx, 10
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 106
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 104
    mov dword [rbp - 52], 24
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__is_empty
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov qword [rbp - 160], 0
    mov qword [rbp - 152], 0
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 96], 7
    mov dword [rbp - 92], 64
    mov dword [rbp - 88], 64
    mov dword [rbp - 84], 0
    lea rcx, [rbp - 160]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__is_empty
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 8
ad_clear_temps_18:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_18
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__is_empty
ad_error_admod__std__collections__HashSet__generic__string__is_empty:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__is_empty
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__is_empty:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__clear:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashSet__generic__string__clear:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__clear
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__clear
ad_tail_admod__std__collections__HashSet__generic__string__clear:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashSet__generic__string__clear:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__clear
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__clear
ad_roots_admod__std__collections__HashSet__generic__string__clear:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 107
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 104
    mov dword [rbp - 52], 25
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__clear
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_19:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_19
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__clear
ad_error_admod__std__collections__HashSet__generic__string__clear:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__clear
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__clear:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_admod__std__collections__HashSet__generic__string__values:
    push rbp
    mov rbp, rsp
    mov r11, 160
ad_probe_admod__std__collections__HashSet__generic__string__values:
    cmp r11, 4096
    jb ad_tail_admod__std__collections__HashSet__generic__string__values
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_admod__std__collections__HashSet__generic__string__values
ad_tail_admod__std__collections__HashSet__generic__string__values:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 8
ad_zero_admod__std__collections__HashSet__generic__string__values:
    test r11, r11
    jz ad_roots_admod__std__collections__HashSet__generic__string__values
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_admod__std__collections__HashSet__generic__string__values
ad_roots_admod__std__collections__HashSet__generic__string__values:
    lea rcx, [rbp - 128]
    mov rdx, 8
    call ad_linux_gc_enter
    mov rax, [rbp + 16]
    mov rdx, [rbp + 24]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov qword [rbp - 64], 0
    mov qword [rbp - 56], 0
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov dword [rbp - 64], 108
    mov dword [rbp - 60], 96
    mov dword [rbp - 56], 104
    mov dword [rbp - 52], 26
    lea rcx, [rbp - 128]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_admod__std__collections__HashSet__generic__string__values
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 56]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 48]
    mov r11, 6
ad_clear_temps_20:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_20
    call ad_linux_gc_collect
    jmp ad_return_admod__std__collections__HashSet__generic__string__values
ad_error_admod__std__collections__HashSet__generic__string__values:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_admod__std__collections__HashSet__generic__string__values
    mov ecx, 2
    call ad_linux_exit
ad_return_admod__std__collections__HashSet__generic__string__values:
    call ad_linux_gc_leave
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov rsp, rbp
    pop rbp
    ret
ad_fun_main:
    push rbp
    mov rbp, rsp
    mov r11, 208
ad_probe_main:
    cmp r11, 4096
    jb ad_tail_main
    sub rsp, 4096
    test byte [rsp], 0
    sub r11, 4096
    jmp ad_probe_main
ad_tail_main:
    sub rsp, r11
    test byte [rsp], 0
    mov rax, rbp
    mov r11, 11
ad_zero_main:
    test r11, r11
    jz ad_roots_main
    sub rax, 16
    mov qword [rax], 0
    mov qword [rax + 8], 0
    dec r11
    jmp ad_zero_main
ad_roots_main:
    lea rcx, [rbp - 176]
    mov rdx, 11
    call ad_linux_gc_enter
    mov rax, 0
    mov rdx, 0
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 56]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 72]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 88]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov ecx, 5
    call ad_linux_object_new
    xor edx, edx
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [r11 + 0], rax
    mov [r11 + 8], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [r11 + 16], rax
    mov [r11 + 24], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [r11 + 32], rax
    mov [r11 + 40], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [r11 + 48], rax
    mov [r11 + 56], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 128]
    mov rdx, [rbp - 120]
    mov [r11 + 64], rax
    mov [r11 + 72], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    sub rsp, 16
    mov rax, [rbp - 160]
    mov rdx, [rbp - 152]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int____new__
    add rsp, 16
    mov [rbp - 176], rax
    mov [rbp - 168], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 176]
    mov rdx, [rbp - 168]
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 80], 110
    mov dword [rbp - 76], 96
    mov dword [rbp - 72], 16
    mov dword [rbp - 68], 0
    lea rcx, [rbp - 144]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 16], rax
    mov [rbp - 8], rdx
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_21:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_21
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_0]
    mov rdx, 3
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 42
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    sub rsp, 48
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rsp + 32], rax
    mov [rsp + 40], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int__insert
    add rsp, 48
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_22:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_22
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_1]
    mov rdx, 3
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 43
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    sub rsp, 48
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rsp + 32], rax
    mov [rsp + 40], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int__insert
    add rsp, 48
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_23:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_23
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_2]
    mov rdx, 3
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    sub rsp, 32
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int__get
    add rsp, 32
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rcx, [rbp - 64]
    mov edx, 131
    mov r8d, 1
    call ad_linux_print
    test eax, eax
    jnz ad_error_main
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_24:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_24
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_3]
    mov rdx, 7
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    sub rsp, 32
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int__get
    add rsp, 32
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rcx, [rbp - 64]
    mov edx, 131
    mov r8d, 1
    call ad_linux_print
    test eax, eax
    jnz ad_error_main
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_25:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_25
    call ad_linux_gc_collect
    mov rax, [rbp - 16]
    mov rdx, [rbp - 8]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_4]
    mov rdx, 7
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    sub rsp, 48
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rsp + 32], rax
    mov [rsp + 40], rdx
    call ad_fun_admod__std__collections__HashMap__generic__string__int__get_or
    add rsp, 48
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rcx, [rbp - 64]
    mov edx, 16
    mov r8d, 1
    call ad_linux_print
    test eax, eax
    jnz ad_error_main
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_26:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_26
    call ad_linux_gc_collect
    mov rax, 0
    mov rdx, 0
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 56]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 72]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov rcx, rax
    call ad_linux_object_clone
    mov rdx, [rbp - 88]
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 112], rax
    mov [rbp - 104], rdx
    mov rax, 0
    mov rdx, 0
    mov [rbp - 128], rax
    mov [rbp - 120], rdx
    mov ecx, 5
    call ad_linux_object_new
    xor edx, edx
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [r11 + 0], rax
    mov [r11 + 8], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [r11 + 16], rax
    mov [r11 + 24], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [r11 + 32], rax
    mov [r11 + 40], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 112]
    mov rdx, [rbp - 104]
    mov [r11 + 48], rax
    mov [r11 + 56], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov r11, rax
    mov rax, [rbp - 128]
    mov rdx, [rbp - 120]
    mov [r11 + 64], rax
    mov [r11 + 72], rdx
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 160], rax
    mov [rbp - 152], rdx
    sub rsp, 16
    mov rax, [rbp - 160]
    mov rdx, [rbp - 152]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    call ad_fun_admod__std__collections__HashSet__generic__string____new__
    add rsp, 16
    mov [rbp - 176], rax
    mov [rbp - 168], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 176]
    mov rdx, [rbp - 168]
    mov rax, [rbp - 144]
    mov rdx, [rbp - 136]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    mov qword [rbp - 144], 0
    mov qword [rbp - 136], 0
    mov qword [rbp - 128], 0
    mov qword [rbp - 120], 0
    mov qword [rbp - 112], 0
    mov qword [rbp - 104], 0
    mov qword [rbp - 96], 0
    mov qword [rbp - 88], 0
    mov qword [rbp - 80], 0
    mov qword [rbp - 72], 0
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rbp - 144], rax
    mov [rbp - 136], rdx
    mov dword [rbp - 80], 110
    mov dword [rbp - 76], 96
    mov dword [rbp - 72], 104
    mov dword [rbp - 68], 0
    lea rcx, [rbp - 144]
    call ad_linux_evaluate
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    mov [rbp - 32], rax
    mov [rbp - 24], rdx
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_27:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_27
    call ad_linux_gc_collect
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_5]
    mov rdx, 3
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    sub rsp, 32
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    call ad_fun_admod__std__collections__HashSet__generic__string__insert
    add rsp, 32
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_28:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_28
    call ad_linux_gc_collect
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rax, [rel ad_string_6]
    mov rdx, 3
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    sub rsp, 32
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rsp + 16], rax
    mov [rsp + 24], rdx
    call ad_fun_admod__std__collections__HashSet__generic__string__insert
    add rsp, 32
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 96]
    mov rdx, [rbp - 88]
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_29:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_29
    call ad_linux_gc_collect
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    sub rsp, 16
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    call ad_fun_admod__std__collections__HashSet__generic__string__len
    add rsp, 16
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    lea rcx, [rbp - 64]
    mov edx, 64
    mov r8d, 1
    call ad_linux_print
    test eax, eax
    jnz ad_error_main
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_30:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_30
    call ad_linux_gc_collect
    mov rax, [rbp - 32]
    mov rdx, [rbp - 24]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    sub rsp, 16
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov [rsp + 0], rax
    mov [rsp + 8], rdx
    call ad_fun_admod__std__collections__HashSet__generic__string__values
    add rsp, 16
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    call ad_linux_has_error
    test eax, eax
    jnz ad_error_main
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    mov [rbp - 64], rax
    mov [rbp - 56], rdx
    xor eax, eax
    xor edx, edx
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
ad_for_each_condition_31:
    call ad_linux_gc_collect
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    cmp rax, [rbp - 56]
    jae ad_loop_end_33
    mov rax, [rbp - 64]
    mov rdx, [rbp - 56]
    mov r11, rax
    mov rax, [rbp - 80]
    mov rdx, [rbp - 72]
    shl rax, 4
    add r11, rax
    mov rax, [r11]
    mov rdx, [r11 + 8]
    mov [rbp - 48], rax
    mov [rbp - 40], rdx
    mov rax, [rbp - 48]
    mov rdx, [rbp - 40]
    mov [rbp - 96], rax
    mov [rbp - 88], rdx
    lea rcx, [rbp - 96]
    mov edx, 96
    mov r8d, 1
    call ad_linux_print
    test eax, eax
    jnz ad_error_main
    lea rax, [rbp - 96]
    mov r11, 6
ad_clear_temps_34:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_34
    call ad_linux_gc_collect
ad_for_each_increment_32:
    mov rax, [rbp - 80]
    inc rax
    xor edx, edx
    mov [rbp - 80], rax
    mov [rbp - 72], rdx
    jmp ad_for_each_condition_31
ad_loop_end_33:
    lea rax, [rbp - 64]
    mov r11, 8
ad_clear_temps_35:
    mov qword [rax], 0
    mov qword [rax + 8], 0
    sub rax, 16
    dec r11
    jnz ad_clear_temps_35
    call ad_linux_gc_collect
    jmp ad_return_main
ad_error_main:
    call ad_linux_is_trying
    test eax, eax
    jnz ad_return_main
    mov ecx, 2
    call ad_linux_exit
ad_return_main:
    call ad_linux_gc_leave
    xor eax, eax
    xor edx, edx
    mov rsp, rbp
    pop rbp
    ret
section .rdata
ad_string_0:
    db 65, 100, 97
    db 0
ad_string_1:
    db 65, 100, 97
    db 0
ad_string_2:
    db 65, 100, 97
    db 0
ad_string_3:
    db 117, 110, 107, 110, 111, 119, 110
    db 0
ad_string_4:
    db 117, 110, 107, 110, 111, 119, 110
    db 0
ad_string_5:
    db 65, 100, 97
    db 0
ad_string_6:
    db 65, 100, 97
    db 0
ad_argument_specs:
    dq 0
