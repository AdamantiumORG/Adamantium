pub const MAGIC: &[u8; 4] = b"\0asm";

pub const ABI: &str = "wasi-command-v1";
pub const WASI_MODULE: &str = "wasi_snapshot_preview1";
pub const MAX_MODULE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_MEMORY_PAGES: u64 = 4096;
pub const MAX_TABLES: usize = 8;
pub const MAX_TABLE_ELEMENTS: u64 = 1_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleInfo {
    pub exported_functions: Vec<String>,
    pub imports_wasi: bool,
}

pub fn is_module(bytes: &[u8]) -> bool {
    let _abi_type = adamantium_types::PrimitiveType::Int;
    wasmparser::Validator::new().validate_all(bytes).is_ok()
}

pub fn validate_package(bytes: &[u8]) -> Result<ModuleInfo, String> {
    use wasmparser::{Encoding, ExternalKind, Parser, Payload, TypeRef, Validator};

    if bytes.len() > MAX_MODULE_BYTES {
        return Err(format!(
            "package module is {} bytes; the limit is {MAX_MODULE_BYTES} bytes",
            bytes.len()
        ));
    }
    Validator::new()
        .validate_all(bytes)
        .map_err(|error| format!("invalid WebAssembly module: {error}"))?;
    let mut functions = Vec::new();
    let mut imports_wasi = false;
    let mut memories = 0;
    let mut tables = 0;
    let mut types = Vec::new();
    let mut function_types = Vec::new();
    let mut start = None;
    for payload in Parser::new(0).parse_all(bytes) {
        match payload.map_err(|error| format!("invalid WebAssembly module: {error}"))? {
            Payload::Version { encoding, .. } if encoding != Encoding::Module => {
                return Err("WebAssembly components cannot be used as Adamantium packages".into());
            }
            Payload::TypeSection(section) => {
                for ty in section.into_iter_err_on_gc_types() {
                    types.push(ty.map_err(|error| format!("unsupported WASM type: {error}"))?);
                }
            }
            Payload::FunctionSection(section) => {
                for ty in section {
                    function_types
                        .push(ty.map_err(|error| format!("invalid WASM function: {error}"))?);
                }
            }
            Payload::TableSection(section) => {
                for table in section {
                    tables += 1;
                    let table = table.map_err(|error| format!("invalid WASM table: {error}"))?;
                    if table.ty.table64 || table.ty.initial > MAX_TABLE_ELEMENTS {
                        return Err(format!(
                            "package table exceeds the {MAX_TABLE_ELEMENTS} element limit"
                        ));
                    }
                }
            }
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import.map_err(|error| format!("invalid WASM import: {error}"))?;
                    if import.module != WASI_MODULE {
                        return Err(format!(
                            "unsupported WASM import module '{}'; only {WASI_MODULE} is allowed",
                            import.module
                        ));
                    }
                    imports_wasi = true;
                    match import.ty {
                        TypeRef::Func(ty) if supported_wasi_import(import.name) => {
                            function_types.push(ty)
                        }
                        _ => return Err(format!("unsupported WASI import '{}'", import.name)),
                    }
                }
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    memories += 1;
                    validate_memory(
                        memory.map_err(|error| format!("invalid WASM memory: {error}"))?,
                    )?;
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|error| format!("invalid WASM export: {error}"))?;
                    if export.kind == ExternalKind::Func {
                        functions.push(export.name.to_string());
                        if export.name == "_start" {
                            start = Some(export.index as usize);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if memories > 1 {
        return Err("package may define at most one memory".into());
    }
    if tables > MAX_TABLES {
        return Err(format!("package may define at most {MAX_TABLES} tables"));
    }
    if let Some(start) = start {
        let ty = &types[function_types[start] as usize];
        if !ty.params().is_empty() || !ty.results().is_empty() {
            return Err("package '_start' signature must be () -> ()".into());
        }
    }
    functions.sort();
    functions.dedup();
    if !functions.iter().any(|name| name == "_start") {
        return Err("wasi-command-v1 package must export a '_start' function".into());
    }
    Ok(ModuleInfo {
        exported_functions: functions,
        imports_wasi,
    })
}

fn validate_memory(memory: wasmparser::MemoryType) -> Result<(), String> {
    if memory.memory64 {
        return Err("memory64 is not supported by the package ABI".into());
    }
    if memory.initial > MAX_MEMORY_PAGES {
        return Err(format!(
            "package memory starts at {} pages; the limit is {MAX_MEMORY_PAGES}",
            memory.initial
        ));
    }
    match memory.maximum {
        Some(maximum) if maximum <= MAX_MEMORY_PAGES => Ok(()),
        Some(maximum) => Err(format!(
            "package memory can grow to {maximum} pages; the limit is {MAX_MEMORY_PAGES}"
        )),
        None => Ok(()),
    }
}

fn supported_wasi_import(name: &str) -> bool {
    matches!(
        name,
        "args_get"
            | "args_sizes_get"
            | "environ_get"
            | "environ_sizes_get"
            | "clock_res_get"
            | "clock_time_get"
            | "fd_advise"
            | "fd_allocate"
            | "fd_close"
            | "fd_datasync"
            | "fd_fdstat_get"
            | "fd_fdstat_set_flags"
            | "fd_fdstat_set_rights"
            | "fd_filestat_get"
            | "fd_filestat_set_size"
            | "fd_filestat_set_times"
            | "fd_pread"
            | "fd_prestat_get"
            | "fd_prestat_dir_name"
            | "fd_pwrite"
            | "fd_read"
            | "fd_readdir"
            | "fd_renumber"
            | "fd_seek"
            | "fd_sync"
            | "fd_tell"
            | "fd_write"
            | "path_create_directory"
            | "path_filestat_get"
            | "path_filestat_set_times"
            | "path_link"
            | "path_open"
            | "path_readlink"
            | "path_remove_directory"
            | "path_rename"
            | "path_symlink"
            | "path_unlink_file"
            | "poll_oneoff"
            | "proc_exit"
            | "proc_raise"
            | "sched_yield"
            | "random_get"
            | "sock_accept"
            | "sock_recv"
            | "sock_send"
            | "sock_shutdown"
    )
}
