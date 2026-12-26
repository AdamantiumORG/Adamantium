use super::*;
use std::io::Read;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmi_wasi::{
    WasiCtx, WasiCtxBuilder, add_to_linker, ambient_authority, wasi_common::pipe::WritePipe,
};
const PACKAGE_FUEL: u64 = 10_000_000;
const MAX_PACKAGE_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_PACKAGE_MEMORY_BYTES: usize = 256 * 1024 * 1024;

struct PackageState {
    wasi: WasiCtx,
    limits: StoreLimits,
}

#[repr(C)]
pub struct PackageCall {
    wasm: Value,
    command: Value,
    arguments: [Value; 8],
    types: [u32; 8],
    count: u32,
    result_type: u32,
    filesystem: u32,
    // 0: wasm is a UTF-8 filesystem path; 1: wasm is embedded module bytes.
    reserved: u32,
    output: Value,
}

unsafe fn value_text(value: Value) -> Result<String, String> {
    if value.lo == 0 && value.hi == 0 {
        return Ok(String::new());
    }
    let bytes = unsafe { std::slice::from_raw_parts(value.lo as *const u8, value.hi as usize) };
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|error| format!("invalid UTF-8: {error}"))
}

fn package_result(bytes: &[u8], ty: Type) -> Result<Value, String> {
    if ty == Type::None {
        return Ok(Value::default());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| format!("package returned non-UTF-8 output: {error}"))?;
    if ty == Type::List(Type::CHAR_ID) {
        return Ok(types::managed_string(bytes.to_vec().into_boxed_slice()));
    }
    if ty == Type::Char {
        return types::literal(text, ty);
    }
    let text = text.trim();
    if ty == Type::Bool {
        return match text {
            "true" => Ok(Value { lo: 1, hi: 0 }),
            "false" => Ok(Value::default()),
            _ => Err(format!("package returned invalid bool '{text}'")),
        };
    }
    types::literal(text, ty)
}

/// # Safety
/// `request` must point to an initialized, writable `PackageCall` and all
/// contained strings and embedded module bytes must remain readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_package_call(request: *mut PackageCall) -> u32 {
    let Some(request) = (unsafe { request.as_mut() }) else {
        return 2;
    };
    let result = (|| -> Result<Value, String> {
        if request.count as usize > request.arguments.len() {
            return Err("package call has too many arguments".into());
        }
        if request.filesystem > 2 {
            return Err("package call has an invalid filesystem permission".into());
        }
        let bytes = match request.reserved {
            0 => {
                let file = std::fs::File::open(unsafe { value_text(request.wasm)? })
                    .map_err(|error| error.to_string())?;
                let mut bytes = Vec::new();
                file.take(adamantium_wasm::MAX_MODULE_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                bytes
            }
            1 if request.wasm.hi > adamantium_wasm::MAX_MODULE_BYTES as u64 => {
                return Err("embedded package module exceeds the size limit".into());
            }
            1 if request.wasm.hi == 0 => Vec::new(),
            1 if request.wasm.lo != 0 => {
                // SAFETY: the caller keeps the module bytes readable for this call.
                unsafe {
                    std::slice::from_raw_parts(
                        request.wasm.lo as *const u8,
                        request.wasm.hi as usize,
                    )
                }
                .to_vec()
            }
            1 => return Err("invalid embedded package pointer".into()),
            _ => return Err("invalid package source kind".into()),
        };
        let command = unsafe { value_text(request.command)? };
        let mut arguments = vec!["adamantium-packet".to_owned(), command];
        for index in 0..request.count as usize {
            let ty = Type::from_id(request.types[index]).ok_or("invalid package argument type")?;
            let value = request.arguments[index];
            arguments.push(types::display(value, ty)?);
        }

        let stdout = WritePipe::new(BoundedOutput::default());
        let stderr = WritePipe::new(BoundedOutput::default());
        let mut builder = WasiCtxBuilder::new();
        builder
            .args(&arguments)
            .map_err(|error| error.to_string())?
            .stdout(Box::new(stdout.clone()))
            .stderr(Box::new(stderr.clone()));
        if request.filesystem != 0 {
            let directory = wasmi_wasi::Dir::open_ambient_dir(
                std::env::current_dir().map_err(|error| error.to_string())?,
                ambient_authority(),
            )
            .map_err(|error| error.to_string())?;
            builder
                .preopened_dir(directory, ".")
                .map_err(|error| error.to_string())?;
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        adamantium_wasm::validate_package(&bytes)?;
        let module = Module::new(&engine, &bytes).map_err(|error| error.to_string())?;
        let mut linker: Linker<PackageState> = Linker::new(&engine);
        add_to_linker(&mut linker, |context| &mut context.wasi)
            .map_err(|error| error.to_string())?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_PACKAGE_MEMORY_BYTES)
            .memories(1)
            .tables(adamantium_wasm::MAX_TABLES)
            .table_elements(adamantium_wasm::MAX_TABLE_ELEMENTS as usize)
            .instances(8)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            &engine,
            PackageState {
                wasi: builder.build(),
                limits,
            },
        );
        store.limiter(|state| &mut state.limits);
        store
            .set_fuel(PACKAGE_FUEL)
            .map_err(|error| format!("could not set package execution limit: {error}"))?;
        let execution = linker
            .instantiate_and_start(&mut store, &module)
            .and_then(|instance| {
                instance
                    .get_typed_func::<(), ()>(&store, "_start")?
                    .call(&mut store, ())
            });
        drop(store);
        let stdout = stdout
            .try_into_inner()
            .map_err(|_| "could not read package stdout")?;
        let stderr = stderr
            .try_into_inner()
            .map_err(|_| "could not read package stderr")?;
        if stdout.exceeded || stderr.exceeded {
            return Err("package output limit exceeded".into());
        }
        if let Err(error) = execution
            && error.i32_exit_status() != Some(0)
        {
            let stderr = String::from_utf8_lossy(&stderr.bytes).into_owned();
            return Err(if stderr.trim().is_empty() {
                error.to_string()
            } else {
                stderr
            });
        }
        let result_type =
            Type::from_id(request.result_type).ok_or("invalid package result type")?;
        package_result(&stdout.bytes, result_type)
    })();
    match result {
        Ok(value) => {
            request.output = value;
            0
        }
        Err(error) => {
            report_error(RuntimeError {
                kind: RuntimeErrorKind::Package,
                code: "R004",
                message: error.trim().into(),
                line: None,
            });
            2
        }
    }
}

#[cfg(test)]
mod package_tests {
    use super::*;

    fn text_value(value: &str) -> Value {
        Value {
            lo: value.as_ptr() as u64,
            hi: value.len() as u64,
        }
    }

    #[test]
    fn invokes_a_wasi_package_and_converts_its_result() {
        let directory =
            std::env::temp_dir().join(format!("adamantium-wasm-abi-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("answer.wasm");
        std::fs::write(
            &path,
            wat::parse_str(
                r#"(module
                    (import "wasi_snapshot_preview1" "fd_write"
                        (func $fd_write (param i32 i32 i32 i32) (result i32)))
                    (memory (export "memory") 1)
                    (data (i32.const 16) "42")
                    (func (export "_start")
                        (i32.store (i32.const 0) (i32.const 16))
                        (i32.store (i32.const 4) (i32.const 2))
                        (drop (call $fd_write
                            (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))))"#,
            )
            .unwrap(),
        )
        .unwrap();
        let wasm = path.to_string_lossy();
        let command = "answer";
        let mut request = PackageCall {
            wasm: text_value(&wasm),
            command: text_value(command),
            arguments: [Value::default(); 8],
            types: [0; 8],
            count: 0,
            result_type: Type::I32.id(),
            filesystem: 0,
            reserved: 0,
            output: Value::default(),
        };

        assert_eq!(unsafe { ad_package_call(&mut request) }, 0);
        assert_eq!(request.output.lo as i64, 42);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn stops_packages_that_exhaust_the_execution_budget() {
        let directory =
            std::env::temp_dir().join(format!("adamantium-wasm-fuel-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("loop.wasm");
        std::fs::write(
            &path,
            wat::parse_str(
                r#"(module
                    (func (export "_start")
                        (loop $forever (br $forever))))"#,
            )
            .unwrap(),
        )
        .unwrap();
        let wasm = path.to_string_lossy();
        let mut request = PackageCall {
            wasm: text_value(&wasm),
            command: text_value("loop"),
            arguments: [Value::default(); 8],
            types: [0; 8],
            count: 0,
            result_type: Type::None.id(),
            filesystem: 0,
            reserved: 0,
            output: Value::default(),
        };

        assert_eq!(unsafe { ad_package_call(&mut request) }, 2);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn table_growth_is_limited_during_execution() {
        let bytes = wat::parse_str(
            r#"(module
            (table 0 funcref)
            (func (export "_start")
                (drop (table.grow (ref.null func) (i32.const 1000001)))))"#,
        )
        .unwrap();
        let mut request = PackageCall {
            wasm: Value {
                lo: bytes.as_ptr() as u64,
                hi: bytes.len() as u64,
            },
            command: text_value("table"),
            arguments: [Value::default(); 8],
            types: [0; 8],
            count: 0,
            result_type: Type::None.id(),
            filesystem: 0,
            reserved: 1,
            output: Value::default(),
        };
        ad_try_begin();
        let status = unsafe { ad_package_call(&mut request) };
        let error = LAST_ERROR.with_borrow_mut(Option::take);
        TRY_DEPTH.set(0);
        assert_eq!(status, 2);
        assert!(error.is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn oversized_package_worker() {
        let Some(path) = std::env::var_os("ADAMANTIUM_OVERSIZED_PACKAGE") else {
            return;
        };
        let path = path.to_str().unwrap();
        let mut request = PackageCall {
            wasm: text_value(path),
            command: text_value("large"),
            arguments: [Value::default(); 8],
            types: [0; 8],
            count: 0,
            result_type: Type::None.id(),
            filesystem: 0,
            reserved: 0,
            output: Value::default(),
        };
        ad_try_begin();
        let status = unsafe { ad_package_call(&mut request) };
        let error = LAST_ERROR.with_borrow_mut(Option::take).unwrap();
        TRY_DEPTH.set(0);
        assert_eq!(status, 2);
        assert!(error.message.contains("the limit is"), "{}", error.message);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn oversized_package_files_are_bounded_before_allocation() {
        let path =
            std::env::temp_dir().join(format!("adamantium-oversized-{}.wasm", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(1024 * 1024 * 1024).unwrap();
        let output = std::process::Command::new("sh")
            .args(["-c", "ulimit -c 0; ulimit -v 524288; exec \"$@\"", "sh"])
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "package::package_tests::oversized_package_worker",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("ADAMANTIUM_OVERSIZED_PACKAGE", &path)
            .output()
            .unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }

    #[test]
    fn string_package_results_reject_invalid_utf8() {
        assert!(
            package_result(b"\xff", Type::List(Type::CHAR_ID))
                .unwrap_err()
                .contains("UTF-8")
        );
    }

    #[test]
    fn package_output_limits_apply_before_execution_finishes() {
        for fd in [1, 2] {
            let bytes = wat::parse_str(format!(r#"(module
                (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 17)
                (func (export "_start")
                    (i32.store (i32.const 0) (i32.const 16))
                    (i32.store (i32.const 4) (i32.const 1048577))
                    (drop (call $write (i32.const {fd}) (i32.const 0) (i32.const 1) (i32.const 8)))
                    (loop $forever (br $forever))))"#)).unwrap();
            let mut request = PackageCall {
                wasm: Value {
                    lo: bytes.as_ptr() as u64,
                    hi: bytes.len() as u64,
                },
                command: text_value("output"),
                arguments: [Value::default(); 8],
                types: [0; 8],
                count: 0,
                result_type: Type::List(Type::CHAR_ID).id(),
                filesystem: 0,
                reserved: 1,
                output: Value::default(),
            };
            ad_try_begin();
            assert_eq!(unsafe { ad_package_call(&mut request) }, 2);
            let error = LAST_ERROR.with_borrow_mut(Option::take).unwrap();
            TRY_DEPTH.set(0);
            assert!(error.message.contains("output limit"), "{}", error.message);
        }
    }

    #[test]
    fn converts_all_supported_result_shapes_and_rejects_invalid_values() {
        assert_eq!(package_result(b"true\n", Type::Bool).unwrap().lo, 1);
        assert_eq!(package_result(b"false", Type::Bool).unwrap().lo, 0);
        assert!(package_result(b"yes", Type::Bool).is_err());
        assert_eq!(package_result(b"", Type::None).unwrap(), Value::default());
        let string = package_result(b"text\n", Type::List(Type::CHAR_ID)).unwrap();
        assert_eq!(
            types::display(string, Type::List(Type::CHAR_ID)).unwrap(),
            "text\n"
        );
    }
}

#[derive(Default)]
struct BoundedOutput {
    bytes: Vec<u8>,
    exceeded: bool,
}

impl Write for BoundedOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_PACKAGE_OUTPUT_BYTES - self.bytes.len() {
            self.exceeded = true;
            return Err(std::io::Error::other("package output limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
