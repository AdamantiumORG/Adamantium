mod package;
pub use package::{PackageCall, ad_package_call};
mod asynchronous;
mod collections;
mod random;
pub mod types;

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char};
use std::io::Write;
use types::{Type, Value};

thread_local! {
    static TRY_DEPTH: Cell<usize> = const { Cell::new(0) };
    static LAST_ERROR: RefCell<Option<RuntimeError>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    Recoverable,
    Panic,
    Package,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub code: &'static str,
    pub message: String,
    pub line: Option<usize>,
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.kind, self.line) {
            (RuntimeErrorKind::Recoverable, Some(line)) => {
                write!(
                    formatter,
                    "Adamantium runtime error at line {line}: {}",
                    self.message
                )
            }
            (RuntimeErrorKind::Recoverable, None) => {
                write!(formatter, "Adamantium runtime error: {}", self.message)
            }
            (RuntimeErrorKind::Panic, Some(line)) => {
                write!(
                    formatter,
                    "Adamantium program panicked at line {line}: {}",
                    self.message
                )
            }
            (RuntimeErrorKind::Panic, None) => {
                write!(formatter, "Adamantium program panicked: {}", self.message)
            }
            (RuntimeErrorKind::Package, _) => {
                write!(formatter, "Adamantium package error: {}", self.message)
            }
        }
    }
}

fn report_error(error: RuntimeError) {
    let handled = TRY_DEPTH.get() != 0;
    if handled {
        LAST_ERROR.with_borrow_mut(|last| *last = Some(error));
    } else {
        eprintln!("{error}");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_try_begin() {
    if TRY_DEPTH.get() == 0 {
        LAST_ERROR.with_borrow_mut(|error| *error = None);
    }
    TRY_DEPTH.set(TRY_DEPTH.get() + 1);
}

/// # Safety
/// `output` must point to writable memory for one `Value`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_try_end(output: *mut Value) {
    TRY_DEPTH.set(TRY_DEPTH.get().saturating_sub(1));
    let Some(output) = (unsafe { output.as_mut() }) else {
        return;
    };
    let Some(error) = LAST_ERROR.with_borrow_mut(Option::take) else {
        *output = Value::default();
        return;
    };
    *output = types::optional_string(error.to_string().into_bytes().into_boxed_slice());
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_has_error() -> u32 {
    u32::from(LAST_ERROR.with_borrow(Option::is_some))
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_is_trying() -> u32 {
    u32::from(TRY_DEPTH.get() != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_object_new(field_count: usize) -> *mut Value {
    let fields = vec![Value::default(); field_count].into_boxed_slice();
    types::managed_object(fields)
}

/// # Safety
/// `source` must point to at least `field_count` initialized values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_object_clone(source: *const Value, field_count: usize) -> *mut Value {
    if source.is_null() {
        return std::ptr::null_mut();
    }
    let fields = unsafe { std::slice::from_raw_parts(source, field_count) };
    types::managed_object(fields.to_vec().into_boxed_slice())
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_list_error(index: usize, length: usize, line: usize) -> u32 {
    report_error(RuntimeError {
        kind: RuntimeErrorKind::Recoverable,
        code: "R001",
        message: format!("List index {index} is out of bounds for length {length}"),
        line: (line != 0).then_some(line),
    });
    2
}

#[cfg(test)]
mod list_tests {
    use super::*;

    #[test]
    fn allocates_zero_initialized_list_storage() {
        let list = ad_object_new(3);
        assert!(!list.is_null());
        let values = unsafe { std::slice::from_raw_parts(list, 3) };
        assert_eq!(values, &[Value::default(); 3]);
    }

    #[test]
    fn clones_list_storage_independently() {
        let list = ad_object_new(2);
        unsafe {
            list.write(Value { lo: 10, hi: 0 });
            list.add(1).write(Value { lo: 20, hi: 0 });
        }
        let copy = unsafe { ad_object_clone(list, 2) };
        unsafe { copy.write(Value { lo: 99, hi: 0 }) };

        assert_eq!(unsafe { (*list).lo }, 10);
        assert_eq!(unsafe { (*copy).lo }, 99);
        assert_eq!(unsafe { (*copy.add(1)).lo }, 20);
    }
}

#[cfg(test)]
mod runtime_error_tests {
    use super::*;

    #[test]
    fn recoverable_errors_keep_structured_context() {
        ad_try_begin();
        assert_eq!(ad_list_error(5, 2, 17), 2);
        let error = LAST_ERROR.with_borrow(|error| error.clone()).unwrap();
        assert_eq!(error.kind, RuntimeErrorKind::Recoverable);
        assert_eq!(error.code, "R001");
        assert_eq!(error.line, Some(17));
        assert_eq!(error.message, "List index 5 is out of bounds for length 2");
        assert_eq!(
            error.to_string(),
            "Adamantium runtime error at line 17: List index 5 is out of bounds for length 2"
        );
        TRY_DEPTH.set(0);
        LAST_ERROR.with_borrow_mut(Option::take);
    }

    #[test]
    fn panics_are_distinct_from_recoverable_errors() {
        let message = Value {
            lo: b"broken".as_ptr() as u64,
            hi: 6,
        };
        ad_try_begin();
        unsafe { ad_message(&message, 9, 1) };
        let error = LAST_ERROR.with_borrow(|error| error.clone()).unwrap();
        assert_eq!(error.kind, RuntimeErrorKind::Panic);
        assert_eq!(error.code, "P001");
        assert_eq!(error.line, Some(9));
        assert_eq!(
            error.to_string(),
            "Adamantium program panicked at line 9: broken"
        );
        TRY_DEPTH.set(0);
        LAST_ERROR.with_borrow_mut(Option::take);
    }
}

#[cfg(test)]
mod string_tests {
    use super::*;

    fn value(text: &str) -> Value {
        Value {
            lo: text.as_ptr() as u64,
            hi: text.len() as u64,
        }
    }

    fn request(operation: u32, a: Value, b: Value) -> Request {
        Request {
            a,
            b,
            c: Value::default(),
            output: Value::default(),
            operation,
            ty: Type::String.id(),
            from: Type::String.id(),
            reserved: 0,
        }
    }

    #[test]
    fn strings_use_unicode_scalar_lengths_and_indexes() {
        let text = "a界🙂";
        let length =
            unsafe { string_operation(&request(14, value(text), Value::default())) }.unwrap();
        assert_eq!(length.lo, 3);

        let indexed =
            unsafe { string_operation(&request(15, value(text), Value { lo: 2, hi: 0 })) }.unwrap();
        assert_eq!(unsafe { string_value(indexed) }.unwrap(), "🙂");
        assert!(
            unsafe { string_operation(&request(15, value(text), Value { lo: 3, hi: 0 })) }
                .unwrap_err()
                .contains("out of bounds")
        );
    }

    #[test]
    fn strings_compare_and_concatenate_by_value() {
        let left = "Ada";
        let right = "mantium";
        let joined = unsafe { string_operation(&request(0, value(left), value(right))) }.unwrap();
        assert_eq!(unsafe { string_value(joined) }.unwrap(), "Adamantium");

        let less = unsafe { string_operation(&request(9, value("abc"), value("bcd"))) }.unwrap();
        let equal =
            unsafe { string_operation(&request(7, value("界abc"), value("界abc"))) }.unwrap();
        assert_eq!(less.lo, 1);
        assert_eq!(equal.lo, 1);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_optional_error(line: usize) -> u32 {
    report_error(RuntimeError {
        kind: RuntimeErrorKind::Recoverable,
        code: "R002",
        message: "cannot access a field or method through None".into(),
        line: (line != 0).then_some(line),
    });
    2
}

#[repr(C)]
pub struct ArgumentSpec {
    pub name: *const u8,
    pub name_len: usize,
    pub ty: u32,
    pub optional: u32,
}

/// # Safety
/// `argv`, `specs`, and `output` must point to arrays described by their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_parse_arguments(
    argc: usize,
    argv: *const *const c_char,
    specs: *const ArgumentSpec,
    count: usize,
    output: *mut Value,
) -> u32 {
    let argv = unsafe { std::slice::from_raw_parts(argv, argc) };
    let specs = unsafe { std::slice::from_raw_parts(specs, count) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, count) };
    output.fill(Value::default());
    let mut seen = vec![false; count];
    let mut index = 1;
    while index < argv.len() {
        let argument = unsafe { CStr::from_ptr(argv[index]) }.to_bytes();
        let Some(named) = argument.strip_prefix(b"--") else {
            eprintln!(
                "Adamantium argument warning: unknown argument '{}'",
                String::from_utf8_lossy(argument)
            );
            index += 1;
            continue;
        };
        let (name, inline) = match named.iter().position(|byte| *byte == b'=') {
            Some(equal) => (&named[..equal], Some(&named[equal + 1..])),
            None => (named, None),
        };
        let name = match std::str::from_utf8(name) {
            Ok(name) => name,
            Err(_) => {
                eprintln!("Adamantium argument error: option name contains invalid UTF-8");
                return 2;
            }
        };
        let found = specs.iter().position(|spec| {
            let bytes = unsafe { std::slice::from_raw_parts(spec.name, spec.name_len) };
            bytes == name.as_bytes()
        });
        let Some(slot) = found else {
            eprintln!("Adamantium argument warning: unknown argument '--{name}'");
            index += 1;
            if inline.is_none() && index < argv.len() {
                let next = unsafe { CStr::from_ptr(argv[index]) }.to_bytes();
                if !next.starts_with(b"--") {
                    index += 1;
                }
            }
            continue;
        };
        if seen[slot] {
            eprintln!("Adamantium argument error: duplicate argument '--{name}'");
            return 2;
        }
        let bytes = if let Some(value) = inline {
            value
        } else {
            if index + 1 >= argv.len() {
                eprintln!("Adamantium argument warning: missing value for '--{name}'");
                index += 1;
                continue;
            }
            let value = unsafe { CStr::from_ptr(argv[index + 1]) }.to_bytes();
            if value.starts_with(b"--") {
                eprintln!("Adamantium argument warning: missing value for '--{name}'");
                index += 1;
                continue;
            }
            value
        };
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                eprintln!("Adamantium argument error: value for '--{name}' contains invalid UTF-8");
                return 2;
            }
        };
        let declared = Type::from_id(specs[slot].ty).unwrap();
        let inner = if let Type::Optional(inner) = declared {
            Type::from_id(inner).unwrap()
        } else {
            declared
        };
        let value = if inner == Type::String {
            Value {
                lo: bytes.as_ptr() as u64,
                hi: bytes.len() as u64,
            }
        } else if inner == Type::Bool {
            match text {
                "true" => Value { lo: 1, hi: 0 },
                "false" => Value::default(),
                _ => {
                    eprintln!("Adamantium argument error: '--{name}' expects bool, found '{text}'");
                    return 2;
                }
            }
        } else {
            match types::literal(text, inner) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!(
                        "Adamantium argument error: invalid value '{text}' for '--{name}' ({inner}): {error}"
                    );
                    return 2;
                }
            }
        };
        output[slot] = if declared == inner {
            value
        } else {
            types::convert(value, inner, declared).unwrap()
        };
        seen[slot] = true;
        index += if inline.is_some() { 1 } else { 2 };
    }
    for (slot, spec) in specs.iter().enumerate() {
        if !seen[slot] && spec.optional == 0 {
            let name = unsafe { std::slice::from_raw_parts(spec.name, spec.name_len) };
            eprintln!(
                "Adamantium argument error: missing required argument '--{}'",
                String::from_utf8_lossy(name)
            );
            return 2;
        }
    }
    0
}

#[repr(C)]
pub struct Request {
    pub a: Value,
    pub b: Value,
    pub c: Value,
    pub output: Value,
    pub operation: u32,
    pub ty: u32,
    pub from: u32,
    pub reserved: u32,
}

unsafe fn string_value(value: Value) -> Result<&'static str, String> {
    if value.lo == 0 {
        return if value.hi == 0 {
            Ok("")
        } else {
            Err("invalid string pointer".into())
        };
    }
    let bytes = unsafe { std::slice::from_raw_parts(value.lo as *const u8, value.hi as usize) };
    std::str::from_utf8(bytes).map_err(|_| "string contains invalid UTF-8".into())
}

unsafe fn string_operation(request: &Request) -> Result<Value, String> {
    let left = unsafe { string_value(request.a)? };
    match request.operation {
        0 => {
            let right = unsafe { string_value(request.b)? };
            let mut joined = Vec::with_capacity(left.len() + right.len());
            joined.extend_from_slice(left.as_bytes());
            joined.extend_from_slice(right.as_bytes());
            Ok(types::managed_string(joined.into_boxed_slice()))
        }
        7..=12 => {
            let right = unsafe { string_value(request.b)? };
            let ordering = left.cmp(right);
            let result = match request.operation {
                7 => ordering.is_eq(),
                8 => !ordering.is_eq(),
                9 => ordering.is_lt(),
                10 => !ordering.is_gt(),
                11 => ordering.is_gt(),
                12 => !ordering.is_lt(),
                _ => unreachable!(),
            };
            Ok(Value {
                lo: result as u64,
                hi: 0,
            })
        }
        14 => Ok(Value {
            lo: left.chars().count() as u64,
            hi: 0,
        }),
        15 => {
            let index = usize::try_from(request.b.lo).map_err(|_| "string index is too large")?;
            let Some((start, character)) = left.char_indices().nth(index) else {
                return Err(format!(
                    "String index {index} is out of bounds for length {}",
                    left.chars().count()
                ));
            };
            Ok(Value {
                lo: unsafe { (request.a.lo as *const u8).add(start) } as u64,
                hi: character.len_utf8() as u64,
            })
        }
        _ => Err("invalid string operation".into()),
    }
}

/// # Safety
/// `request` must point to an initialized, writable Request owned by the caller.
/// For operation 1000, `a` must reference immutable compiler-emitted IR bytes
/// that remain live for the process lifetime, `b` a readable operation name,
/// and `c` a readable array of rooted Values of the checked argument types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_evaluate(request: *mut Request) -> u32 {
    let Some(request) = (unsafe { request.as_mut() }) else {
        return 2;
    };
    let Some(ty) = Type::from_id(request.ty) else {
        return 2;
    };
    let result = if (1100..=1105).contains(&request.operation) {
        unsafe { random::evaluate(request, ty) }
    } else if request.operation == 1000 {
        unsafe { asynchronous::evaluate(request) }
    } else if let Some(op) =
        adamantium_types::collections::CollectionOperation::from_id(request.operation)
    {
        unsafe { collections::evaluate(request, op) }
    } else if request.operation == 5 {
        let Some(from) = Type::from_id(request.from) else {
            return 2;
        };
        types::convert(request.a, from, ty)
    } else if request.from == Type::String.id() || request.ty == Type::String.id() {
        unsafe { string_operation(request) }
    } else {
        types::operation(request.operation, ty, request.a, request.b, request.c)
    };
    match result {
        Ok(value) => {
            request.output = value;
            0
        }
        Err(error) => {
            report_error(RuntimeError {
                kind: RuntimeErrorKind::Recoverable,
                code: "R003",
                message: error,
                line: (request.reserved != 0).then_some(request.reserved as usize),
            });
            2
        }
    }
}

/// Read one UTF-8 line, removing LF or CRLF. EOF returns an empty string.
///
/// # Safety
/// `prompt` must point to a valid string Value and `output` to writable Value memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_input(prompt: *const Value, output: *mut Value) -> u32 {
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 1;
    };
    *output = Value::default();
    let result = (|| {
        if unsafe { ad_print(prompt, Type::String.id(), 0) } != 0 {
            return Err(std::io::Error::other("could not write input prompt"));
        }
        adamantium_stdlib::io::read_line().map_err(std::io::Error::other)
    })();
    match result {
        Ok(line) => {
            *output = types::managed_string(line.into_bytes().into_boxed_slice());
            0
        }
        Err(error) => {
            report_error(RuntimeError {
                kind: RuntimeErrorKind::Recoverable,
                code: "R005",
                message: format!("could not read input: {error}"),
                line: None,
            });
            2
        }
    }
}

/// # Safety
/// `value` must point to an initialized Value. String pointers must reference
/// `hi` readable UTF-8 bytes for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_print(value: *const Value, ty: u32, newline: u32) -> u32 {
    let Some(value) = (unsafe { value.as_ref() }) else {
        return 1;
    };
    let Some(ty) = Type::from_id(ty) else {
        return 1;
    };
    let rendered;
    let bytes = if ty == Type::String {
        if value.lo == 0 && value.hi == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(value.lo as *const u8, value.hi as usize) }
        }
    } else {
        rendered = match types::display(*value, ty) {
            Ok(text) => text,
            Err(_) => return 1,
        };
        rendered.as_bytes()
    };
    let mut stdout = std::io::stdout().lock();
    if stdout.write_all(bytes).is_err()
        || (newline != 0 && stdout.write_all(b"\r\n").is_err())
        || stdout.flush().is_err()
    {
        1
    } else {
        0
    }
}

/// # Safety
/// `message` must point to a string `Value` whose pointer and length are valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_message(message: *const Value, line: usize, panic: u32) {
    let Some(message) = (unsafe { message.as_ref() }) else {
        return;
    };
    let bytes = unsafe { std::slice::from_raw_parts(message.lo as *const u8, message.hi as usize) };
    let text = String::from_utf8_lossy(bytes);
    if panic != 0 {
        report_error(RuntimeError {
            kind: RuntimeErrorKind::Panic,
            code: "P001",
            message: text.into_owned(),
            line: Some(line),
        });
    } else {
        eprintln!("Adamantium program warned at line {line}: {text}");
    }
}

#[cfg(test)]
mod argument_regression_tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn missing_required_argument_fails_but_optional_absence_succeeds() {
        let program = CString::new("program").unwrap();
        let argv = [program.as_ptr()];
        let mut spec = ArgumentSpec {
            name: b"count".as_ptr(),
            name_len: 5,
            ty: Type::I32.id(),
            optional: 0,
        };
        let mut output = Value::default();
        assert_ne!(
            unsafe { ad_parse_arguments(1, argv.as_ptr(), &spec, 1, &mut output) },
            0
        );
        spec.optional = 1;
        assert_eq!(
            unsafe { ad_parse_arguments(1, argv.as_ptr(), &spec, 1, &mut output) },
            0
        );
    }
}

/// Terminates a generated program after releasing its optional backing storage.
///
/// # Safety
/// No other thread may access native managed Values during shutdown. Isolated
/// worker futures are cancelled and joined by this function before collection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_exit(code: i32) -> ! {
    asynchronous::shutdown();
    unsafe { types::leave_owned_scope(0) };
    unsafe { types::clear_optional_storage() };
    std::process::exit(code)
}

/// Exit a verified ownership-mode program without collector or registry-sweep
/// fallback. A nonzero live-owner count is an ownership contract violation.
///
/// # Safety
/// Native values are no longer used and no thread accesses this native heap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_exit(code: i32) -> ! {
    asynchronous::shutdown();
    unsafe { types::leave_owned_scope(0) };
    if types::live_storage_allocations() != 0 {
        eprintln!("ownership runtime error: allocation outside a reclaiming scope");
        std::process::exit(2);
    }
    if let Some(error) = LAST_ERROR.with_borrow_mut(Option::take) {
        eprintln!("{error}");
        std::process::exit(if code == 0 { 2 } else { code });
    }
    std::process::exit(code)
}

/// Start a compiler-verified allocation scope without registering GC roots.
#[unsafe(no_mangle)]
pub extern "C" fn ad_owned_enter() -> usize {
    types::enter_owned_scope()
}

/// # Safety
/// The compiler must prove no allocation in this scope or its children escapes.
/// All native access is synchronous; isolated workers must not access this heap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_leave(marker: usize) {
    unsafe { types::leave_owned_scope(marker) };
}

/// Isolate cleanup errors from the error already unwinding the owning scope.
unsafe extern "C" fn invoke_owned_destructor(context: usize, value: *const Value) {
    let original = LAST_ERROR.with_borrow_mut(Option::take);
    let depth = TRY_DEPTH.get();
    TRY_DEPTH.set(depth + 1);
    // SAFETY: context is a compiler-generated C ABI callback registered below.
    let callback: unsafe extern "C" fn(*const Value) = unsafe { std::mem::transmute(context) };
    unsafe { callback(value) };
    TRY_DEPTH.set(depth);
    let cleanup = LAST_ERROR.with_borrow_mut(Option::take);
    LAST_ERROR.with_borrow_mut(|last| {
        *last = match (original, cleanup) {
            (Some(mut original), Some(cleanup)) => {
                original
                    .message
                    .push_str(&format!("; during destruction: {cleanup}"));
                Some(original)
            }
            (original, cleanup) => original.or(cleanup),
        };
    });
}

/// # Safety
/// pointer is a successfully initialized owned object; callback follows C ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_hook(pointer: u64, callback: unsafe extern "C" fn(*const Value)) {
    unsafe {
        types::register_owned_destructor(pointer, invoke_owned_destructor, callback as usize)
    };
}

/// Register initialized class fields as lifecycle ordering edges. This includes
/// constructor-created backreferences to a parent still being initialized.
///
/// # Safety
/// Pointer identifies a fully initialized class of type id with registered
/// layout. Callback obeys the same contract as ad_owned_hook.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_hook_typed(
    pointer: u64,
    callback: unsafe extern "C" fn(*const Value),
    id: u32,
) {
    unsafe {
        ad_owned_hook(pointer, callback);
        ad_owned_class_init(pointer, id);
    }
}

/// # Safety
/// Pointer identifies a fully initialized owned class with registered layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_class_init(pointer: u64, id: u32) {
    unsafe {
        let value = Value { lo: pointer, hi: 0 };
        types::contain_owned_value(value, Type::Class(id));
        let scope = types::owned_object_scope(pointer);
        let graph = types::transfer_owned_typed_value(value, Type::Class(id), scope);
        types::order_owned_field(pointer, &graph);
    }
}

/// # Safety
/// value is a live initialized container of the declared type.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_contain(value: *const Value, ty: u32) {
    unsafe {
        types::contain_owned_value(
            *value,
            Type::from_id(ty).unwrap_or_else(|| panic!("invalid owned container type ID {ty}")),
        )
    };
}

/// # Safety
/// source names count initialized live Values. transfer consumes a temporary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_clone(
    source: *const Value,
    count: usize,
    transfer: u32,
) -> *mut Value {
    let destination = if source.is_null() {
        std::ptr::null_mut()
    } else if count == 0 {
        ad_object_new(1)
    } else {
        unsafe { ad_object_clone(source, count) }
    };
    unsafe { types::clone_owned_destructor(source as u64, destination as u64, transfer != 0) };
    destination
}

/// # Safety
/// pointer names a live object and its fields remain live during dispatch.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_remove(pointer: u64) {
    unsafe { types::request_owned_destructor(pointer) };
}

/// Record a disconnected native Class alias without adding a copy.
#[unsafe(no_mangle)]
pub extern "C" fn ad_owned_capture(pointer: u64) {
    types::capture_owned_class(pointer);
}

/// # Safety
/// Value is a live disconnected alias of its declared aggregate type.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_capture_value(value: *const Value, ty: u32) {
    unsafe { types::capture_owned_value(*value, Type::from_id(ty).expect("checked alias type")) };
}

/// Replace a proven independent List root and reclaim its superseded arrays.
///
/// # Safety
/// The compiler's replaceable_lists proof applies to slot. Incoming storage is
/// live, independent of the old tree, and the function marker remains active.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_list_store(
    marker: usize,
    slot: *mut Value,
    incoming: *const Value,
    ty: u32,
) {
    let value = unsafe { *incoming };
    let previous = unsafe { *slot };
    if previous.lo != value.lo {
        unsafe {
            types::release_owned_list(previous, Type::from_id(ty).expect("checked List type"))
        };
    }
    unsafe {
        types::transfer_owned_typed_value(
            value,
            Type::from_id(ty).expect("checked List type"),
            marker,
        );
        *slot = value;
    }
}

/// Replace a scalar List field in a statically independent local class.
///
/// # Safety
/// The field's old List arrays have no other observers; object names a live
/// owned class, index is in bounds, and incoming is an independent List tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_field_store(
    object: *mut Value,
    index: usize,
    incoming: *const Value,
    ty: u32,
) {
    let marker = unsafe { types::owned_object_scope(object as u64) };
    unsafe { ad_owned_list_store(marker, object.add(index), incoming, ty) };
}

/// Store a heap field whose old graph may still have live aliases.
///
/// # Safety
/// object and index identify a live class field of type ty. The verifier proves
/// this is not an unbounded repeated write. Existing aliases retain their owners.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_heap_field_store(
    object: *mut Value,
    index: usize,
    incoming: *const Value,
    ty: u32,
) -> u32 {
    let value = unsafe { *incoming };
    let ty = Type::from_id(ty).expect("checked field type");
    if let Err(message) = unsafe { types::check_owned_field(object as u64, value, ty) } {
        report_error(RuntimeError {
            kind: RuntimeErrorKind::Recoverable,
            code: "EAOM001",
            message,
            line: None,
        });
        return 1;
    }
    let scope = unsafe { types::owned_object_scope(object as u64) };
    unsafe {
        let transfer = types::transfer_owned_typed_value(value, ty, scope);
        types::order_owned_field(object as u64, &transfer);
        *object.add(index) = value;
    }
    0
}

static OWNED_CLASS_HOOKS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<u32, usize>>,
> = std::sync::LazyLock::new(Default::default);
/// Register native dispatch for class snapshots exported by workers.
#[unsafe(no_mangle)]
pub extern "C" fn ad_owned_class_hook(id: u32, callback: unsafe extern "C" fn(*const Value)) {
    OWNED_CLASS_HOOKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, callback as usize);
}
/// # Safety
/// Pointer identifies newly exported, initialized class storage.
unsafe fn initialize_exported_class(pointer: u64, id: u32) {
    let callback = OWNED_CLASS_HOOKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .copied();
    if let Some(callback) = callback {
        unsafe {
            types::register_owned_destructor(pointer, invoke_owned_destructor, callback);
        }
    }
    unsafe {
        ad_owned_class_init(pointer, id);
    }
}

/// Register a compiler's class field layout before entering user code.
///
/// # Safety
/// fields points to count readable (possibly unaligned) type IDs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_layout(id: u32, fields: *const u32, count: usize) {
    let fields = (0..count)
        .map(|index| {
            Type::from_id(unsafe { fields.add(index).read_unaligned() })
                .expect("checked field type")
        })
        .collect();
    types::describe_owned_class(id, fields);
}

/// Typed branch/catch transfer, preserving only actual heap edges.
///
/// # Safety
/// Same contract as ad_owned_return, with a matching type and registered layouts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_return_typed(marker: usize, value: *const Value, ty: u32) {
    unsafe {
        types::transfer_owned_typed_value(
            *value,
            Type::from_id(ty).expect("checked type"),
            marker.checked_sub(1).expect("caller scope"),
        )
    };
}

/// Finalize a function exit, transferring results only on successful cleanup.
///
/// # Safety
/// marker is an active function scope with a caller. result is null or points
/// to its live heap result, which has not yet been observed by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_finish(marker: usize, result: *const Value, ty: u32) {
    let transfer = if !result.is_null() && ad_has_error() == 0 {
        Some(unsafe {
            types::begin_owned_return(
                *result,
                Type::from_id(ty).expect("checked result type"),
                marker.checked_sub(1).expect("caller scope"),
            )
        })
    } else {
        None
    };
    unsafe { types::leave_owned_scope(marker) };
    if let Some(transfer) = transfer {
        unsafe { types::end_owned_return(transfer, ad_has_error() != 0) };
    }
}

/// Promote a returned value to the caller before destroying the callee scope.
///
/// # Safety
/// `value` points to a live Value, and marker identifies the current function's
/// allocation scope with an active caller scope immediately outside it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_owned_return(marker: usize, value: *const Value) {
    let destination = marker
        .checked_sub(1)
        .expect("owned return requires a caller scope");
    // SAFETY: generated code keeps the result and all its allocations live.
    unsafe { types::promote_owned_value(*value, destination) };
}

thread_local! {
    static GC_FRAMES: RefCell<Vec<(*const Value, usize)>> = const { RefCell::new(Vec::new()) };
}

/// # Safety
/// The initialized frame must remain readable until the matching ad_gc_leave.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_gc_enter(frame: *const Value, count: usize) {
    GC_FRAMES.with_borrow_mut(|frames| frames.push((frame, count)));
}

#[unsafe(no_mangle)]
pub extern "C" fn ad_gc_leave() {
    GC_FRAMES.with_borrow_mut(|frames| {
        frames.pop();
    });
}

/// # Safety
/// All live values must be reachable from this thread's registered frames.
/// Other threads must have no live runtime values or concurrent heap access.
/// Generated native programs currently execute on a single thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ad_gc_collect() {
    if !types::optional_collection_due() {
        return;
    }
    let roots = GC_FRAMES.with_borrow(|frames| {
        frames
            .iter()
            .flat_map(|&(frame, count)| {
                // SAFETY: registered generated frames are initialized and live.
                unsafe { std::slice::from_raw_parts(frame, count) }
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>()
    });
    unsafe { types::collect_optional_storage(&roots) };
}
