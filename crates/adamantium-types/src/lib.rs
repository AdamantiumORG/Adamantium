pub mod collections;

use rustc_apfloat::{
    Float, FloatConvert, Round, Status,
    ieee::{Double, Quad, Single},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TypeId(pub u32);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum TypeKind {
    Primitive(Type),
    Optional(TypeId),
    List(TypeId),
    Offset(TypeId),
}

#[derive(Clone, Debug, Default)]
pub struct TypeInterner {
    kinds: Vec<TypeKind>,
    ids: HashMap<TypeKind, TypeId>,
}

impl TypeInterner {
    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(id) = self.ids.get(&kind) {
            return *id;
        }
        let id = TypeId(u32::try_from(self.kinds.len()).expect("too many canonical types"));
        self.kinds.push(kind.clone());
        self.ids.insert(kind, id);
        id
    }

    pub fn kind(&self, id: TypeId) -> Option<&TypeKind> {
        self.kinds.get(id.0 as usize)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveType {
    Int,
    Float,
    Unsigned,
    String,
    None,
}

pub fn infer_literal(text: &str) -> PrimitiveType {
    if text == "None" {
        PrimitiveType::None
    } else if text.starts_with('"') {
        PrimitiveType::String
    } else if text.contains('.') {
        PrimitiveType::Float
    } else {
        PrimitiveType::Int
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Type {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    F128,
    String,
    Bool,
    None,
    Enum(u32),
    Class(u32),
    Optional(u32),
    List(u32),
    Offset(u32),
    Task(u32),
    Actor(u32),
    Channel(u32),
}

impl Type {
    pub fn wide_optional_value(self) -> bool {
        matches!(
            self,
            Self::String | Self::F128 | Self::Class(_) | Self::List(_) | Self::Optional(_)
        )
    }
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "i8" => Self::I8,
            "i16" => Self::I16,
            "i32" | "int" => Self::I32,
            "i64" => Self::I64,
            "u8" => Self::U8,
            "u16" => Self::U16,
            "u32" | "u" => Self::U32,
            "u64" => Self::U64,
            "f32" => Self::F32,
            "f64" | "float" => Self::F64,
            "f128" => Self::F128,
            "string" => Self::String,
            "bool" => Self::Bool,
            "None" => Self::None,
            _ => return None,
        })
    }
    pub fn from_id(id: u32) -> Option<Self> {
        let payload = id >> 3;
        match id & 7 {
            1 => return Some(Self::Enum(payload)),
            2 => return Some(Self::Class(payload)),
            3 if Self::from_id(payload).is_some() => return Some(Self::Optional(payload)),
            4 if Self::from_id(payload).is_some() => return Some(Self::List(payload)),
            5 if Self::from_id(payload).is_some() => return Some(Self::Offset(payload)),
            6 => return Self::from_id(payload).map(|_| Self::Task(payload)),
            7 => return Some(Self::Actor(payload)),
            0 => (),
            _ => return None,
        }
        Some(match payload {
            0 => Self::I8,
            1 => Self::I16,
            2 => Self::I32,
            3 => Self::I64,
            // ID 4 belonged to the removed experimental `u4` type.
            5 => Self::U8,
            6 => Self::U16,
            7 => Self::U32,
            8 => Self::U64,
            9 => Self::F32,
            10 => Self::F64,
            11 => Self::F128,
            12 => Self::String,
            13 => Self::Bool,
            14 => Self::None,
            payload if payload & 15 == 15 => {
                let inner = payload >> 4;
                Self::from_id(inner)?;
                Self::Channel(inner)
            }
            _ => return None,
        })
    }
    pub fn id(self) -> u32 {
        match self {
            Self::I8 => 0 << 3,
            Self::I16 => 1 << 3,
            Self::I32 => 2 << 3,
            Self::I64 => 3 << 3,
            Self::U8 => 5 << 3,
            Self::U16 => 6 << 3,
            Self::U32 => 7 << 3,
            Self::U64 => 8 << 3,
            Self::F32 => 9 << 3,
            Self::F64 => 10 << 3,
            Self::F128 => 11 << 3,
            Self::String => 12 << 3,
            Self::Bool => 13 << 3,
            Self::None => 14 << 3,
            Self::Enum(id) => (id << 3) | 1,
            Self::Class(id) => (id << 3) | 2,
            Self::Optional(id) => (id << 3) | 3,
            Self::List(id) => (id << 3) | 4,
            Self::Offset(id) => (id << 3) | 5,
            Self::Task(id) => (id << 3) | 6,
            Self::Actor(id) => (id << 3) | 7,
            Self::Channel(id) => (id << 7) | 120,
        }
    }
    pub fn integer(self) -> bool {
        matches!(
            self,
            Self::I8
                | Self::I16
                | Self::I32
                | Self::I64
                | Self::U8
                | Self::U16
                | Self::U32
                | Self::U64
        )
    }
    pub fn floating(self) -> bool {
        matches!(self, Self::F32 | Self::F64 | Self::F128)
    }
    pub fn numeric(self) -> bool {
        self.integer() || self.floating()
    }
    pub fn unsigned(self) -> bool {
        matches!(self, Self::U8 | Self::U16 | Self::U32 | Self::U64)
    }
    pub fn bounds(self) -> (i128, i128) {
        match self {
            Self::I8 => (i8::MIN as i128, i8::MAX as i128),
            Self::I16 => (i16::MIN as i128, i16::MAX as i128),
            Self::I32 => (i32::MIN as i128, i32::MAX as i128),
            Self::I64 => (i64::MIN as i128, i64::MAX as i128),
            Self::U8 => (0, u8::MAX as i128),
            Self::U16 => (0, u16::MAX as i128),
            Self::U32 => (0, u32::MAX as i128),
            Self::U64 => (0, u64::MAX as i128),
            _ => (0, 0),
        }
    }
}

#[cfg(test)]
mod removed_type_tests {
    use super::Type;

    #[test]
    fn u4_is_not_a_type_and_its_old_id_is_reserved() {
        assert_eq!(Type::parse("u4"), None);
        assert_eq!(Type::from_id(4 << 3), None);
        assert_eq!(Type::U8.id(), 5 << 3);
    }
}
impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::F128 => "f128",
            Self::String => "string",
            Self::Bool => "bool",
            Self::None => "None",
            Self::Enum(_) => "enum",
            Self::Class(_) => "class",
            Self::Optional(_) => "optional",
            Self::List(_) => "List",
            Self::Offset(_) => "offset",
            Self::Task(_) => "Task",
            Self::Actor(_) => "Actor",
            Self::Channel(_) => "Channel",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(C)]
pub struct Value {
    pub lo: u64,
    pub hi: u64,
}
impl Value {
    pub fn bits(self) -> u128 {
        (self.hi as u128) << 64 | self.lo as u128
    }
    pub fn from_bits(bits: u128) -> Self {
        Self {
            lo: bits as u64,
            hi: (bits >> 64) as u64,
        }
    }
    pub fn integer(self, ty: Type) -> i128 {
        if ty.unsigned() {
            self.lo as i128
        } else {
            self.lo as i64 as i128
        }
    }
}

pub fn integer(value: i128, ty: Type) -> Result<Value, String> {
    let (low, high) = ty.bounds();
    if !ty.integer() || value < low || value > high {
        return Err(format!("value {value} is outside the range of {ty}"));
    }
    Ok(Value {
        lo: value as u64,
        hi: 0,
    })
}
fn float_literal<F: Float>(text: &str) -> Result<Value, String> {
    let result = F::from_str_r(text, Round::NearestTiesToEven)
        .map_err(|e| format!("invalid floating-point literal: {e:?}"))?;
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP)
        || !result.value.is_finite()
    {
        return Err("floating-point literal is outside the finite range".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn literal(text: &str, ty: Type) -> Result<Value, String> {
    if ty.integer() {
        return integer(
            text.parse::<i128>()
                .map_err(|_| format!("invalid integer literal '{text}' for {ty}"))?,
            ty,
        );
    }
    match ty {
        Type::F32 => float_literal::<Single>(text),
        Type::F64 => float_literal::<Double>(text),
        Type::F128 => float_literal::<Quad>(text),
        _ => Err(format!("numeric literal cannot have type {ty}")),
    }
}

fn floating<F: Float>(op: u32, a: Value, b: Value, c: Value) -> Result<Value, String> {
    let (a, b, c) = (
        F::from_bits(a.bits()),
        F::from_bits(b.bits()),
        F::from_bits(c.bits()),
    );
    if (7..=12).contains(&op) {
        let result = match op {
            7 => a == b,
            8 => a != b,
            9 => a < b,
            10 => a <= b,
            11 => a > b,
            12 => a >= b,
            _ => unreachable!(),
        };
        return Ok(Value {
            lo: result as u64,
            hi: 0,
        });
    }
    let result = match op {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => a / b,
        4 => return Ok(Value::from_bits((-a).to_bits())),
        6 => {
            if b > c {
                return Err("invalid clamp range".into());
            }
            return Ok(Value::from_bits(
                if a < b {
                    b
                } else if a > c {
                    c
                } else {
                    a
                }
                .to_bits(),
            ));
        }
        _ => return Err("invalid operation".into()),
    };
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP | Status::DIV_BY_ZERO)
        || !result.value.is_finite()
    {
        return Err("floating-point overflow or division by zero".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn operation(op: u32, ty: Type, a: Value, b: Value, c: Value) -> Result<Value, String> {
    if let Type::Optional(inner) = ty
        && matches!(op, 7 | 8)
    {
        let same = if a.hi == 0 || b.hi == 0 {
            a.hi == b.hi
        } else {
            let inner = Type::from_id(inner).ok_or("invalid Optional type")?;
            let payload = |value: Value| -> Result<Value, String> {
                if value.hi == 2 {
                    let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
                    let value = storage
                        .values
                        .get(&value.lo)
                        .ok_or("invalid boxed Optional value")?;
                    // SAFETY: the managed allocation is owned by storage while locked.
                    Ok(unsafe { *value.as_ref() })
                } else {
                    Ok(Value {
                        lo: value.lo,
                        hi: 0,
                    })
                }
            };
            let (a, b) = (payload(a)?, payload(b)?);
            if inner == Type::String {
                let text = |value: Value| -> Result<&str, String> {
                    if value.hi == 0 {
                        return Ok("");
                    }
                    if value.lo == 0 {
                        return Err("invalid string pointer".into());
                    }
                    // SAFETY: live string Values retain readable backing storage.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(value.lo as *const u8, value.hi as usize)
                    };
                    std::str::from_utf8(bytes).map_err(|_| "string contains invalid UTF-8".into())
                };
                text(a)? == text(b)?
            } else if matches!(inner, Type::Class(_) | Type::List(_)) {
                a == b
            } else {
                operation(7, inner, a, b, Value::default())?.lo != 0
            }
        };
        return Ok(Value {
            lo: (if op == 7 { same } else { !same }) as u64,
            hi: 0,
        });
    }
    if ty.integer() {
        let (a, b, c) = (a.integer(ty), b.integer(ty), c.integer(ty));
        if (7..=12).contains(&op) {
            let result = match op {
                7 => a == b,
                8 => a != b,
                9 => a < b,
                10 => a <= b,
                11 => a > b,
                12 => a >= b,
                _ => unreachable!(),
            };
            return Ok(Value {
                lo: result as u64,
                hi: 0,
            });
        }
        let value = match op {
            0 => a.checked_add(b),
            1 => a.checked_sub(b),
            2 => a.checked_mul(b),
            3 => a.checked_div(b),
            13 => a.checked_rem(b),
            4 => a.checked_neg(),
            6 if b <= c => Some(a.clamp(b, c)),
            _ => None,
        }
        .ok_or("arithmetic overflow, division by zero or invalid clamp range")?;
        return integer(value, ty);
    }
    if matches!(
        ty,
        Type::Bool | Type::None | Type::Enum(_) | Type::Offset(_)
    ) && matches!(op, 7 | 8)
    {
        return Ok(Value {
            lo: (if op == 7 { a == b } else { a != b }) as u64,
            hi: 0,
        });
    }
    match ty {
        Type::F32 => floating::<Single>(op, a, b, c),
        Type::F64 => floating::<Double>(op, a, b, c),
        Type::F128 => floating::<Quad>(op, a, b, c),
        _ => Err(format!("arithmetic is not supported for {ty}")),
    }
}
/// Collects unreferenced runtime allocations.
///
/// # Safety
/// All live native Value aliases must be reachable from roots. Other threads
/// must not access these managed allocations while collection runs. Threads
/// holding independently owned async values do not access this heap.
pub unsafe fn collect_optional_storage(roots: &[Value]) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut reachable = std::collections::HashSet::new();
    let mut pending = roots.iter().map(|value| value.lo).collect::<Vec<_>>();
    while let Some(pointer) = pending.pop() {
        if !reachable.insert(pointer) {
            continue;
        }
        if let Some(value) = storage.values.get(&pointer) {
            // SAFETY: collection requires quiescent users and owns this allocation.
            pending.push(unsafe { value.as_ref() }.lo);
        }
        if let Some((&base, fields)) = storage.objects.range(..=pointer).next_back()
            && pointer - base < (fields.0.len() * std::mem::size_of::<Value>()) as u64
            && (base == pointer || reachable.insert(base))
        {
            // SAFETY: registered aggregate storage is live and users are quiescent.
            pending.extend(unsafe { fields.as_ref() }.iter().map(|value| value.lo));
        }
        if let Some((&base, bytes)) = storage.strings.range(..=pointer).next_back()
            && pointer - base <= bytes.0.len() as u64
        {
            reachable.insert(base);
        }
    }
    storage
        .values
        .retain(|pointer, _| reachable.contains(pointer));
    storage
        .strings
        .retain(|pointer, _| reachable.contains(pointer));
    storage
        .objects
        .retain(|pointer, _| reachable.contains(pointer));
    let dead_keys = storage
        .resources
        .keys()
        .filter(|pointer| !reachable.contains(pointer))
        .copied()
        .collect::<Vec<_>>();
    let dead_resources = dead_keys
        .into_iter()
        .filter_map(|pointer| storage.resources.remove(&pointer))
        .collect::<Vec<_>>();
    storage.allocations = 0;
    COLLECTION_DUE.store(false, std::sync::atomic::Ordering::Release);
    drop(storage);
    drop(dead_resources);
}

/// Amortizes tracing over new allocations instead of scanning on every statement.
pub fn optional_collection_due() -> bool {
    COLLECTION_DUE.load(std::sync::atomic::Ordering::Acquire)
}

/// Releases optional payload storage after all values and their aliases are dead.
///
/// # Safety
/// No thread may read or allocate optional values until this function returns,
/// and no previously boxed optional value may be used afterwards.
pub unsafe fn clear_optional_storage() {
    let mut locked = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let storage = std::mem::take(&mut *locked);
    COLLECTION_DUE.store(false, std::sync::atomic::Ordering::Release);
    drop(locked);
    drop(storage);
}

// Copying a Value does not transfer ownership. Stable backing allocations are
// traced from registered native frames at statement boundaries.
#[derive(Default)]
struct OptionalStorage {
    allocations: usize,
    resources: HashMap<u64, std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    values: HashMap<u64, OwnedAllocation<Value>>,
    strings: std::collections::BTreeMap<u64, OwnedAllocation<[u8]>>,
    objects: std::collections::BTreeMap<u64, OwnedAllocation<[Value]>>,
}

impl OptionalStorage {
    fn record_allocation(&mut self) {
        self.allocations += 1;
        let live_before_allocations =
            (self.values.len() + self.objects.len() + self.strings.len() + self.resources.len())
                .saturating_sub(self.allocations);
        COLLECTION_DUE.store(
            self.allocations >= 256.max(live_before_allocations),
            std::sync::atomic::Ordering::Release,
        );
    }
}

// Updated under the heap lock; scalar-only safepoints need only an atomic load.
static COLLECTION_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Keep ownership without retaining a Box's exclusive aliasing guarantees after
// its pointer has been published to generated code. Rebuild the Box only to free.
struct OwnedAllocation<T: ?Sized>(std::ptr::NonNull<T>);

impl<T: ?Sized> OwnedAllocation<T> {
    fn new(value: Box<T>) -> Self {
        Self(std::ptr::NonNull::new(Box::into_raw(value)).expect("Box pointers are non-null"))
    }

    unsafe fn as_ref(&self) -> &T {
        // SAFETY: the owner keeps storage live; callers must prevent mutation.
        unsafe { self.0.as_ref() }
    }
}

// SAFETY: ownership may move between threads for Send payloads. Heap operations
// are locked; dereferencing during collection additionally requires quiescence.
unsafe impl<T: ?Sized + Send> Send for OwnedAllocation<T> {}

impl<T: ?Sized> Drop for OwnedAllocation<T> {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of exactly one Box::into_raw result.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

static OPTIONAL_STORAGE: std::sync::LazyLock<std::sync::Mutex<OptionalStorage>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(OptionalStorage::default()));

/// Register an opaque host resource. It must not contain generated heap pointers.
pub fn managed_resource<T: std::any::Any + Send + Sync>(resource: T) -> Value {
    let resource = std::sync::Arc::new((0u8, resource));
    let pointer = std::sync::Arc::as_ptr(&resource) as u64;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.resources.insert(pointer, resource);
    storage.record_allocation();
    Value { lo: pointer, hi: 0 }
}
/// Clone a typed opaque resource while its native root is live.
pub fn resource<T: std::any::Any + Clone>(value: Value) -> Option<T> {
    let resource = OPTIONAL_STORAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resources
        .get(&value.lo)?
        .clone();
    // User Clone implementations may allocate managed storage. Never invoke
    // them while holding the collector lock.
    resource
        .downcast_ref::<(u8, T)>()
        .map(|(_, value)| value.clone())
}

fn boxed_optional(value: Value) -> Value {
    let payload = OwnedAllocation::new(Box::new(value));
    let pointer = payload.0.as_ptr() as u64;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.values.insert(pointer, payload);
    storage.record_allocation();
    Value { lo: pointer, hi: 2 }
}

/// Owns both the string bytes and its optional payload until collection.
pub fn optional_string(bytes: Box<[u8]>) -> Value {
    boxed_optional(managed_string(bytes))
}

/// Owns string bytes, including backing storage referenced by string slices.
pub fn managed_string(bytes: Box<[u8]>) -> Value {
    let length = bytes.len();
    let bytes = OwnedAllocation::new(bytes);
    let value = Value {
        lo: bytes.0.as_ptr() as *mut u8 as u64,
        hi: length as u64,
    };
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.strings.insert(value.lo, bytes);
    storage.record_allocation();
    value
}

/// Owns aggregate storage so collection can follow optional values in fields.
pub fn managed_object(fields: Box<[Value]>) -> *mut Value {
    let fields = OwnedAllocation::new(fields);
    let pointer = fields.0.as_ptr() as *mut Value;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.objects.insert(pointer as u64, fields);
    storage.record_allocation();
    pointer
}

pub fn convert(value: Value, from: Type, to: Type) -> Result<Value, String> {
    if from == to {
        return Ok(value);
    }
    if let Type::Optional(inner) = to {
        if from == Type::None {
            return Ok(Value::default());
        }
        if from.id() == inner {
            if from.wide_optional_value() {
                return Ok(boxed_optional(value));
            }
            return Ok(Value {
                lo: value.lo,
                hi: 1,
            });
        }
    }
    if from.integer() && to.integer() {
        return integer(value.integer(from), to);
    }
    if from.integer() && to.floating() {
        return literal(&value.integer(from).to_string(), to);
    }
    if from.floating() && to.floating() {
        return match (from, to) {
            (Type::F32, Type::F64) => float_convert::<Single, Double>(value),
            (Type::F32, Type::F128) => float_convert::<Single, Quad>(value),
            (Type::F64, Type::F32) => float_convert::<Double, Single>(value),
            (Type::F64, Type::F128) => float_convert::<Double, Quad>(value),
            (Type::F128, Type::F32) => float_convert::<Quad, Single>(value),
            (Type::F128, Type::F64) => float_convert::<Quad, Double>(value),
            _ => unreachable!(),
        };
    }
    Err(format!("cannot convert {from} to {to}"))
}
fn float_convert<F: Float + FloatConvert<T>, T: Float>(value: Value) -> Result<Value, String> {
    let result = F::from_bits(value.bits()).convert(&mut false);
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP)
    {
        return Err("floating-point conversion overflow".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn display(value: Value, ty: Type) -> Result<String, String> {
    // Keep the specialized scalar conversions; formatting through `Write` is
    // useful for a shared list buffer but slower for a standalone number.
    if ty.integer() {
        return Ok(value.integer(ty).to_string());
    }
    match ty {
        Type::F32 => return Ok(f32::from_bits(value.lo as u32).to_string()),
        Type::F64 => return Ok(f64::from_bits(value.lo).to_string()),
        Type::F128 => return Ok(Quad::from_bits(value.bits()).to_string()),
        _ => {}
    }
    let mut output = String::new();
    display_into(value, ty, &mut output)?;
    Ok(output)
}

fn display_into(value: Value, ty: Type, output: &mut String) -> Result<(), String> {
    use std::fmt::Write;

    if ty.integer() {
        write!(output, "{}", value.integer(ty)).unwrap();
        return Ok(());
    }
    match ty {
        Type::F32 => write!(output, "{}", f32::from_bits(value.lo as u32)).unwrap(),
        Type::F64 => write!(output, "{}", f64::from_bits(value.lo)).unwrap(),
        Type::F128 => write!(output, "{}", Quad::from_bits(value.bits())).unwrap(),
        Type::String => {
            if value.lo == 0 && value.hi == 0 {
                return Ok(());
            }
            if value.lo == 0 {
                return Err("invalid string pointer".into());
            }
            let bytes =
                unsafe { std::slice::from_raw_parts(value.lo as *const u8, value.hi as usize) };
            output.push_str(&String::from_utf8_lossy(bytes));
        }
        Type::Bool => output.push_str(if value.lo == 0 { "false" } else { "true" }),
        Type::None => output.push_str("None"),
        Type::Enum(_) => write!(output, "{}", value.lo).unwrap(),
        Type::Class(_) => output.push_str("<object>"),
        Type::List(inner) => {
            if value.lo == 0 && value.hi == 0 {
                output.push_str("[]");
            } else {
                if value.lo == 0 {
                    return Err("invalid List pointer".into());
                }
                let inner = Type::from_id(inner).ok_or("invalid List element type")?;
                let values = unsafe {
                    std::slice::from_raw_parts(value.lo as *const Value, value.hi as usize)
                };
                output.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index != 0 {
                        output.push_str(", ");
                    }
                    display_into(*value, inner, output)?;
                }
                output.push(']');
            }
        }
        Type::Optional(inner) => {
            if value.hi == 0 {
                output.push_str("None");
            } else {
                let inner = Type::from_id(inner).ok_or("invalid optional type")?;
                let value = if value.hi == 2 {
                    if value.lo == 0 {
                        return Err("invalid boxed optional value".into());
                    }
                    unsafe { *(value.lo as *const Value) }
                } else {
                    Value {
                        lo: value.lo,
                        hi: 0,
                    }
                };
                display_into(value, inner, output)?;
            }
        }
        Type::Offset(_) => output.push_str("<offset>"),
        Type::Task(_) => output.push_str("<task>"),
        Type::Actor(_) => output.push_str("<actor>"),
        Type::Channel(_) => output.push_str("<channel>"),
        _ => unreachable!("integer values are handled before the type match"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_poll_does_not_wait_for_the_heap_lock() {
        let storage = OPTIONAL_STORAGE.lock().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let polling = std::thread::spawn(move || sender.send(optional_collection_due()).unwrap());
        let observed = receiver.recv_timeout(std::time::Duration::from_secs(1));
        drop(storage);
        polling.join().unwrap();
        assert!(
            observed.is_ok(),
            "a safepoint poll must not acquire the heap lock"
        );
    }

    #[test]
    fn integer_remainder_handles_signs_and_zero() {
        let value = |number| integer(number, Type::I32).unwrap();
        assert_eq!(
            operation(13, Type::I32, value(17), value(5), Value::default())
                .unwrap()
                .integer(Type::I32),
            2
        );
        assert_eq!(
            operation(13, Type::I32, value(-17), value(5), Value::default())
                .unwrap()
                .integer(Type::I32),
            -2
        );
        assert!(operation(13, Type::I32, value(1), value(0), Value::default()).is_err());
    }

    #[test]
    fn optional_values_distinguish_none_from_zero() {
        let optional = Type::Optional(Type::I32.id());
        assert_eq!(Type::from_id(optional.id()), Some(optional));
        let none = convert(Value::default(), Type::None, optional).unwrap();
        let zero = convert(integer(0, Type::I32).unwrap(), Type::I32, optional).unwrap();
        assert_ne!(none, zero);
        assert_eq!(display(none, optional).unwrap(), "None");
        assert_eq!(display(zero, optional).unwrap(), "0");
    }

    #[test]
    fn recursive_type_ids_preserve_every_wrapper() {
        let nested = Type::Optional(Type::List(Type::List(Type::I32.id()).id()).id());
        assert_eq!(Type::from_id(nested.id()), Some(nested));
        let Type::Optional(list) = Type::from_id(nested.id()).unwrap() else {
            panic!()
        };
        let Type::List(inner_list) = Type::from_id(list).unwrap() else {
            panic!()
        };
        assert_eq!(Type::from_id(inner_list), Some(Type::List(Type::I32.id())));
    }
}

pub mod random;
