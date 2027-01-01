; Adamantium Windows x64 entry point and typed runtime calls.
bits 64
default rel
global main
extern SetConsoleOutputCP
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
extern ad_enum_variant_error
extern ad_owned_return_typed
extern ad_owned_return
extern ad_owned_enter
extern ad_owned_leave
extern ad_gc_enter
extern ad_gc_leave
extern ad_gc_collect

section .text
main:
    sub rsp, 56
    mov [rsp + 40], rcx
    mov [rsp + 48], rdx
    mov ecx, 65001
    call SetConsoleOutputCP
    mov rcx, [rsp + 40]
    mov rdx, [rsp + 48]
    call ad_cli_main
    xor ecx, ecx
    call ad_exit

; Runtime helpers return a nonzero exit code on failure.
ad_exit_error:
    mov ecx, eax
    call ad_exit
