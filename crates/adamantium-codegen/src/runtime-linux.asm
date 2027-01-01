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
extern ad_enum_variant_error
extern ad_parse_arguments
extern ad_try_begin
extern ad_try_end
extern ad_has_error
extern ad_is_trying
extern ad_package_call

extern ad_owned_hook_typed
extern ad_owned_hook
extern ad_owned_clone
extern ad_owned_class_init
extern ad_owned_contain
extern ad_owned_capture_value
extern ad_owned_capture
extern ad_owned_remove
extern ad_owned_list_store
extern ad_owned_heap_field_store
extern ad_owned_field_store
extern ad_owned_finish
extern ad_owned_class_hook
extern ad_owned_layout
extern ad_owned_enum_layout
extern ad_owned_enum_init
extern ad_owned_return_typed
extern ad_owned_return
extern ad_owned_enter
extern ad_owned_leave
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

ad_linux_owned_enter:
    sub rsp, 8
    call ad_owned_enter
    add rsp, 8
    ret

ad_linux_owned_leave:
    mov rdi, rcx
    sub rsp, 8
    call ad_owned_leave
    add rsp, 8
    ret

ad_linux_owned_return:
    mov rdi, rcx
    mov rsi, rdx
    sub rsp, 8
    call ad_owned_return
    add rsp, 8
    ret

ad_linux_owned_hook:
    mov rdi, rcx
    mov rsi, rdx
    sub rsp, 8
    call ad_owned_hook
    add rsp, 8
    ret

ad_linux_owned_clone:
    mov rdi, rcx
    mov rsi, rdx
    mov edx, r8d
    sub rsp, 8
    call ad_owned_clone
    add rsp, 8
    ret

ad_linux_owned_remove:
    mov rdi, rcx
    sub rsp, 8
    call ad_owned_remove
    add rsp, 8
    ret

ad_linux_owned_list_store:
    mov rdi, rcx
    mov rsi, rdx
    mov rdx, r8
    mov ecx, r9d
    sub rsp, 8
    call ad_owned_list_store
    add rsp, 8
    ret

ad_linux_owned_field_store:
    mov rdi, rcx
    mov rsi, rdx
    mov rdx, r8
    mov ecx, r9d
    sub rsp, 8
    call ad_owned_field_store
    add rsp, 8
    ret

ad_linux_owned_finish:
    mov rdi, rcx
    mov rsi, rdx
    mov edx, r8d
    sub rsp, 8
    call ad_owned_finish
    add rsp, 8
    ret

ad_linux_owned_class_hook:
    push rbp
    mov rbp, rsp
    mov edi, ecx
    mov rsi, rdx
    call ad_owned_class_hook
    pop rbp
    ret
ad_linux_owned_layout:
    mov edi, ecx
    mov rsi, rdx
    mov rdx, r8
    sub rsp, 8
    call ad_owned_layout
    add rsp, 8
    ret

ad_linux_owned_enum_layout:
    mov edi, ecx
    mov esi, edx
    mov rdx, r8
    mov rcx, r9
    sub rsp, 8
    call ad_owned_enum_layout
    add rsp, 8
    ret

ad_linux_owned_enum_init:
    mov rdi, rcx
    mov esi, edx
    mov edx, r8d
    sub rsp, 8
    call ad_owned_enum_init
    add rsp, 8
    ret

ad_linux_enum_variant_error:
    mov edi, ecx
    mov esi, edx
    sub rsp, 8
    call ad_enum_variant_error
    add rsp, 8
    ret

ad_linux_owned_return_typed:
    mov rdi, rcx
    mov rsi, rdx
    mov edx, r8d
    sub rsp, 8
    call ad_owned_return_typed
    add rsp, 8
    ret

ad_linux_owned_heap_field_store:
    mov rdi, rcx
    mov rsi, rdx
    mov rdx, r8
    mov ecx, r9d
    sub rsp, 8
    call ad_owned_heap_field_store
    add rsp, 8
    ret

ad_linux_owned_capture:
    mov rdi, rcx
    sub rsp, 8
    call ad_owned_capture
    add rsp, 8
    ret

ad_linux_owned_hook_typed:
    mov rdi, rcx
    mov rsi, rdx
    mov edx, r8d
    sub rsp, 8
    call ad_owned_hook_typed
    add rsp, 8
    ret

ad_linux_owned_class_init:
    mov rdi, rcx
    mov esi, edx
    sub rsp, 8
    call ad_owned_class_init
    add rsp, 8
    ret

ad_linux_owned_contain:
    mov rdi, rcx
    mov esi, edx
    sub rsp, 8
    call ad_owned_contain
    add rsp, 8
    ret

ad_linux_owned_capture_value:
    mov rdi, rcx
    mov esi, edx
    sub rsp, 8
    call ad_owned_capture_value
    add rsp, 8
    ret
